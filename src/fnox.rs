use std::io;
use std::process::{Command, Stdio};

pub(crate) fn fetch(source: &str) -> Result<Vec<u8>, String> {
    let mut command = Command::new("fnox");
    command.arg("get");
    if source.starts_with('-') {
        command.arg(format!("--file={source}"));
    } else {
        command.args(["--file", source]);
    }
    read_output(command, &format!("fnox get --file {source:?}"))
}

pub(crate) fn secret(name: &str) -> Result<Vec<u8>, String> {
    let mut command = Command::new("fnox");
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
