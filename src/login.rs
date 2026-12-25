mod json;

use std::ffi::{CStr, CString, c_char};
use std::fmt;
use std::io::{PipeReader, PipeWriter, Read, Write};
use std::os::fd::AsRawFd;
use std::os::unix::ffi::OsStrExt;
use std::os::unix::process::ExitStatusExt;
use std::process::{ExitCode, ExitStatus};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};
use std::{env, io, mem, ptr};

use rustix::fs::{self, OFlags};
use serde::Deserialize;

use crate::{
    config::{Config, Purpose},
    fnox,
    secret_field::Source,
};

pub(crate) use json::JsonCheck;

static INTERRUPTED: AtomicBool = AtomicBool::new(false);
const CHECK_TIMEOUT: Duration = Duration::from_secs(5);
const CHECK_INTERVAL: Duration = Duration::from_millis(25);
const MAX_CHECK_OUTPUT: usize = 64 * 1024;

#[derive(Deserialize)]
#[serde(untagged)]
pub(crate) enum StdinSource {
    Url(Source),
    Secret(StdinSecret),
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct StdinSecret {
    fnox: String,
}

impl StdinSource {
    pub fn validate(&self) -> Result<(), &'static str> {
        match self {
            Self::Url(source) => source.validate(),
            Self::Secret(secret) => fnox::validate_secret_name(&secret.fnox),
        }
    }

    fn resolve(&self, config: &Config) -> io::Result<Vec<u8>> {
        let name = match self {
            Self::Url(source) => &source.fnox,
            Self::Secret(secret) => &secret.fnox,
        };
        let value = fnox::secret(config, name).map_err(io::Error::other)?;
        match self {
            Self::Url(source) => {
                let token = std::str::from_utf8(&value)
                    .map_err(|_| io::Error::other("URL token must be valid UTF-8"))?;
                Ok(source.compose(token).into_bytes())
            }
            Self::Secret(_) => Ok(value),
        }
    }
}

pub(crate) struct InterruptGuard(libc::sigaction);

impl InterruptGuard {
    pub fn new() -> io::Result<Self> {
        extern "C" fn interrupt(_: libc::c_int) {
            INTERRUPTED.store(true, Ordering::Relaxed);
        }

        INTERRUPTED.store(false, Ordering::Relaxed);
        // The handler catches SIGINT in the parent and resets to default on exec.
        // SAFETY: The structures are initialized and the handler only sets an atomic flag.
        unsafe {
            let mut action: libc::sigaction = mem::zeroed();
            action.sa_sigaction = interrupt as *const () as libc::sighandler_t;
            action.sa_flags = libc::SA_RESTART;
            libc::sigemptyset(&mut action.sa_mask);
            let mut previous = mem::MaybeUninit::uninit();
            if libc::sigaction(libc::SIGINT, &action, previous.as_mut_ptr()) == -1 {
                return Err(io::Error::last_os_error());
            }
            Ok(Self(previous.assume_init()))
        }
    }

    pub(crate) fn interrupted(&self) -> bool {
        INTERRUPTED.load(Ordering::Relaxed)
    }
}

impl Drop for InterruptGuard {
    fn drop(&mut self) {
        // SAFETY: The saved action came from a successful call to sigaction.
        unsafe { libc::sigaction(libc::SIGINT, &self.0, ptr::null_mut()) };
    }
}

pub(crate) struct Failure {
    purpose: Purpose,
    step: usize,
    total: usize,
    result: io::Result<ExitStatus>,
}

impl Failure {
    pub fn interrupted(&self) -> bool {
        self.result.as_ref().is_ok_and(|status| {
            status.signal() == Some(libc::SIGINT) || status.code() == Some(128 + libc::SIGINT)
        })
    }

    pub fn terminal_summary(&self) -> String {
        let Self {
            purpose,
            step,
            total,
            result,
        } = self;
        let title = purpose.title();
        let verb = purpose.verb();
        match result {
            Err(error) => format!("Could not run {verb} step {step} of {total}: {error}"),
            Ok(_) if self.interrupted() => format!("{title} interrupted at step {step} of {total}"),
            Ok(status) => match status.code() {
                Some(code) => {
                    format!("{title} failed at step {step} of {total} (exit code {code}).")
                }
                None => format!("{title} failed at step {step} of {total}: {status}"),
            },
        }
    }

    pub fn exit_code(&self) -> ExitCode {
        let Ok(status) = &self.result else {
            return ExitCode::FAILURE;
        };
        if let Some(signal) = status.signal() {
            // SAFETY: The status supplies a valid signal. The caller has dropped its guard.
            unsafe {
                libc::signal(signal, libc::SIG_DFL);
                libc::raise(signal);
            }
            return ExitCode::from((128 + signal) as u8);
        }
        ExitCode::from(status.code().unwrap_or(1) as u8)
    }
}

