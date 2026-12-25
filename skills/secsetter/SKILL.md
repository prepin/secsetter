---
name: secsetter
description: Write or edit a SecSetter TOML config for templates, secrets, fnox files, login actions, or setup actions. Group entries, add token page links, and validate the config.
---

# Write a SecSetter config

1. Choose the entry kind by the action the user wants. Use the examples below as a starting point.
2. Save a draft TOML file. Give each entry a unique, non-empty `id` and a human-readable `label`. Keep secret values out of the config.
3. Run `secsetter -c ./draft.toml validate`. Correct the reported errors until the command exits `0`.

Validation reads only the config and checks entries for all platforms. It does not inspect destinations, open templates, look up executables, or run actions. A valid draft can still need those files or programs at runtime.

## Paths and platforms

- The default config is `$XDG_CONFIG_HOME/secsetter/config.toml`. If `XDG_CONFIG_HOME` is unset or empty, the default is `~/.config/secsetter/config.toml`.
- Put `-c <file>` before the command to select another config. A relative config path starts at the current directory.
- Use an absolute path, `~/`, or `$XDG_CONFIG_HOME/` for destinations and readiness check paths. The `-c` option does not change how these prefixes expand.
- A template `source` is relative to `templates/` beside the selected config. A fnox `source` is the literal key that fnox uses for the stored file.
- Omit `platforms` for an entry that applies everywhere. Use `platforms = ["linux"]` or `platforms = ["macos"]` for a platform-specific entry. Use distinct IDs for separate entries.
- For a file entry that needs elevation, set `privileged = true` and specify `owner` and `group`. Use user and group names that exist on the target platform. Login and setup actions run as the current user.

## Fnox store

The selected store applies to both `fnox-file` restores and XML fields with a fnox source. SecSetter uses the first match in this order:

1. `--fnox-config-dir <path>` before the command. A relative path starts at the calling directory.
2. `fnox_config_dir = "private-store"` at the top level, before the first `[[entries]]`. A relative path starts beside the active SecSetter config.
3. `fnox/config.toml` beside the active SecSetter config. `-c` changes which config is active.
4. Normal fnox lookup, including an inherited `FNOX_CONFIG_DIR` and project config discovery.

Scoped reads use `config.toml` in the selected directory and bypass project config discovery. A missing or unreadable scoped config stops the action. Validation and status do not resolve secrets.

## Sections

Set `section = "VPN"` on each entry that belongs in the **VPN** section of the terminal UI. A section can contain any mix of entry kinds. Names are case-sensitive and cannot be blank or contain control characters. The `group` field sets the Unix group for a privileged file entry.

Custom sections appear first, in alphabetical order without regard to case. Entries without `section` appear in these default sections, in order:

| Section | Entry kind |
| --- | --- |
| Templates | `template` |
| Secrets | `secret-field` |
| Files | `secret-file` |
| Logins | `login` |
| Setup | `setup` |
| Fnox | `fnox-file` |

The terminal UI omits empty sections. Entries within each section keep their config order. `secsetter list` keeps the original order and has no section column.

## Token pages

To link to the page where you create or rotate a token, set `url` on its entry. Only `secret-field` and `secret-file` accept this optional field. Use an absolute HTTP or HTTPS URL without credentials. Keep token values out of the URL.

Press `o` on the selected entry to open the page in your default browser. In the secret popup, click **Open token page** or press **Ctrl+O**. The popup keeps any text you entered.

## Example config

Copy the entries that match the task. Replace example IDs, paths, keys, and commands with the actual values.

