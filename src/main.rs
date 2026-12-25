mod app;
mod config;
mod file_write;
mod fnox;
mod help;
mod login;
mod paths;
mod privileged;
mod secret_field;
mod tui;

use std::io::{self, IsTerminal};
use std::path::Path;
use std::process::ExitCode;
use std::{env, ffi::OsStr};

use app::{Action, App, Status};

fn main() -> ExitCode {
    match run() {
        Ok(code) => code,
        Err(error) => {
            eprintln!("secsetter: {error}");
            ExitCode::FAILURE
        }
    }
}

fn run() -> Result<ExitCode, String> {
    let args: Vec<_> = env::args_os().skip(1).collect();
    let mut args = args.as_slice();
    let mut config_path = None;
    let mut fnox_override = None;
    while let [flag, rest @ ..] = args {
        let (slot, missing) = if flag == "-c" {
            (&mut config_path, "-c requires a config file path")
        } else if flag == "--fnox-config-dir" {
            (
                &mut fnox_override,
                "--fnox-config-dir requires a directory path",
            )
        } else {
            break;
        };
        let (path, rest) = rest.split_first().ok_or(missing)?;
        if slot.replace(Path::new(path)).is_some() {
            return Err(format!("{flag:?} can only be specified once"));
        }
        args = rest;
    }
    let load = || App::load(config_path, fnox_override);
    match args {
        [command, args @ ..]
            if config_path.is_none()
                && fnox_override.is_none()
                && command == privileged::HELPER =>
        {
            privileged::run_helper(args)?
        }
        [flag] if flag == "--help" => help::print(),
        [command, flag] if flag == "--help" => help::print_command(command)?,
        [command] if command == "skill" => print!("{}", help::SKILL),
        [] => tui::run(&load()?).map_err(|error| format!("terminal: {error}"))?,
        [command] if command == "validate" => {
            load()?;
            println!("Config is valid.");
        }
        [command] if command == "list" => {
            let app = load()?;
            let interrupt = app
                .entries()
                .any(|entry| entry.command_readiness().is_some())
                .then(login::InterruptGuard::new)
                .transpose()
                .map_err(|error| format!("list: {error}"))?;
            let interrupted = || {
                interrupt
                    .as_ref()
                    .is_some_and(login::InterruptGuard::interrupted)
            };
            for entry in app.entries() {
                let id = entry.id.escape_debug();
                let label = entry.label.escape_debug();
                let status = match entry.command_readiness() {
                    Some(checks) => app::readiness_status(checks, interrupted),
                    None => app.status(entry),
                };
                if interrupted() {
                    return Ok(ExitCode::from(130));
                }
                match status {
                    Status::Ready if matches!(entry.kind, crate::config::Kind::Login(_)) => {
                        println!("{id}\t{label}\tLogin configured")
                    }
                    Status::NotReady if matches!(entry.kind, crate::config::Kind::Login(_)) => {
                        println!("{id}\t{label}\tLogin needed")
                    }
                    Status::Untracked => println!("{id}\t{label}"),
                    status => println!("{id}\t{label}\t{status}"),
                }
            }
        }
        [command, id] if command == "set" => {
            let id = id.to_str().ok_or("entry ID must be UTF-8")?;
            let app = load()?;
            let stdin = io::stdin();
            let result = if app.entry(id)?.has_field_source() || stdin.is_terminal() {
                app.perform(id, Action::Set(None))?
            } else {
                app.perform(id, Action::Set(Some(&mut stdin.lock())))?
            };
            println!("{result}");
        }
        [command, id] if command == "clear" => {
            let id = id.to_str().ok_or("entry ID must be UTF-8")?;
            println!("{}", load()?.perform(id, Action::Clear)?);
        }
        [command, id] if command == "login" || command == "setup" => {
            let verb = command.to_str().expect("matched ASCII verb");
            let id = id.to_str().ok_or("entry ID must be UTF-8")?;
            let app = load()?;
            let entry = app.command_entry(id, verb)?;
            let result = {
                let interrupt = login::InterruptGuard::new()
                    .map_err(|error| format!("{verb} {id:?}: {error}"))?;
                app.run_steps(entry, &interrupt)
            };
            if let Err(failure) = result {
                eprintln!("secsetter: {verb} {id:?}: {failure}");
                return Ok(failure.exit_code());
            }
        }
        [command, id] if command == "install" || command == "restore" => {
            copy_file(&load()?, command, id, false)?;
        }
        [command, id, flag]
            if (command == "install" || command == "restore") && flag == "--replace" =>
        {
            copy_file(&load()?, command, id, true)?;
        }
        _ => {
            return Err(format!(
                "{}\nRun 'secsetter --help' to see the commands.",
                help::usage("[command]")
            ));
        }
    }
    Ok(ExitCode::SUCCESS)
}

fn copy_file(app: &App, command: &OsStr, id: &OsStr, replace: bool) -> Result<(), String> {
    let id = id.to_str().ok_or("entry ID must be UTF-8")?;
    let action = if command == "install" {
        Action::Install { replace }
    } else {
        Action::Restore { replace }
    };
    println!("{}", app.perform(id, action)?);
    Ok(())
}