impl fmt::Display for Failure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let step = self.step;
        let title = self.purpose.title();
        let verb = self.purpose.verb();
        match &self.result {
            Err(error) => write!(f, "Could not run {verb}: step {step}: {error}"),
            Ok(_) if self.interrupted() => write!(f, "{title} interrupted at step {step}"),
            Ok(status) => write!(f, "{title} failed at step {step}: {status}"),
        }
    }
}

pub(crate) fn run(
    config: &Config,
    purpose: Purpose,
    commands: &[Vec<String>],
    stdin: Option<&StdinSource>,
    interrupt: &InterruptGuard,
) -> Result<(), Failure> {
    for (index, command) in commands.iter().enumerate() {
        let failure = |result| Failure {
            purpose,
            step: index + 1,
            total: commands.len(),
            result,
        };
        let interrupted = || failure(Ok(ExitStatus::from_raw(libc::SIGINT)));
        if interrupt.interrupted() {
            return Err(interrupted());
        }
        let result = status(config, command, stdin, interrupt);
        if interrupt.interrupted() {
            return Err(interrupted());
        }
        if !result.as_ref().is_ok_and(ExitStatus::success) {
            return Err(failure(result));
        }
    }
    Ok(())
}

fn status(
    config: &Config,
    command: &[String],
    stdin: Option<&StdinSource>,
    interrupt: &InterruptGuard,
) -> io::Result<ExitStatus> {
    let pid = if let Some(stdin) = stdin {
        let value = stdin.resolve(config)?;
        if interrupt.interrupted() {
            return Err(io::ErrorKind::Interrupted.into());
        }
        let (reader, mut writer) = io::pipe()?;
        // shortcut: input must fit in one pipe buffer; stream it if larger secrets are needed.
        fs::fcntl_setfl(&writer, OFlags::NONBLOCK)?;
        writer.write_all(&value).map_err(|error| {
            if error.kind() == io::ErrorKind::WouldBlock {
                io::Error::other("configured stdin is too large for the pipe")
            } else {
                error
            }
        })?;
        drop(writer);
        spawn_with_stdin(command, &reader)?
    } else {
        spawn(command, ptr::null(), ptr::null())?
    };
    Ok(wait_status(pid, 0)?.expect("blocking wait returns a status"))
}

fn spawn_with_stdin(command: &[String], reader: &PipeReader) -> io::Result<libc::pid_t> {
    // SAFETY: The actions are initialized before use and destroyed after spawn.
    unsafe {
        let mut actions = mem::MaybeUninit::uninit();
        spawn_result(libc::posix_spawn_file_actions_init(actions.as_mut_ptr()))?;
        let mut actions = actions.assume_init();
        let result = spawn_result(libc::posix_spawn_file_actions_adddup2(
            &mut actions,
            reader.as_raw_fd(),
            libc::STDIN_FILENO,
        ))
        .and_then(|()| spawn(command, &actions, ptr::null()));
        libc::posix_spawn_file_actions_destroy(&mut actions);
        result
    }
}

pub(crate) fn check(
    command: &[String],
    json: Option<&JsonCheck>,
    cancelled: impl Fn() -> bool,
) -> io::Result<bool> {
    if cancelled() {
        return Err(io::ErrorKind::Interrupted.into());
    }
    let (pid, mut reader) = if json.is_some() {
        let (reader, writer) = io::pipe()?;
        fs::fcntl_setfl(&reader, OFlags::NONBLOCK)?;
        (spawn_check(command, Some(&writer))?, Some(reader))
    } else {
        (spawn_check(command, None)?, None)
    };
    let mut output = Vec::new();
    let start = Instant::now();
    let error = loop {
        if let Some(reader) = &mut reader
            && let Err(error) = read_check_output(reader, &mut output)
        {
            break error;
        }
        if let Some(status) = wait_status(pid, libc::WNOHANG)? {
            return match (status.code(), json.zip(reader.as_mut())) {
                (Some(0), Some((json, reader))) => {
                    if !read_check_output(reader, &mut output)? {
                        return Err(io::Error::other("JSON output pipe did not close"));
                    }
                    json.evaluate(&output)
                }
                (Some(code), None) => Ok(code == 0),
                _ => Err(io::Error::other(status.to_string())),
            };
        }
        if cancelled() {
            break io::ErrorKind::Interrupted.into();
        }
        if start.elapsed() >= CHECK_TIMEOUT {
            break io::Error::new(io::ErrorKind::TimedOut, "timed out after 5 seconds");
        }
        std::thread::sleep(CHECK_INTERVAL);
    };
    // SAFETY: The unreaped child owns this PID. Signal its process group first.
    let killed =
        unsafe { libc::kill(-pid, libc::SIGKILL) == 0 || libc::kill(pid, libc::SIGKILL) == 0 };
    wait_status(pid, if killed { 0 } else { libc::WNOHANG })?;
    Err(error)
}

