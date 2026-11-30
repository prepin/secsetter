use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;
use std::process::{Command, Output};

const ENTRIES: &str = r#"
[[entries]]
id = "field"
label = "URL field"
kind = "secret-field"
destination = "$XDG_CONFIG_HOME/target.xml"
format = "xml"
key = ["root", "url"]
source = { fnox = "DEMO", base_url = "https://example.test/", query_param = "token" }

[[entries]]
id = "file"
label = "Private file"
kind = "fnox-file"
source = "/example/backup"
destination = "$XDG_CONFIG_HOME/restored"

[[entries]]
id = "check"
label = "Environment check"
kind = "login"
commands = [["true"]]
ready_when = [{ kind = "command", command = ["/bin/sh", "-c", 'test "$FNOX_CONFIG_DIR" = "$EXPECTED_CONFIG_DIR"'] }]
"#;

struct Fixture {
    _dir: tempfile::TempDir,
    root: PathBuf,
}

impl Fixture {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().canonicalize().unwrap();
        for path in ["active", "caller", "bin"] {
            fs::create_dir(root.join(path)).unwrap();
        }
        fs::write(root.join("target.xml"), "<root/>").unwrap();
        fs::write(root.join("caller/fnox.toml"), "project").unwrap();
        let stub = root.join("bin/fnox");
        fs::write(
            &stub,
            r#"#!/bin/sh
printf 'called\n' >> "$XDG_CONFIG_HOME/calls"
if [ "$1" = --config ]; then
    [ "$2" = "$FNOX_CONFIG_DIR/config.toml" ] || exit 44
    case "$2" in /*) ;; *) exit 45 ;; esac
    store="$2"
    shift 2
else
    [ "$FNOX_CONFIG_DIR" = "$EXPECTED_CONFIG_DIR" ] || exit 46
    store="$FNOX_CONFIG_DIR/config.toml"
    if [ -f fnox.toml ]; then store=fnox.toml; fi
fi
[ -f "$store" ] || exit 47
value=$(/bin/cat "$store") || exit 48
case "$*" in
    'get --refresh -- DEMO') printf '%s\n' "$value" ;;
    'get --file /example/backup') printf '%s' "$value" ;;
    *) exit 49 ;;
esac
"#,
        )
        .unwrap();
        fs::set_permissions(&stub, fs::Permissions::from_mode(0o700)).unwrap();
        let fixture = Self { _dir: dir, root };
        fixture.store("inherited", "inherited");
        fixture.config("");
        fixture
    }

    fn config(&self, settings: &str) {
        fs::write(
            self.root.join("active/setup.toml"),
            format!("{settings}\n{ENTRIES}"),
        )
        .unwrap();
    }

    fn store(&self, dir: &str, value: &str) {
        let dir = self.root.join(dir);
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("config.toml"), value).unwrap();
    }

    fn run(&self, options: &[&str], args: &[&str]) -> Output {
        let inherited = self.root.join("inherited");
        Command::new(env!("CARGO_BIN_EXE_secsetter"))
            .current_dir(self.root.join("caller"))
            .env("PATH", self.root.join("bin"))
            .env("XDG_CONFIG_HOME", &self.root)
            .env("FNOX_CONFIG_DIR", &inherited)
            .env("EXPECTED_CONFIG_DIR", &inherited)
            .args(options)
            .args(["-c", "../active/setup.toml"])
            .args(args)
            .output()
            .unwrap()
    }

    fn apply(&self, options: &[&str], expected: &str) {
        assert_eq!(success(self.run(options, &["set", "field"])), "Set\n");
        assert_eq!(
            fs::read_to_string(self.root.join("target.xml")).unwrap(),
            format!("<root><url>https://example.test/?token={expected}</url></root>"),
        );
        assert_eq!(
            success(self.run(options, &["restore", "file", "--replace"])),
            "Restored\n"
        );
        assert_eq!(
            fs::read_to_string(self.root.join("restored")).unwrap(),
            expected
        );
    }
}

fn success(output: Output) -> String {
    assert!(
        output.status.success() && output.stderr.is_empty(),
        "{output:?}"
    );
    String::from_utf8(output.stdout).unwrap()
}

fn failure(output: Output, message: &str) {
    assert!(
        !output.status.success() && output.stdout.is_empty(),
        "{output:?}"
    );
    assert!(
        String::from_utf8_lossy(&output.stderr).contains(message),
        "{output:?}"
    );
}

#[test]
fn cli_config_adjacent_and_normal_lookup_apply_to_both_fnox_actions() {
    let fixture = Fixture::new();
    fixture.store("active/fnox", "adjacent");
    fixture.store("active/selected", "configured");
    fixture.store("caller/selected", "override");
    fixture.config(r#"fnox_config_dir = "selected""#);
    assert_eq!(
        success(fixture.run(&[], &["validate"])),
        "Config is valid.\n"
    );
    let status = success(fixture.run(&["--fnox-config-dir", "selected"], &["list"]));
    assert!(status.contains("check\tEnvironment check\tLogin configured\n"));
    assert!(status.contains("field\tURL field\tNot set\n"));
    assert!(status.contains("file\tPrivate file\tNot set\n"));
    assert!(!fixture.root.join("calls").exists());

    fixture.apply(&["--fnox-config-dir", "selected"], "override");
    fixture.apply(&[], "configured");
    fixture.config("");
    fixture.apply(&[], "adjacent");
    fs::remove_file(fixture.root.join("active/fnox/config.toml")).unwrap();
    fixture.apply(&[], "project");
    fs::remove_file(fixture.root.join("caller/fnox.toml")).unwrap();
    fixture.apply(&[], "inherited");
}

#[test]
fn an_explicitly_unusable_store_never_falls_back() {
    let fixture = Fixture::new();
    fixture.store("active/fnox", "adjacent");
    fs::create_dir_all(fixture.root.join("caller/not-a-file/config.toml")).unwrap();
    fixture.config(r#"fnox_config_dir = "not-present""#);
    let check = |options: &[&str]| {
        assert_eq!(
            success(fixture.run(options, &["validate"])),
            "Config is valid.\n"
        );
        failure(fixture.run(options, &["set", "field"]), "read fnox config");
        failure(
            fixture.run(options, &["restore", "file"]),
            "read fnox config",
        );
    };
    check(&[]);
    check(&["--fnox-config-dir", "not-a-file"]);
    if !rustix::process::geteuid().is_root() {
        fixture.store("caller/unreadable", "unreadable");
        fs::set_permissions(
            fixture.root.join("caller/unreadable/config.toml"),
            fs::Permissions::from_mode(0o000),
        )
        .unwrap();
        check(&["--fnox-config-dir", "unreadable"]);
    }
    assert!(!fixture.root.join("calls").exists());
    assert!(!fixture.root.join("restored").exists());
    assert_eq!(
        fs::read_to_string(fixture.root.join("target.xml")).unwrap(),
        "<root/>"
    );
    fixture.config(r#"fnox_config_dir = """#);
    failure(
        fixture.run(&[], &["validate"]),
        "fnox_config_dir must be a non-empty UTF-8 path",
    );
}
