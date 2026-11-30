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
    let (config_path, args) = match args.as_slice() {
        [flag, path, args @ ..] if flag == "-c" => (Some(Path::new(path)), args),
        [flag] if flag == "-c" => return Err("-c requires a config file path".into()),
        args => (None, args),
    };
    match args {
        [command, args @ ..] if config_path.is_none() && command == privileged::HELPER => {
            privileged::run_helper(args)?
        }
        [flag] if flag == "--help" => help::print(),
        [command, flag] if flag == "--help" => help::print_command(command)?,
        [command] if command == "skill" => print!("{}", help::SKILL),
        [] => tui::run(&App::load(config_path)?).map_err(|error| format!("terminal: {error}"))?,
        [command] if command == "validate" => {
            config::Config::load(config_path)?;
            println!("Config is valid.");
        }
        [command] if command == "list" => {
            let app = App::load(config_path)?;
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
                    Some(checks) => app::login_status(checks, interrupted),
                    None => app.status(entry),
                };
                if interrupted() {
                    return Ok(ExitCode::from(130));
                }
                match status {
                    Status::Untracked => println!("{id}\t{label}"),
                    status => println!("{id}\t{label}\t{status}"),
                }
            }
        }
        [command, id] if command == "set" => {
            let id = id.to_str().ok_or("entry ID must be UTF-8")?;
            let app = App::load(config_path)?;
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
            println!("{}", App::load(config_path)?.perform(id, Action::Clear)?);
        }
        [command, id] if command == "login" => {
            let id = id.to_str().ok_or("entry ID must be UTF-8")?;
            let app = App::load(config_path)?;
            let commands = app.login_commands(id)?;
            let result = {
                let interrupt = login::InterruptGuard::new()
                    .map_err(|error| format!("login {id:?}: {error}"))?;
                login::run(commands, &interrupt)
            };
            if let Err(failure) = result {
                eprintln!("secsetter: login {id:?}: {failure}");
                return Ok(failure.exit_code());
            }
        }
        [command, id] if command == "install" || command == "restore" => {
            copy_file(config_path, command, id, false)?;
        }
        [command, id, flag]
            if (command == "install" || command == "restore") && flag == "--replace" =>
        {
            copy_file(config_path, command, id, true)?;
        }
        _ => {
            return Err(format!(
                "{}\nRun 'secsetter --help' to see the commands.",
                help::USAGE
            ));
        }
    }
    Ok(ExitCode::SUCCESS)
}

fn copy_file(
    config_path: Option<&Path>,
    command: &OsStr,
    id: &OsStr,
    replace: bool,
) -> Result<(), String> {
    let id = id.to_str().ok_or("entry ID must be UTF-8")?;
    let action = if command == "install" {
        Action::Install { replace }
    } else {
        Action::Restore { replace }
    };
    println!("{}", App::load(config_path)?.perform(id, action)?);
    Ok(())
}