fn read_check_output(reader: &mut PipeReader, output: &mut Vec<u8>) -> io::Result<bool> {
    let result = reader
        .take((MAX_CHECK_OUTPUT + 1 - output.len()) as u64)
        .read_to_end(output);
    if output.len() > MAX_CHECK_OUTPUT {
        return Err(io::Error::other("JSON output exceeds 64 KiB"));
    }
    match result {
        Ok(_) => Ok(true),
        Err(error) if error.kind() == io::ErrorKind::WouldBlock => Ok(false),
        Err(error) => Err(error),
    }
}

fn spawn_check(command: &[String], stdout: Option<&PipeWriter>) -> io::Result<libc::pid_t> {
    // SAFETY: Initialize the spawn settings before use and destroy each initialized object.
    unsafe {
        let mut actions = mem::MaybeUninit::uninit();
        spawn_result(libc::posix_spawn_file_actions_init(actions.as_mut_ptr()))?;
        let mut actions = actions.assume_init();
        let result = (|| {
            if let Some(stdout) = stdout {
                spawn_result(libc::posix_spawn_file_actions_adddup2(
                    &mut actions,
                    stdout.as_raw_fd(),
                    libc::STDOUT_FILENO,
                ))?;
            }
            for fd in 0..=2 {
                if fd == libc::STDOUT_FILENO && stdout.is_some() {
                    continue;
                }
                spawn_result(libc::posix_spawn_file_actions_addopen(
                    &mut actions,
                    fd,
                    c"/dev/null".as_ptr(),
                    libc::O_RDWR,
                    0,
                ))?;
            }
            let mut attrs = mem::MaybeUninit::uninit();
            spawn_result(libc::posix_spawnattr_init(attrs.as_mut_ptr()))?;
            let mut attrs = attrs.assume_init();
            let result = spawn_result(libc::posix_spawnattr_setpgroup(&mut attrs, 0))
                .and_then(|()| {
                    spawn_result(libc::posix_spawnattr_setflags(
                        &mut attrs,
                        libc::POSIX_SPAWN_SETPGROUP as libc::c_short,
                    ))
                })
                .and_then(|()| spawn(command, &actions, &attrs));
            libc::posix_spawnattr_destroy(&mut attrs);
            result
        })();
        libc::posix_spawn_file_actions_destroy(&mut actions);
        result
    }
}

fn spawn(
    command: &[String],
    actions: *const libc::posix_spawn_file_actions_t,
    attrs: *const libc::posix_spawnattr_t,
) -> io::Result<libc::pid_t> {
    launch(command, |path, argv| {
        let mut pid = 0;
        // SAFETY: The pointers are live and NUL-terminated. SecSetter does not mutate its environment.
        let error = unsafe {
            #[cfg(target_os = "linux")]
            unsafe extern "C" {
                static environ: *mut *mut c_char;
            }
            #[cfg(target_os = "linux")]
            let environment = environ;
            #[cfg(target_os = "macos")]
            let environment = *libc::_NSGetEnviron();
            libc::posix_spawn(
                &mut pid,
                path.as_ptr(),
                actions,
                attrs,
                argv.as_ptr().cast(),
                environment,
            )
        };
        spawn_result(error)?;
        Ok(pid)
    })
}

fn spawn_result(error: libc::c_int) -> io::Result<()> {
    if error == 0 {
        Ok(())
    } else {
        Err(io::Error::from_raw_os_error(error))
    }
}

fn wait_status(pid: libc::pid_t, options: libc::c_int) -> io::Result<Option<ExitStatus>> {
    let mut status = 0;
    loop {
        // SAFETY: pid is the child returned by posix_spawn and status is writable.
        match unsafe { libc::waitpid(pid, &mut status, options) } {
            0 => return Ok(None),
            -1 => {}
            _ => return Ok(Some(ExitStatus::from_raw(status))),
        }
        let error = io::Error::last_os_error();
        if error.kind() != io::ErrorKind::Interrupted {
            return Err(error);
        }
    }
}

fn launch<T>(
    command: &[String],
    mut start: impl FnMut(&CStr, &[*const c_char]) -> io::Result<T>,
) -> io::Result<T> {
    let arguments = command
        .iter()
        .map(|arg| CString::new(arg.as_str()))
        .collect::<Result<Vec<_>, _>>()?;
    let argv: Vec<_> = arguments
        .iter()
        .map(|arg| arg.as_ptr())
        .chain([ptr::null()])
        .collect();
    let program = &command[0];
    if program.contains('/') {
        return start(&arguments[0], &argv);
    }

    // PATH-searching exec variants can fall back to a shell for an unrecognized executable.
    let path = env::var_os("PATH").unwrap_or_else(|| "/usr/bin:/bin".into());
    let mut failure = io::Error::from_raw_os_error(libc::ENOENT);
    for directory in env::split_paths(&path) {
        let candidate = CString::new(directory.join(program).as_os_str().as_bytes())?;
        match start(&candidate, &argv) {
            Err(error) if error.raw_os_error() == Some(libc::EACCES) => failure = error,
            Err(error) if matches!(error.raw_os_error(), Some(libc::ENOENT | libc::ENOTDIR)) => {}
            result => return result,
        }
    }
    Err(failure)
}