```toml
# Install a non-secret template or replace the destination with it.
[[entries]]
id = "example-config"
label = "Example config"
kind = "template"
section = "Example"
source = "example.toml"
destination = "$XDG_CONFIG_HOME/example/config.toml"

# Set a string field in an existing config file.
[[entries]]
id = "example-token"
label = "Token in example config"
kind = "secret-field"
section = "Example"
destination = "$XDG_CONFIG_HOME/example/config.toml"
format = "toml"
key = ["credentials", "token"]
url = "https://example.com/settings/tokens"

# Set one machine's password in an existing .netrc file.
[[entries]]
id = "netrc-token"
label = "GitLab token in .netrc"
kind = "secret-field"
destination = "~/.netrc"
format = "netrc"
key = ["gitlab.example.com", "password"]

# Set a private relay URL in Syncthing from a named fnox secret.
[[entries]]
id = "syncthing-relay"
label = "Syncthing private relay"
kind = "secret-field"
destination = "$XDG_CONFIG_HOME/syncthing/config.xml"
format = "xml"
key = ["configuration", "options", "listenAddress"]
source = { fnox = "SYNCTHING_RELAY_TOKEN", base_url = "relay://relay.example.com:22067/?id=RELAY-DEVICE-ID", query_param = "token" }

# Write a secret as an entire file.
[[entries]]
id = "token-file"
label = "Standalone token"
kind = "secret-file"
destination = "$XDG_CONFIG_HOME/example/token"
url = "https://example.com/settings/tokens"

# Restore an entire file from fnox.
[[entries]]
id = "vpn-profile"
label = "VPN profile"
kind = "fnox-file"
section = "VPN"
source = "vpn/example.conf"
destination = "/etc/wireguard/example.conf"
platforms = ["linux"]
privileged = true
owner = "root"
group = "root"

# Configure without signing in: secsetter setup workspace
[[entries]]
id = "workspace"
label = "Create workspace"
kind = "setup"
commands = [["sh", "-c", 'mkdir -p "$HOME/Workspace"']]
ready_when = [{ kind = "command", command = ["sh", "-c", 'test -d "$HOME/Workspace"'] }]

# Run the login steps in order in the user's terminal.
[[entries]]
id = "example-login"
label = "Example sign-in"
kind = "login"
section = "Example"
commands = [
  ["example", "login"],
  ["example", "setup"],
]
ready_when = [
  { kind = "file-exists", path = "$XDG_CONFIG_HOME/example/session" },
  { kind = "field-set", path = "$XDG_CONFIG_HOME/example/profile.json", format = "json", key = ["account", "user"] },
]

# Run a command to check the login status.
[[entries]]
id = "codex-login"
label = "Codex sign-in"
kind = "login"
commands = [["codex", "login"]]
ready_when = [
  { kind = "command", command = ["codex", "login", "status"] },
]

# Check for a saved OpenAI OAuth connection in OpenCode.
[[entries]]
id = "opencode-login"
label = "OpenCode OpenAI OAuth"
kind = "login"
commands = [["opencode", "auth", "login", "openai"]]
ready_when = [
  { kind = "command", command = ["opencode", "auth", "list", "--format", "json"], json = { matches = [{ id = "openai", connections = [{ type = "credential", method = "oauth" }] }], on_miss = "login-needed" } },
]

# Verify authentication for a specific GitLab host.
[[entries]]
id = "gitlab-login"
label = "GitLab sign-in"
kind = "login"
commands = [["glab", "auth", "login", "--hostname", "gitlab.example.com"]]
ready_when = [
  { kind = "command", command = ["glab", "auth", "status", "--hostname", "gitlab.example.com", "--output", "json"], json = { matches = { hosts = [{ host = "gitlab.example.com", state = "success" }] } } },
]
```

## Fields and readiness checks

Use `setup` for configuration without sign-in. It shares the login fields and checks below, but reports **Configured** or **Not configured**. For a compatible JSON nonmatch use `on_miss = "not-configured"` (alias of `"login-needed"`). Run `secsetter setup <id>` rather than `secsetter login <id>`.

- `secret-field` and `field-set` support `format = "toml"`, `"yaml"`, `"json"`, `"netrc"`, or `"xml"`. For TOML, YAML, and JSON, list each key as a separate string. A dot within a key is literal. Key paths cannot traverse arrays. To set a field, the file and all parent objects or elements must exist.
- A login entry requires `commands`, even for one step: `commands = [["example", "login"]]`. Each step starts with an executable. SecSetter passes the remaining arguments literally and does not interpret shell syntax. Steps run in order and stop at the first failure or interruption.
- If all checks pass, SecSetter shows **Login configured**. If a check fails, it shows **Login needed**. If a check cannot determine the status and none fail, the status is **Unknown**. The terminal UI shows `¯\_(ツ)_/¯` for unknown status or when `ready_when` is absent or empty (`[]`). `secsetter list` uses **Unknown** for an unknown status and omits the status column when there are no checks.
- A `file-exists` check accepts an empty regular file. A `field-set` check requires a non-empty string.
- File checks describe local files. A command check reports the status that the command returns. A login action can run regardless of its status.

