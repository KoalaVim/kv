//! `kv --edit-prompt` end to end, with stub `agents-bridge`, `herdr-app`, `herdr` and `nvim`
//! binaries on `PATH`. The test plays the light KoalaVim in the split pane: it reads what the
//! split was asked to run and writes to the FIFOs the pane would.
#![cfg(unix)]

use serde_json::Value;
use std::fs;
use std::io::Write;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

const KV: &str = env!("CARGO_BIN_EXE_kv");

struct Rig {
    dir: tempfile::TempDir,
}

impl Rig {
    fn new() -> Self {
        let rig = Rig {
            dir: tempfile::TempDir::new().unwrap(),
        };
        fs::create_dir_all(rig.path("bin")).unwrap();
        fs::create_dir_all(rig.path("bridge")).unwrap();
        fs::create_dir_all(rig.path("cfg/kvim-envs/main")).unwrap();
        rig.stub(
            "agents-bridge",
            r#"echo "call fb=[$AGENTS_BRIDGE_FALLBACK_EDITOR] args=[$*]" >> "$RIG/bridge.log"
[ "$1" = editor ] && shift
case "$(cat "$RIG/mode" 2>/dev/null)" in
  opened) exit 0 ;;
esac
# no editor client took it, or the pane is not one: the fallback editor
exec sh -c "$AGENTS_BRIDGE_FALLBACK_EDITOR \"\$@\"" sh "$@"
"#,
        );
        rig.stub(
            "herdr-app",
            r#"if [ "$1" = ls ]; then
  echo '{"spaces":[{"tabs":[{"id":"tab1","terminals":[{"terminal":"t1","pane":"p1"}]}]}]}'
elif [ "$1" = do ] && [ "$2" = pane.split ]; then
  printf '%s' "$3" > "$RIG/split.json"
  echo '{}'
else
  exit 2
fi
"#,
        );
        rig.stub(
            "herdr",
            r#"echo "$*" >> "$RIG/herdr.log"
if [ "$1 $2" = "pane split" ]; then
  echo '{"id":"cli","result":{"type":"pane_info","pane":{"pane_id":"p9"}}}'
fi
"#,
        );
        rig.stub(
            "nvim",
            r#"{
  echo "mode=$KOALA_MODE file=$KOALA_EDIT_PROMPT_FILE args=$* agent=$KOALA_EDIT_PROMPT_AGENT nosession=$KOALA_NO_SESSION"
} > "$RIG/nvim.log"
exit "$(cat "$RIG/nvim-exit" 2>/dev/null || echo 0)"
"#,
        );
        rig
    }

    fn path(&self, p: &str) -> PathBuf {
        self.dir.path().join(p)
    }

    fn stub(&self, name: &str, body: &str) {
        let p = self.path("bin").join(name);
        fs::write(&p, format!("#!/bin/sh\n{body}")).unwrap();
        fs::set_permissions(&p, fs::Permissions::from_mode(0o755)).unwrap();
    }

    fn set_mode(&self, mode: &str) {
        fs::write(self.path("mode"), mode).unwrap();
    }

    /// `bridge.json` naming the stub bridge, plus extra top-level JSON.
    fn bridge_json(&self, extra: &str) {
        let editor = format!("{} editor", self.path("bin/agents-bridge").display());
        fs::write(
            self.path("bridge/bridge.json"),
            format!(r#"{{"port":1,"token":"t","editor":"{editor}"{extra}}}"#),
        )
        .unwrap();
    }

    fn prompt(&self) -> PathBuf {
        let p = self.path("prompt.md");
        fs::write(&p, "the prompt").unwrap();
        p
    }

    fn kv(&self, args: &[&str], host: Option<(&str, &str)>) -> Child {
        self.kv_with(args, host, &[])
    }

    fn kv_with(&self, args: &[&str], host: Option<(&str, &str)>, extra: &[(&str, &str)]) -> Child {
        let mut cmd = Command::new(KV);
        cmd.args(args)
            .env_clear()
            .env(
                "PATH",
                format!("{}:/usr/bin:/bin", self.path("bin").display()),
            )
            .env("HOME", self.path("home"))
            .env("RIG", self.dir.path())
            .env("AGENTS_BRIDGE_DIR", self.path("bridge"))
            .env("XDG_CONFIG_HOME", self.path("cfg"))
            .env("XDG_DATA_HOME", self.path("data"))
            .env("KOALA_EDIT_PROMPT_READY_TIMEOUT_MS", "600")
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        cmd.envs(extra.iter().copied());
        if let Some((k, v)) = host {
            cmd.env(k, v);
            if k == "HC_TERMINAL_ID" {
                cmd.env("HC_TERMINAL_SOCKET", "/s");
            }
        }
        cmd.spawn().unwrap()
    }

    fn wait_file(&self, name: &str) -> String {
        let p = self.path(name);
        let end = Instant::now() + Duration::from_secs(10);
        while Instant::now() < end {
            if let Ok(s) = fs::read_to_string(&p) {
                if !s.is_empty() {
                    return s;
                }
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        panic!("{name} never appeared");
    }

    fn log(&self, name: &str) -> String {
        fs::read_to_string(self.path(name)).unwrap_or_default()
    }
}

fn finish(child: Child) -> (i32, String) {
    let out = child.wait_with_output().unwrap();
    (
        out.status.code().unwrap_or(-1),
        String::from_utf8_lossy(&out.stderr).into_owned(),
    )
}

/// The pane's env as the split asked for it.
fn split_env(split: &Value) -> serde_json::Map<String, Value> {
    split["env"].as_object().unwrap().clone()
}

fn say(fifo: &str, line: &str) {
    let mut f = fs::OpenOptions::new().write(true).open(fifo).unwrap();
    writeln!(f, "{line}").unwrap();
}

fn s(v: &Value) -> &str {
    v.as_str().unwrap()
}

fn dead_pid() -> u32 {
    let mut c = Command::new("true").spawn().unwrap();
    let pid = c.id();
    c.wait().unwrap();
    pid
}

#[test]
fn subscribed_koalavim_route_hands_the_call_to_the_bridge() {
    let rig = Rig::new();
    rig.bridge_json("");
    rig.set_mode("opened");
    let file = rig.prompt();
    let child = rig.kv(
        &["--edit-prompt", file.to_str().unwrap(), "+7"],
        Some(("HC_TERMINAL_ID", "t1")),
    );
    let (code, err) = finish(child);
    assert_eq!(code, 0, "{err}");
    let log = rig.log("bridge.log");
    assert!(
        log.contains(&format!("args=[editor {} +7]", file.display()))
            || log.contains(&format!("args=[{} +7]", file.display())),
        "{log}"
    );
    // this binary is the fallback editor
    assert!(log.contains("--edit-prompt --fallback"), "{log}");
    assert!(
        !rig.path("split.json").exists(),
        "no pane for a subscribed KoalaVim"
    );
}

#[test]
fn fallback_opens_a_pane_waits_for_ready_and_asks_the_bridge_again() {
    let rig = Rig::new();
    rig.bridge_json("");
    let file = rig.prompt();
    let child = rig.kv(
        &["--edit-prompt", file.to_str().unwrap()],
        Some(("HC_TERMINAL_ID", "t1")),
    );
    let split: Value = serde_json::from_str(&rig.wait_file("split.json")).unwrap();
    // defaults: no editor_pane in bridge.json
    assert_eq!(s(&split["pane"]), "p1");
    assert_eq!(s(&split["direction"]), "right");
    assert_eq!(split["size"], 0.5);
    assert_eq!(split["focus"], true);
    let argv: Vec<&str> = split["argv"].as_array().unwrap().iter().map(s).collect();
    assert_eq!(&argv[1..3], ["--edit-prompt", "--pane"]);
    assert_eq!(*argv.last().unwrap(), file.to_str().unwrap());
    let env = split_env(&split);
    assert_eq!(s(&env["KOALA_EDIT_PROMPT_AGENT"]), "app:t1@/s");
    assert_eq!(
        s(&env["AGENTS_BRIDGE_DIR"]),
        rig.path("bridge").to_str().unwrap()
    );
    // the pane joined the bridge
    rig.set_mode("opened");
    say(s(&env["KOALA_EDIT_PROMPT_READY"]), "ready");
    let (code, err) = finish(child);
    assert_eq!(code, 0, "{err}");
    let log = rig.log("bridge.log");
    let calls: Vec<&str> = log.lines().collect();
    assert_eq!(calls.len(), 2, "{log}");
    assert!(
        calls[0].contains("--edit-prompt --fallback") || calls[0].contains("fb=[/"),
        "{log}"
    );
    // the second call cannot start another pane
    assert!(calls[1].contains("fb=[false]"), "{log}");
}

#[test]
fn pane_layout_comes_from_the_bridges_editor_pane() {
    let rig = Rig::new();
    rig.bridge_json(r#","editor_pane":{"direction":"down","size":0.35}"#);
    let file = rig.prompt();
    let child = rig.kv(
        &["--edit-prompt", file.to_str().unwrap()],
        Some(("HC_TERMINAL_ID", "t1")),
    );
    let split: Value = serde_json::from_str(&rig.wait_file("split.json")).unwrap();
    assert_eq!(s(&split["direction"]), "down");
    assert_eq!(split["size"], 0.35);
    rig.set_mode("opened");
    say(s(&split_env(&split)["KOALA_EDIT_PROMPT_READY"]), "ready");
    assert_eq!(finish(child).0, 0);
}

#[test]
fn herdr_split_uses_the_split_panes_share_as_ratio() {
    let rig = Rig::new();
    rig.bridge_json(r#","editor_pane":{"direction":"down","size":0.35}"#);
    let file = rig.prompt();
    let child = rig.kv(
        &["--edit-prompt", file.to_str().unwrap()],
        Some(("HERDR_PANE_ID", "w1-1")),
    );
    let log = rig.wait_file("herdr.log");
    let split_line = log.lines().find(|l| l.starts_with("pane split")).unwrap();
    assert!(
        split_line.starts_with("pane split w1-1 --direction down --ratio 0.6500 --focus"),
        "{split_line}"
    );
    assert!(
        split_line.contains("--env KOALA_EDIT_PROMPT_AGENT=herdr:w1-1"),
        "{split_line}"
    );
    // `pane run` types the command into the new pane's shell: exec, so the pane ends with it
    let end = Instant::now() + Duration::from_secs(10);
    let run_line = loop {
        if let Some(l) = rig
            .log("herdr.log")
            .lines()
            .find(|l| l.starts_with("pane run p9"))
        {
            break l.to_string();
        }
        assert!(Instant::now() < end, "no pane run");
        std::thread::sleep(Duration::from_millis(20));
    };
    assert!(
        run_line.contains("exec ") && run_line.contains("--edit-prompt --pane"),
        "{run_line}"
    );
    let ready = split_line
        .split_whitespace()
        .find_map(|w| w.strip_prefix("KOALA_EDIT_PROMPT_READY="))
        .unwrap()
        .to_string();
    rig.set_mode("opened");
    say(&ready, "ready");
    assert_eq!(finish(child).0, 0);
}

#[test]
fn ready_timeout_falls_back_to_waiting_for_the_pane() {
    let rig = Rig::new();
    rig.bridge_json("");
    let file = rig.prompt();
    let child = rig.kv(
        &["--edit-prompt", file.to_str().unwrap()],
        Some(("HC_TERMINAL_ID", "t1")),
    );
    let split: Value = serde_json::from_str(&rig.wait_file("split.json")).unwrap();
    let env = split_env(&split);
    let done = s(&env["KOALA_EDIT_PROMPT_DONE"]).to_string();
    // no "ready": after the timeout the pane is told to edit the file itself
    let direct = Path::new(&done).with_file_name("direct");
    let end = Instant::now() + Duration::from_secs(10);
    while !direct.exists() {
        assert!(Instant::now() < end, "never told the pane to edit directly");
        std::thread::sleep(Duration::from_millis(20));
    }
    // the bridge was not asked again
    assert_eq!(rig.log("bridge.log").lines().count(), 1);
    say(&done, "0");
    let (code, err) = finish(child);
    assert_eq!(code, 0, "{err}");
}

#[test]
fn the_wait_ends_with_the_panes_exit_status() {
    let rig = Rig::new();
    rig.bridge_json("");
    let file = rig.prompt();
    let child = rig.kv(
        &["--edit-prompt", file.to_str().unwrap()],
        Some(("HC_TERMINAL_ID", "t1")),
    );
    let split: Value = serde_json::from_str(&rig.wait_file("split.json")).unwrap();
    say(s(&split_env(&split)["KOALA_EDIT_PROMPT_DONE"]), "3");
    assert_eq!(finish(child).0, 3);
}

#[test]
fn a_bridge_that_does_not_report_opened_leaves_the_pane_editing_the_file() {
    let rig = Rig::new();
    rig.bridge_json("");
    let file = rig.prompt();
    let child = rig.kv(
        &["--edit-prompt", file.to_str().unwrap()],
        Some(("HC_TERMINAL_ID", "t1")),
    );
    let split: Value = serde_json::from_str(&rig.wait_file("split.json")).unwrap();
    let env = split_env(&split);
    // mode stays "fallback": the second call is refused, and must not start another pane
    say(s(&env["KOALA_EDIT_PROMPT_READY"]), "ready");
    let done = s(&env["KOALA_EDIT_PROMPT_DONE"]).to_string();
    let end = Instant::now() + Duration::from_secs(10);
    while rig.log("bridge.log").lines().count() < 2 {
        assert!(Instant::now() < end, "no second call");
        std::thread::sleep(Duration::from_millis(20));
    }
    // the pane dies without a word: the agent keeps its input
    let pid = Path::new(&done).with_file_name("pane.pid");
    fs::write(pid, dead_pid().to_string()).unwrap();
    let (code, _) = finish(child);
    assert_eq!(code, 1);
}

#[test]
fn without_a_bridge_it_splits_and_waits_like_a_plain_editor() {
    let rig = Rig::new(); // no bridge.json
    let file = rig.prompt();
    let child = rig.kv(
        &["--edit-prompt", file.to_str().unwrap()],
        Some(("HC_TERMINAL_ID", "t1")),
    );
    let split: Value = serde_json::from_str(&rig.wait_file("split.json")).unwrap();
    // default layout, and the pane does not try to join a bridge
    assert_eq!(s(&split["direction"]), "right");
    assert_eq!(split["size"], 0.5);
    let env = split_env(&split);
    assert!(env.get("KOALA_EDIT_PROMPT_AGENT").is_none());
    assert!(env.get("KOALA_EDIT_PROMPT_READY").is_none());
    say(s(&env["KOALA_EDIT_PROMPT_DONE"]), "0");
    let (code, err) = finish(child);
    assert_eq!(code, 0, "{err}");
    assert!(!rig.path("bridge.log").exists());
}

#[test]
fn outside_a_pane_host_the_light_koalavim_runs_in_place() {
    let rig = Rig::new();
    let file = rig.prompt();
    fs::write(rig.path("nvim-exit"), "4").unwrap();
    let child = rig.kv(
        &[
            "--edit-prompt",
            "--nvim-bin-path",
            rig.path("bin/nvim").to_str().unwrap(),
            file.to_str().unwrap(),
        ],
        None,
    );
    let (code, err) = finish(child);
    assert_eq!(code, 4, "{err}");
    let log = rig.log("nvim.log");
    assert!(log.contains("mode=edit-prompt"), "{log}");
    assert!(log.contains(&format!("file={}", file.display())), "{log}");
    assert!(log.contains("nosession=1"), "{log}");
    // the file goes through the environment, not as an nvim argument
    assert!(log.contains("args= agent="), "{log}");
    assert!(!rig.path("split.json").exists());
}

#[test]
fn pane_stage_runs_nvim_in_the_mode_and_reports_its_status() {
    let rig = Rig::new();
    let file = rig.prompt();
    let done = rig.path("done");
    assert!(Command::new("mkfifo")
        .arg(&done)
        .status()
        .unwrap()
        .success());
    fs::write(rig.path("nvim-exit"), "6").unwrap();
    let child = rig.kv_with(
        &[
            "--edit-prompt",
            "--pane",
            "--nvim-bin-path",
            rig.path("bin/nvim").to_str().unwrap(),
            file.to_str().unwrap(),
        ],
        None,
        &[
            ("KOALA_EDIT_PROMPT_DONE", done.to_str().unwrap()),
            ("KOALA_EDIT_PROMPT_AGENT", "app:t1@/s"),
        ],
    );
    // the waiting kv holds the FIFO open: play it
    let reader = fs::OpenOptions::new()
        .read(true)
        .write(true)
        .open(&done)
        .unwrap();
    let (code, err) = finish(child);
    assert_eq!(code, 6, "{err}");
    let mut line = String::new();
    std::io::BufRead::read_line(&mut std::io::BufReader::new(reader), &mut line).unwrap();
    assert_eq!(line.trim(), "6");
    let log = rig.log("nvim.log");
    assert!(
        log.contains("mode=edit-prompt") && log.contains("agent=app:t1@/s"),
        "{log}"
    );
    // it reported its pid, for the waiter to tell a closed pane from a slow one
    assert!(rig.path("pane.pid").exists());
}
