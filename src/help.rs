use std::ffi::OsStr;

const GLOBAL_OPTIONS: &str = "[-c <file>] [--fnox-config-dir <path>]";
pub(crate) const SKILL: &str = include_str!("../skills/secsetter/SKILL.md");

pub(crate) fn print() {
    println!(
        "SecSetter installs templates, sets secrets, restores fnox files, and runs login and setup actions.

{}

Without a command, SecSetter opens the terminal UI.
Use the arrow keys or j/k to move through the entry list.

Options:
  -c <file>                 Select a SecSetter config file.
  --fnox-config-dir <path>   Select a fnox directory with config.toml.
  --help                    Show this help or use <command> --help.
  Put -c and --fnox-config-dir before the command. Relative paths start
  at the current directory.

Commands:
  validate                 Validate the config without running any actions.
  list                     List applicable entries and their status.
  install <id> [--replace]  Install a template.
  set <id>                 Write a secret from standard input or a configured fnox source.
  clear <id>               Clear a secret field or remove a local secret file.
  restore <id> [--replace]  Restore a file from fnox.
  login <id>               Run the configured login steps in the current terminal.
  setup <id>               Run configuration steps in the current terminal.
  skill                    Print the Markdown guide to writing a config.

Default config: $XDG_CONFIG_HOME/secsetter/config.toml, or
~/.config/secsetter/config.toml if XDG_CONFIG_HOME is unset or empty.

Config options:
  section     Group entries of any kind in the terminal UI: section = \"VPN\".
              Custom sections sort alphabetically, ignoring case.
              Entries without section go under Templates, Secrets (fields),
              Files (whole-file secrets), Logins, Setup, or Fnox, in that order.
  url         Link a secret-file or secret-field entry to its token page.
              Use an absolute HTTP(S) URL without credentials. Press o in the
              list, or press Ctrl+O or click Open token page in the popup.
  format      Use toml, yaml, json, netrc, or xml for secret-field and field-set.
               For netrc, use key = [\"hostname\", \"password\"].
               For xml, list the root and child element names in key.
  source      For an XML URL field, set source = {{ fnox = \"KEY\", base_url = \"...\", query_param = \"token\" }}.
               SecSetter matches the URL after removal of that query parameter.
  fnox_config_dir
              Set this key at the top level. Relative paths start beside the
              active SecSetter config file.
              Order: CLI override, fnox_config_dir, adjacent fnox/config.toml,
              then normal fnox lookup. A scoped store skips project lookup.
  commands    Set the ordered steps of a login or setup entry as arrays of literal arguments.
  stdin       Give one login or setup command a fnox secret or a URL with a secret query parameter.
  ready_when  Set optional readiness checks: file-exists, field-set, and command.
              Add json.matches to a command check to match JSON output.
              list and the terminal UI run command checks from the config.

Validate a draft: secsetter -c ./draft.toml validate
For copyable TOML examples: secsetter skill
Help and skill do not require a config file.",
        usage("[command]")
    );
}

pub(crate) fn print_command(command: &OsStr) -> Result<(), String> {
    let (syntax, description) = match command.to_str() {
        Some("validate") => (
            "validate",
            "Check all config entries, including entries for other platforms.
SecSetter reads only the config. It does not run actions or inspect referenced files.
Exit status: 0 if valid, 1 on error.

Example: secsetter -c ./draft.toml validate
For config examples, run 'secsetter skill'.",
        ),
        Some("list") => (
            "list",
            "Print tab-separated entry IDs, labels, and statuses for this platform.
Entries keep their config order regardless of section.
Login and setup actions without readiness checks omit the status column.
Use a trusted config: list runs configured ready_when command checks.",
        ),
        Some("install") => (
            "install <id> [--replace]",
            "Install the template identified by <id>. The source is relative to
templates/ beside the config file.
  --replace  Allow replacement of an existing destination.",
        ),
        Some("set") => (
            "set <id>",
            "Set the secret identified by <id>. An existing secret is replaced.
For a manual entry, supply a non-empty secret on non-terminal standard input.
For a netrc entry, supply one unquoted token with no trailing newline.
For an XML entry with a source, SecSetter gets the token from fnox without
reading standard input. For a Syncthing example, run 'secsetter skill'.",
        ),
        Some("clear") => (
            "clear <id>",
            "Empty the secret field or remove the local file identified by <id>.
For a netrc entry, remove the password field and keep the machine block.
For an XML entry with a source, remove the matching element, even without a token.
There is no confirmation prompt. The stored fnox copy remains available.",
        ),
        Some("restore") => (
            "restore <id> [--replace]",
            "Restore the fnox file identified by <id>.
  --replace  Allow replacement of an existing destination.",
        ),
        Some("setup") => (
            "setup <id>",
            "Run the setup steps identified by <id> in the current terminal.
Use kind = \"setup\" for configuration without sign-in. The commands, stdin and
ready_when fields work as for login. Checks report Configured or Not configured.
Use on_miss = \"not-configured\" for a valid JSON nonmatch. A successful command
alone does not establish readiness. For examples, run 'secsetter skill'.",
        ),
        Some("login") => (
            "login <id>",
            "Run the login action identified by <id> in the current terminal.
Set commands as arrays: commands = [[\"example\", \"login\"]].
Each step starts with an executable and passes its remaining arguments literally.
SecSetter does not interpret shell syntax. It stops at the first failure or interruption.
For one command, set stdin = {{ fnox = \"KEY\" }} to read the secret from fnox.
Add base_url and query_param to pass a URL with the secret in its query.
SecSetter sends the value to the command on standard input without adding a newline.
Readiness checks do not receive this input.
If you set ready_when checks and all pass, list shows Login configured.
A command check passes on exit 0 by default. If it sets json.matches, stdout
must match that pattern too. Use on_miss = \"login-needed\" for a valid nonmatch.
If a JSON check fails to run or return the expected output shape, it reports Unknown.
Readiness checks do not prevent login. For examples, run 'secsetter skill'.",
        ),
        Some("skill") => (
            "skill",
            "Print the Markdown guide to writing and validating a SecSetter config.
The guide includes examples for every entry kind.",
        ),
        _ => {
            return Err(format!(
                "unknown command {command:?}\n{}",
                usage("[command]")
            ));
        }
    };
    println!("{}\n\n{description}", usage(syntax));
    Ok(())
}

pub(crate) fn usage(command: &str) -> String {
    format!("usage: secsetter {GLOBAL_OPTIONS} {command}")
}
