use std::fmt;
use std::io::Read;
use std::path::Path;

use crate::config::{Config, Entry, Kind, LoginCheck};
use crate::file_write::{FileWrite, Outcome};
use crate::fnox;
use crate::login;
use crate::paths::{self, Location, PathError};
use crate::privileged;
use crate::secret_field::FieldStatus;

pub(crate) enum Action<'a> {
    Install { replace: bool },
    Set(Option<&'a mut dyn Read>),
    Restore { replace: bool },
    Clear,
}

pub(crate) enum Status {
    Installed,
    NotInstalled,
    Set,
    NotSet,
    UrlWithoutToken,
    Ready,
    NotReady,
    Blocked(PathError),
    Unknown(PathError),
    CheckError(String),
    Checking,
    Untracked,
}

impl Status {
    pub fn can_clear(&self) -> bool {
        matches!(self, Self::Set | Self::UrlWithoutToken)
    }
}

impl fmt::Display for Status {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Installed => f.write_str("Installed"),
            Self::NotInstalled => f.write_str("Not installed"),
            Self::Set => f.write_str("Set"),
            Self::NotSet | Self::UrlWithoutToken => f.write_str("Not set"),
            Self::Ready => f.write_str("Configured"),
            Self::NotReady => f.write_str("Not configured"),
            Self::Blocked(error) => write!(f, "Blocked: {error}"),
            Self::Unknown(error) => write!(f, "Unknown: {error}"),
            Self::CheckError(error) => write!(f, "Unknown: {error}"),
            Self::Checking => f.write_str("Checking"),
            Self::Untracked => Ok(()),
        }
    }
}

pub(crate) struct App {
    config: Config,
}

impl App {
    pub fn load(path: Option<&Path>, fnox_override: Option<&Path>) -> Result<Self, String> {
        Ok(Self {
            config: Config::load(path, fnox_override)?,
        })
    }

    pub fn entries(&self) -> impl Iterator<Item = &Entry> {
        self.config
            .entries
            .iter()
            .filter(|entry| entry.applies_here())
    }

    pub fn status(&self, entry: &Entry) -> Status {
        let (destination, template) = match &entry.kind {
            Kind::Template { destination, .. } => (destination, true),
            Kind::SecretFile { destination } | Kind::FnoxFile { destination, .. } => {
                (destination, false)
            }
            Kind::SecretField {
                destination,
                format,
                key,
                source,
            } => {
                return match format.status(destination, key, source.as_ref()) {
                    Ok(FieldStatus::Set) => Status::Set,
                    Ok(FieldStatus::UrlWithoutToken) => Status::UrlWithoutToken,
                    Ok(FieldStatus::NotSet) | Err(PathError::Missing(_)) => Status::NotSet,
                    Err(error @ PathError::Blocked(..)) => Status::Blocked(error),
                    Err(error) => Status::Unknown(error),
                };
            }
            Kind::Login(steps) | Kind::Setup(steps) if entry.command_readiness().is_none() => {
                return readiness_status(&steps.ready_when, || false);
            }
            Kind::Login(_) | Kind::Setup(_) => return Status::Checking,
        };
        match Location::destination(destination, false).and_then(|file| file.regular_file()) {
            Ok(_) if template => Status::Installed,
            Ok(stat) if stat.st_size != 0 => Status::Set,
            Err(PathError::Missing(_)) if template => Status::NotInstalled,
            Ok(_) | Err(PathError::Missing(_)) => Status::NotSet,
            Err(error @ PathError::Blocked(..)) => Status::Blocked(error),
            Err(error) => Status::Unknown(error),
        }
    }

    pub fn entry(&self, id: &str) -> Result<&Entry, String> {
        let entry = self
            .config
            .entries
            .iter()
            .find(|entry| entry.id == id)
            .ok_or_else(|| format!("unknown entry ID {id:?}"))?;
        if !entry.applies_here() {
            return Err(format!("entry {id:?} does not apply to this platform"));
        }
        Ok(entry)
    }

    pub fn command_entry(&self, id: &str, verb: &str) -> Result<&Entry, String> {
        let entry = self.entry(id)?;
        match entry.kind.steps() {
            Some((purpose, _)) if purpose.verb() == verb => Ok(entry),
            _ => Err(format!("{verb} does not match entry {id:?}")),
        }
    }

    pub fn run_steps(
        &self,
        entry: &Entry,
        interrupt: &login::InterruptGuard,
    ) -> Result<(), login::Failure> {
        let (purpose, steps) = entry
            .kind
            .steps()
            .expect("only command entries can run steps");
        login::run(
            &self.config,
            purpose,
            &steps.commands,
            steps.stdin.as_ref(),
            interrupt,
        )
    }

