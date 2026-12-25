# SecSetter

**Finish setting up a machine after you sync your dotfiles.**

SecSetter gives you one terminal screen for the setup steps that still need you: install a config, paste an API token, restore a private file, or sign in to a service. The list shows what is in place and what still needs attention.

![SecSetter terminal UI with Git Creds and VPN sections above the default sections. GitHub sign-in is selected and marked Login needed.](docs/secsetter.png)

## When to use it

- **Set up a new laptop.** Install your usual configs, add a package registry token, and run your GitHub sign-in from one list.
- **Restore a private config.** Fetch a backed-up file from [fnox](https://fnox.jdx.dev/) and write it where the application expects it.
- **Repeat the same setup across machines.** Keep the SecSetter TOML config and non-secret templates in your dotfiles. Put real secrets in the application files or your secret store.

SecSetter can write a whole secret file, update one field in TOML, YAML, JSON, or XML, or set one machine's password in `.netrc`. Login actions run commands in order. Optional readiness checks can inspect local files, command exit codes, or JSON output.

## Install

### mise (recommended)

Install the latest release globally with [mise](https://mise.jdx.dev/):

```sh
mise use -g github:prepin/secsetter@latest
```

### Manual download

Download an archive and `SHA256SUMS` from [GitHub Releases](https://github.com/prepin/secsetter/releases).

| System | Archive |
| --- | --- |
| Linux x86-64 (AMD64) | `secsetter-x86_64-unknown-linux-gnu.tar.gz` |
| Linux ARM64 | `secsetter-aarch64-unknown-linux-gnu.tar.gz` |
| macOS Apple Silicon | `secsetter-aarch64-apple-darwin.tar.gz` |

Check the archive against `SHA256SUMS` with `sha256sum <archive>` on Linux or `shasum -a 256 <archive>` on macOS. Extract the archive. Put `secsetter` in a directory on your `PATH`.

## Quick start

1. Save this example as `secsetter.toml`:

   ```toml
   [[entries]]
   id = "example-token"
   label = "Example API token"
   kind = "secret-file"
   section = "Example"
   destination = "$XDG_CONFIG_HOME/secsetter-demo/token"
   url = "https://example.com/settings/tokens"
   ```

2. Validate the config and open the terminal UI:

   ```sh
   secsetter -c ./secsetter.toml validate
   secsetter -c ./secsetter.toml
   ```

3. Use ↑/↓ or `j`/`k` to select **Example API token**. Press Enter to open the masked prompt. Paste a dummy token. Press Enter to save it. To clear it, press Delete on the entry and confirm.

The `url` in this example is a placeholder. If an entry has a token page, press `o` in the list to open it in your browser. In the secret popup, click **Open token page** or press **Ctrl+O**. The popup keeps any text you entered.

## Config reference

The default config is `$XDG_CONFIG_HOME/secsetter/config.toml`. If `XDG_CONFIG_HOME` is unset or empty, the default is `~/.config/secsetter/config.toml`. To select a different config, put `-c <file>` before the command. Relative config paths start at the current directory.

Each `[[entries]]` table needs a unique, non-empty `id`, a `label`, and a `kind`.

| `kind` | Required fields | Action |
| --- | --- | --- |
| `template` | `source`, `destination` | Install a non-secret file. The `source` path is relative to `templates/` beside the selected config. |
| `secret-field` | `destination`, `format`, `key` | Set a string field in TOML, YAML, JSON, or XML, or a password in `.netrc`. |
| `secret-file` | `destination` | Write a whole file from secret input. |
| `fnox-file` | `source`, `destination` | Restore a whole file from fnox. The `source` is a literal fnox key. The restore requires `fnox` on `PATH`. |
| `setup` | `commands` | Run configuration steps that do not sign you in. |
| `login` | `commands` | Run login steps in the current terminal. Add `ready_when` to show a login status. |

| Optional field | Applies to | Meaning |
| --- | --- | --- |
| `section` | All entries | Group related entries of any kind in the terminal UI. Use a non-blank name without control characters. |
| `platforms` | All entries | Use `["linux"]`, `["macos"]`, or both. Omit it to include the entry on both platforms. |
| `url` | `secret-file`, `secret-field` | Link to a token page. Use an absolute HTTP or HTTPS URL without embedded credentials. Keep token values out of the URL. |
| `source` | XML `secret-field` | Get a named fnox secret and put it in one query parameter of a pinned URL. |
| `stdin` | `login` or `setup` with one command | Read a fnox secret and send it to the command on standard input. |
| `privileged`, `owner`, `group` | File entries | If a file operation needs elevation, set `privileged = true`. Supply the Unix user and group names in `owner` and `group`. |
| `ready_when` | `login` or `setup` | Run the optional readiness checks described below. |

Use an absolute path or start with `~/` or `$XDG_CONFIG_HOME/` for a `destination` or a file check's `path`. The `-c` option does not change how these prefixes expand. A `secret-field` or `field-set` check supports `format = "toml"`, `"yaml"`, `"json"`, `"netrc"`, or `"xml"`. For TOML, YAML, and JSON, write `key` as an array such as `["credentials", "token"]`. A dot inside a key is literal. Key paths cannot traverse arrays. For a `secret-field` write, the file and all parent objects or elements must exist.

### Choose a fnox store

The same fnox store applies to file restores, XML fields, and login input that use fnox.
To select a store for a SecSetter config, put this setting before the first `[[entries]]` table:

```toml
fnox_config_dir = "private-store"
```

SecSetter selects the store in this order:

1. `--fnox-config-dir <path>`. Relative paths start at the calling directory.
2. The top-level `fnox_config_dir`. Relative paths start beside the active SecSetter config, including a config selected with `-c`.
3. The `fnox/` directory beside the active SecSetter config, if it contains `config.toml`.
4. Normal fnox lookup, including an inherited `FNOX_CONFIG_DIR` and project config discovery.

```sh
secsetter -c ./setup/secsetter.toml --fnox-config-dir ./test-store restore vpn-profile
```

For a scoped store, SecSetter passes its `config.toml` directly to fnox and sets `FNOX_CONFIG_DIR` only for that process. This bypasses project config discovery. If the selected `config.toml` is missing or unreadable, the set or restore fails. `validate` and `list` do not resolve these secrets.

### Set an XML field or a Syncthing relay URL

For a single text element, use `format = "xml"` and a key such as `["configuration", "credentials", "token"]`. Start with the root element. Use unqualified ASCII element names and UTF-8 XML without a `DOCTYPE`. SecSetter rejects namespaced elements with the same name at a step of the key. It can add a missing leaf element, and `clear` empties its text. An XML `field-set` login check tests for a non-empty single text element.

For a repeated URL element, add a `source` table. This example uses a private Syncthing relay:

```toml
[[entries]]
id = "syncthing-relay"
label = "Syncthing private relay"
kind = "secret-field"
destination = "$XDG_CONFIG_HOME/syncthing/config.xml"
format = "xml"
key = ["configuration", "options", "listenAddress"]
source = { fnox = "SYNCTHING_RELAY_TOKEN", base_url = "relay://relay.example.com:22067/?id=RELAY-DEVICE-ID", query_param = "token" }
```

Set `destination` to the path of your Syncthing XML file. Use the full, non-secret relay URL with its device ID and without the `token` parameter. Configure the named secret in fnox with the [age provider](https://fnox.jdx.dev/providers/age.html). Use a normal scalar secret without `as_file`.

```sh
secsetter -c ./secsetter.toml set syncthing-relay
```

You can also press Enter on the entry in the terminal UI. SecSetter gets the token from fnox without a prompt or standard input. It encodes the token for the URL and escapes the URL for XML. Run the same action after you rotate the secret in fnox.

SecSetter matches the full URL text after removal of the managed query parameter. All other query parameters must have the same spelling and order as in `base_url`. If no element matches, SecSetter adds one. It leaves `default`, other listeners, and XML outside the selected element unchanged. Duplicate matches, duplicate parent elements, or duplicate managed query parameters in a matching URL block the action.

`list` reports **Set** when the matching URL has a non-empty token. `clear syncthing-relay` removes the matching element, even without a token. Neither action calls fnox or changes the secret there. Stop Syncthing before editing its file, then restart it to load the change.

### Set a `.netrc` password

```toml
[[entries]]
id = "gitlab-netrc-token"
label = "GitLab token in .netrc"
kind = "secret-field"
destination = "~/.netrc"
format = "netrc"
key = ["gitlab.example.com", "password"]
```

Create the machine entry first, with its `login` but without a `password` field:

```netrc
machine gitlab.example.com
  login oauth2

machine git.example.com
  login user
```

SecSetter adds or replaces the selected machine's password. Clearing the secret removes the password field and keeps the machine and its login. Use a separate `secret-field` entry for each hostname. Use a single unquoted token with no trailing newline. See the [`.netrc` guide](skills/secsetter/SKILL.md#netrc-passwords) for the supported syntax.

### Sections

Use the same `section = "Git Creds"` on a template, a token, and a login to show them together. Names are case-sensitive. Custom sections appear first and sort alphabetically without regard to case. The default sections follow in order: **Templates**, **Secrets** (fields), **Files** (whole-file secrets), **Logins**, **Setup**, and **Fnox**.

The terminal UI hides empty sections and keeps config order within each section. Status icons share one column. `secsetter list` keeps the original config order and has no section column.

### Setup without sign-in

Use `kind = "setup"` for configuration tasks. Run `secsetter setup workspace` or press Enter in the terminal UI:

```toml
[[entries]]
id = "workspace"
label = "Create workspace"
kind = "setup"
commands = [["sh", "-c", 'mkdir -p "$HOME/Workspace"']]
ready_when = [{ kind = "command", command = ["sh", "-c", 'test -d "$HOME/Workspace"'] }]
```

Setup shares `commands`, `stdin` and `ready_when` with login. Its statuses are **Configured** and **Not configured**. The UI rechecks readiness after the steps finish; a successful command alone does not imply readiness. For a compatible JSON nonmatch, use `on_miss = "not-configured"` (alias of `"login-needed"`). The entry kind determines the wording. Use `test -d` for directories; `file-exists` checks regular files only.

### Login readiness

Put each login step in its own argument array in `commands`, even for a single step. Steps run in order and stop on the first failure or interruption. SecSetter passes arguments literally. If a step needs pipes or other shell syntax, specify a shell such as `sh -c` in the array.

#### Send a secret to one command

```toml
[[entries]]
id = "configure-relay"
label = "Configure relay"
kind = "login"
commands = [["example-client", "set-relay-from-stdin"]]
stdin = { fnox = "RELAY_TOKEN", base_url = "relay://relay.example.net:22067/?id=EXAMPLE", query_param = "token" }
```

For a raw secret, use `stdin = { fnox = "KEY" }`. For a URL, include both `base_url` and `query_param`.
SecSetter sends the value through a pipe without adding a newline. The command must read standard input.
The input must fit in one OS pipe buffer. Readiness checks do not get the secret.

#### Check readiness

| `ready_when` check | Fields and result |
| --- | --- |
| `file-exists` | Set `path` to a regular file. An empty file passes. |
| `field-set` | Set `path`, `format`, and `key`. A non-empty string at that key passes. |
| `command` | Set `command` to one argument array. By default, exit `0` passes and a nonzero exit means **Login needed**. Add `json` to match structured output. |

If all checks pass, SecSetter shows **Login configured**. If any check fails, it shows **Login needed**. If the status is unknown or `ready_when` is absent or empty, the terminal UI shows `¯\_(ツ)_/¯`. In `secsetter list`, unknown statuses still read **Unknown**, and login entries without checks omit the status column. You can run a login action at any status.

Use noninteractive status commands from configs you trust. `secsetter list` runs the checks on each invocation. The terminal UI runs command checks in the background at startup and refreshes the entry after a login attempt.

SecSetter disconnects standard input and discards standard error. It gives each command five seconds. If a command cannot start, ends by signal, or times out, the check reports **Unknown**.

### Match JSON output

Keep exit-code checks for tools such as `codex login status`. If exit codes alone are insufficient, request JSON in the command and set `json.matches`. For example, this entry matches a saved OpenAI OAuth connection in OpenCode:

```toml
[[entries]]
id = "opencode-login"
label = "OpenCode OpenAI OAuth"
kind = "login"
commands = [["opencode", "auth", "login", "openai"]]
ready_when = [
  { kind = "command", command = ["opencode", "auth", "list", "--format", "json"], json = { matches = [{ id = "openai", connections = [{ type = "credential", method = "oauth" }] }], on_miss = "login-needed" } },
]
```

An object pattern checks the named fields and ignores extra fields. An array pattern contains one pattern and requires one matching element. All fields in an object pattern must match within the same element. Strings, booleans, integers, and finite floats match by type and value.

SecSetter discards standard output for exit-code checks. For JSON checks it reads up to 64 KiB into memory and never displays or logs the captured output.

Exit `0` and a match pass the check. A compatible response with no match shows **Unknown** by default (`on_miss = "unknown"`). Set `on_miss = "login-needed"` inside `json` to report **Login needed** for that case. A nonzero exit, oversized output, invalid JSON, or an unexpected response shape shows **Unknown**.

The OpenCode example checks for a saved connection. It does not test whether the token still works. The [GitLab example](skills/secsetter/SKILL.md#example-config) uses `glab auth status --hostname <host> --output json` and matches `state = "success"` for that host. It reports **Unknown** when the response cannot distinguish a rejected token from an unreachable host.

## Command line

Use entry IDs in scripts. `validate` reads only the config and checks entries for all platforms. It does not inspect destinations or run any actions or readiness commands.

```sh
secsetter -c ./secsetter.toml list
secsetter -c ./secsetter.toml set example-token < ./token.txt
secsetter --help
secsetter login --help
secsetter setup --help
secsetter skill
```

Use `install <id>` for templates, `restore <id>` for fnox files, `login <id>` for login actions, and `setup <id>` for setup actions. If the destination already exists, `install` and `restore` require `--replace`. `clear <id>` empties a secret field or removes the local secret file without a confirmation prompt.

`secsetter skill` prints the [config-writing guide](skills/secsetter/SKILL.md) with copyable examples for every entry kind. Help and the guide work without a config.

## Contributing

Use `cargo test --locked` to run the test suite. For bug reports and feature requests, open a [GitHub issue](https://github.com/prepin/secsetter/issues).

## Release

Update the version in `Cargo.toml` and refresh `Cargo.lock`. Merge the changes into `master`. When CI passes, push a matching version tag such as `v1.1.0`. GitHub Actions builds and tests all three targets before it publishes the archives and checksums.

## License

SecSetter is available under the [MIT License](LICENSE).
