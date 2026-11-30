use std::io;
use std::path;
use std::process::{Command, Stdio};

use rustix::fs::{self, Mode, OFlags};

use crate::config::Config;

pub(crate) fn validate_secret_name(name: &str) -> Result<(), &'static str> {
    if name.trim().is_empty() || name.chars().any(char::is_control) {
        return Err("fnox must name a non-blank secret without control characters");
    }
    Ok(())
}

pub(crate) fn fetch(config: &Config, source: &str) -> Result<Vec<u8>, String> {
    let mut command = command(config)?;
    command.arg("get");
    if source.starts_with('-') {
        command.arg(format!("--file={source}"));
    } else {
        command.args(["--file", source]);
    }
    read_output(command, &format!("fnox get --file {source:?}"))
}

pub(crate) fn secret(config: &Config, name: &str) -> Result<Vec<u8>, String> {
    let mut command = command(config)?;
    command
        .env("FNOX_NON_INTERACTIVE", "1")
        .args(["get", "--refresh", "--", name]);
    let mut bytes = read_output(command, "fnox get")?;
    // Scalar output has one extra LF. A stored newline is part of the secret.
    if bytes.last() == Some(&b'\n') {
        bytes.pop();
    }
    if bytes.is_empty() {
        return Err("fnox get: empty secret".into());
    }
    Ok(bytes)
}

fn command(config: &Config) -> Result<Command, String> {
    let mut command = Command::new("fnox");
    let adjacent = config.path.join("fnox");
    let directory = match &config.fnox_config_dir {
        Some(explicit) => explicit,
        None => {
            let file = adjacent.join("config.toml");
            match file.symlink_metadata() {
                Ok(_) => &adjacent,
                Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(command),
                Err(error) => return Err(format!("inspect fnox config {file:?}: {error}")),
            }
        }
    };
    let directory = path::absolute(directory)
        .map_err(|error| format!("resolve fnox config directory {directory:?}: {error}"))?;
    if directory.to_str().is_none() {
        return Err("resolved fnox config directory must be a UTF-8 path".into());
    }
    let file = directory.join("config.toml");
    let read_error = |error| format!("read fnox config {file:?}: {error}");
    let fd = fs::open(
        &file,
        OFlags::RDONLY | OFlags::NONBLOCK | OFlags::CLOEXEC,
        Mode::empty(),
    )
    .map_err(read_error)?;
    if fs::FileType::from_raw_mode(fs::fstat(&fd).map_err(read_error)?.st_mode)
        != fs::FileType::RegularFile
    {
        return Err(format!(
            "read fnox config {file:?}: expected a regular file"
        ));
    }
    // The explicit global config path disables fnox project discovery.
    command
        .env("FNOX_CONFIG_DIR", directory)
        .arg("--config")
        .arg(file);
    Ok(command)
}

fn read_output(mut command: Command, description: &str) -> Result<Vec<u8>, String> {
    let output = command
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .map_err(|error| {
            if error.kind() == io::ErrorKind::NotFound {
                format!("{description}: fnox executable not found")
            } else {
                format!("{description}: {error}")
            }
        })?;
    if !output.status.success() {
        return Err(format!("{description} failed ({})", output.status));
    }
    if output.stdout.is_empty() {
        return Err(format!("{description}: empty output"));
    }
    Ok(output.stdout)
}