### Login input from fnox

Set `stdin = { fnox = "KEY" }` on a login or setup entry with exactly one command.
To pass a URL with a secret query parameter, also set `base_url` and `query_param`.
Use the same URL fields as for an XML secret source.
The command reads the value from a pipe, with no added newline.
Readiness checks do not get this input.

### `.netrc` passwords

Use `format = "netrc"` with `key = ["hostname", "password"]`. SecSetter matches the machine name without regard to ASCII case. The destination file and the machine entry must exist before you set a password.

For a template, leave out the `password` field until you have a token:

```netrc
machine gitlab.example.com
  login oauth2

machine git.example.com
  login user
```

A bare `password` keyword has no value. A client can read the next keyword as its value. A non-empty placeholder is a password value, so SecSetter reports it as **Set**.

Paste one unquoted token. For CLI use, pass the token on standard input without a trailing newline. SecSetter rejects whitespace, double quotes, backslashes, control characters, a leading `#`, and reserved `.netrc` keywords in new passwords.

`clear` removes the password field and keeps the machine and its login. A `field-set` check can use the same selector. It checks for a non-empty password in that machine entry and ignores `default` credentials. SecSetter preserves other machines and full-line comments. It blocks ambiguous entries and files that contain inline comments or `macdef` macros.

### XML text fields and relay URLs

Use `format = "xml"` and list the root first in `key`, followed by the child names. Use unqualified ASCII names and UTF-8 XML without a `DOCTYPE`. SecSetter rejects namespaced elements with the same name at a step of the key. The destination and parent elements must exist. A manual field or a `field-set` check selects a single text element. `clear` empties the text of a manual field.

For repeated URL elements, use the `source` table in the Syncthing example. Set `fnox` to the name of a text secret in your age-backed fnox configuration. Use a normal scalar secret without `as_file`. Set `base_url` to the exact non-secret URL, including its other query parameters. Exclude the parameter named by `query_param`.

Run `secsetter -c ./draft.toml set syncthing-relay` or press Enter on the entry in the terminal UI. SecSetter resolves the token without reading standard input. Run the same action after a rotation in fnox.

SecSetter matches the full URL text after removal of the managed query parameter. It adds a new element if there is no match. It preserves `default`, other listeners, and XML outside the selected element. Duplicate matches, duplicate parent elements, and repeated managed parameters in a matching URL block the action.

`list` reports **Set** only when the matching element has a non-empty token. `clear` removes the matching element, even without a token. Neither action reads the secret from fnox.

### Command checks

Use a noninteractive status command from a config you trust. Put the executable first and each argument in its own string. If the check needs shell syntax, specify a shell, such as `sh -c`, in the array.

SecSetter passes the arguments as written. It disconnects standard input and discards standard error. By default it also discards standard output. Exit `0` passes a command check without `json`. A nonzero exit shows **Login needed**. If the command cannot start, ends by signal, or takes more than five seconds, the result is **Unknown** unless another check fails.

`secsetter list` runs the checks each time. The terminal UI caches the status from startup and refreshes it after a login attempt for that entry. `secsetter validate` validates the array without running the command.

### JSON command checks

If the CLI offers JSON, request it in `command` and set `json.matches` to the expected pattern. SecSetter reads up to 64 KiB of standard output into memory. It discards the output after the check and never shows or logs it.

- An object pattern checks the named fields and ignores extra fields.
- An array pattern must contain one pattern. At least one element in the output array must match that pattern. All fields in an object pattern must match within the same element.
- Strings, booleans, integers, and finite floats match by type and value. An integer does not match a float.

If the command exits `0` and the JSON matches, the check passes. A compatible response with no match shows **Unknown** by default. Set `on_miss = "login-needed"` inside `json` to report **Login needed** for a compatible response with no match. Invalid JSON, missing fields or wrong types that prevent a decision, and nonzero exits still show **Unknown**.

The OpenCode example checks for a saved OAuth connection. It does not test whether the token still works. The GitLab example checks for a successful status on the specified host. Replace `gitlab.example.com` in the command and pattern with your host. A rejected token or unreachable host can produce the same error status, so the example reports **Unknown** for both.