    pub fn perform(&self, id: &str, action: Action<'_>) -> Result<&'static str, String> {
        let entry = self.entry(id)?;
        match (action, &entry.kind) {
            (
                Action::Install { replace },
                Kind::Template {
                    source,
                    destination,
                },
            ) => {
                let operation = if replace {
                    FileWrite::ReplaceTemplate
                } else {
                    FileWrite::Create
                };
                write_from_source(entry, destination, operation, "install", || {
                    let mut input =
                        paths::open_template(&self.config.directory, &self.config.path, source)
                            .map_err(|error| error.to_string())?;
                    let mut bytes = Vec::new();
                    input
                        .read_to_end(&mut bytes)
                        .map_err(|error| format!("read template {source:?}: {error}"))?;
                    Ok(bytes)
                })?;
                Ok("Installed")
            }
            (
                Action::Restore { replace },
                Kind::FnoxFile {
                    source,
                    destination,
                },
            ) => {
                let operation = if replace {
                    FileWrite::Replace
                } else {
                    FileWrite::Create
                };
                write_from_source(entry, destination, operation, "restore", || {
                    fnox::fetch(&self.config, source)
                })?;
                Ok("Restored")
            }
            (action @ (Action::Set(_) | Action::Clear), kind) => {
                let clearing = matches!(action, Action::Clear);
                let (verb, message) = if clearing {
                    ("clear", "Cleared")
                } else {
                    ("set", "Set")
                };
                let action_error = |error| format!("{verb} {id:?}: {error}");
                let (destination, operation, source) = match kind {
                    Kind::SecretFile { destination } | Kind::FnoxFile { destination, .. }
                        if clearing =>
                    {
                        (destination, FileWrite::Remove, None)
                    }
                    Kind::SecretFile { destination } => (destination, FileWrite::Replace, None),
                    Kind::SecretField {
                        destination,
                        format,
                        key,
                        source,
                    } => (
                        destination,
                        FileWrite::Field {
                            format: *format,
                            key: key.clone(),
                            source: source.clone(),
                        },
                        source.as_ref(),
                    ),
                    _ => return Err(format!("{verb} does not match entry {id:?}")),
                };
                let bytes = match (action, source) {
                    (Action::Set(_), Some(source)) => {
                        fnox::secret(&self.config, &source.fnox).map_err(action_error)?
                    }
                    (Action::Set(Some(input)), None) => read_secret(input).map_err(action_error)?,
                    (Action::Set(None), None) => {
                        return Err(action_error(
                            "set requires non-terminal standard input".into(),
                        ));
                    }
                    (Action::Clear, _) => Vec::new(),
                    _ => unreachable!("only set and clear reach the secret writer"),
                };
                write(entry, destination, operation, &bytes).map_err(action_error)?;
                Ok(message)
            }
            (Action::Install { .. }, _) => Err(format!("install does not match entry {id:?}")),
            (Action::Restore { .. }, _) => Err(format!("restore does not match entry {id:?}")),
        }
    }
}

pub(crate) fn readiness_status(checks: &[LoginCheck], cancelled: impl Fn() -> bool) -> Status {
    if checks.is_empty() {
        return Status::Untracked;
    }

    let file_status = |result| match result {
        Err(PathError::Missing(_)) => Ok(false),
        result => result.map_err(Status::Unknown),
    };
    let mut unknown = None;
    for (index, check) in checks.iter().enumerate() {
        let result = match check {
            LoginCheck::FileExists { path } => file_status(
                Location::destination(path, false)
                    .and_then(|location| location.regular_file())
                    .map(|_| true),
            ),
            LoginCheck::FieldSet { path, format, key } => file_status(
                format
                    .status(path, key, None)
                    .map(|status| matches!(status, FieldStatus::Set)),
            ),
            LoginCheck::Command { command, json } => {
                login::check(command, json.as_ref(), &cancelled).map_err(|error| {
                    Status::CheckError(format!("ready_when command {}: {error}", index + 1))
                })
            }
        };
        match result {
            Ok(true) => {}
            Ok(false) => return Status::NotReady,
            Err(status) => {
                unknown.get_or_insert(status);
            }
        }
    }
    unknown.unwrap_or(Status::Ready)
}

fn read_secret(input: &mut dyn Read) -> Result<Vec<u8>, String> {
    let mut bytes = Vec::new();
    input
        .read_to_end(&mut bytes)
        .map_err(|error| format!("read secret input: {error}"))?;
    if bytes.is_empty() {
        return Err("secret input is empty".into());
    }
    Ok(bytes)
}

pub(crate) enum CopyDestination {
    Present,
    Missing,
    RequiresElevation,
}

pub(crate) fn copy_destination(
    entry: &Entry,
    destination: &Path,
) -> Result<CopyDestination, PathError> {
    match Location::destination(destination, false).and_then(|location| location.regular_file()) {
        Ok(_) => Ok(CopyDestination::Present),
        Err(PathError::Missing(_)) => Ok(CopyDestination::Missing),
        Err(PathError::Io(..)) if entry.ownership().is_some() => {
            Ok(CopyDestination::RequiresElevation)
        }
        Err(error) => Err(error),
    }
}

fn write_from_source(
    entry: &Entry,
    destination: &Path,
    operation: FileWrite,
    command: &str,
    read: impl FnOnce() -> Result<Vec<u8>, String>,
) -> Result<(), String> {
    let id = &entry.id;
    let action_error = |error: String| format!("{command} {id:?}: {error}");
    let needs_approval = || {
        format!(
            "{command} {id:?}: destination already exists; confirm replacement or use --replace: {destination:?}"
        )
    };
    let state =
        copy_destination(entry, destination).map_err(|error| action_error(error.for_write()))?;
    if matches!(state, CopyDestination::Present) && matches!(operation, FileWrite::Create) {
        return Err(needs_approval());
    }
    let bytes = read().map_err(action_error)?;
    if write(entry, destination, operation, &bytes).map_err(action_error)? == Outcome::AlreadyExists
    {
        return Err(needs_approval());
    }
    Ok(())
}

fn write(
    entry: &Entry,
    destination: &Path,
    operation: FileWrite,
    bytes: &[u8],
) -> Result<Outcome, String> {
    match entry.ownership() {
        Some(ownership) => privileged::write(&operation, destination, ownership, bytes),
        None => operation.apply(destination, None, bytes),
    }
}
