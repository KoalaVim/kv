//! `kv --edit-prompt <file>`: an agent's `$EDITOR` that edits its prompt in a light KoalaVim.
//!
//! Three stages, picked by the (hidden) flags:
//! - entry (no flag): the agent's `$EDITOR` call. With agents-bridge running, hand the call to
//!   `agents-bridge editor` (a KoalaVim already subscribed for the agent takes the prompt there)
//!   with this binary as its fallback editor. Without a bridge, split the agent's pane and wait.
//! - `--fallback`: run by `agents-bridge editor` when no editor client took the prompt. Split the
//!   agent's pane, wait until the light KoalaVim in it has joined the bridge, then ask the bridge
//!   again: the pane is now an editor client, so the bridge routes the prompt to it and answers
//!   `opened`, which releases the agent.
//! - `--pane`: the light KoalaVim itself, started in the split pane (or in place).
use crate::cli::Cli;
use crate::launcher;
use serde_json::{json, Value};
use std::ffi::OsString;
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

/// How long the fallback waits for the pane's light KoalaVim to join the bridge
/// (`KOALA_EDIT_PROMPT_READY_TIMEOUT_MS` shortens it for tests).
const READY_TIMEOUT: Duration = Duration::from_secs(5);
/// How long a pane that never reports its pid is trusted to be starting.
const PANE_START_GRACE: Duration = Duration::from_secs(60);
const POLL: Duration = Duration::from_millis(25);

pub const ENV_AGENT: &str = "KOALA_EDIT_PROMPT_AGENT";
pub const ENV_FILE: &str = "KOALA_EDIT_PROMPT_FILE";
pub const ENV_READY: &str = "KOALA_EDIT_PROMPT_READY";
pub const ENV_DONE: &str = "KOALA_EDIT_PROMPT_DONE";
/// The bridge's `editor` command: the pane runs it for the agent once it has joined the bridge, so
/// the agent's `$EDITOR` call returns at once (KoalaVim's proxy did the same before the bridge).
pub const ENV_ASK: &str = "KOALA_EDIT_PROMPT_ASK";

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Direction {
    Right,
    Down,
}

impl Direction {
    fn as_str(self) -> &'static str {
        match self {
            Direction::Right => "right",
            Direction::Down => "down",
        }
    }
}

/// Where the prompt pane goes, from `editor_pane` in `bridge.json`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct EditorPane {
    pub direction: Direction,
    /// The new pane's share of the split pane, 0..1.
    pub size: f64,
}

impl Default for EditorPane {
    fn default() -> Self {
        EditorPane {
            direction: Direction::Right,
            size: 0.5,
        }
    }
}

/// What kv reads from agents-bridge's `bridge.json`.
#[derive(Debug, Clone, PartialEq)]
pub struct BridgeInfo {
    /// The `$EDITOR` value of the running bridge (`<agents-bridge> editor`).
    pub editor: Option<String>,
    pub editor_pane: EditorPane,
}

fn var(name: &str) -> Option<String> {
    std::env::var(name).ok().filter(|v| !v.is_empty())
}

/// The bridge's state dir: `$AGENTS_BRIDGE_DIR`, else the per-OS default.
pub fn bridge_state_dir() -> PathBuf {
    if let Some(dir) = var("AGENTS_BRIDGE_DIR") {
        return PathBuf::from(dir);
    }
    let home = || {
        var("HOME")
            .or_else(|| var("USERPROFILE"))
            .unwrap_or_default()
    };
    if cfg!(target_os = "macos") {
        PathBuf::from(home()).join("Library/Application Support/agents-bridge")
    } else if cfg!(windows) {
        let base = var("LOCALAPPDATA")
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from(home()).join("AppData").join("Local"));
        base.join("agents-bridge")
    } else {
        var("XDG_STATE_HOME")
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from(home()).join(".local/state"))
            .join("agents-bridge")
    }
}

/// `editor_pane` of a parsed `bridge.json`. Anything missing or invalid takes its default.
pub fn parse_editor_pane(json: &Value) -> EditorPane {
    let mut pane = EditorPane::default();
    let Some(section) = json.get("editor_pane").and_then(Value::as_object) else {
        return pane;
    };
    match section.get("direction").and_then(Value::as_str) {
        Some("right") => pane.direction = Direction::Right,
        Some("down") => pane.direction = Direction::Down,
        _ => {}
    }
    if let Some(size) = section.get("size").and_then(Value::as_f64) {
        if size > 0.0 && size < 1.0 {
            pane.size = size;
        }
    }
    pane
}

/// Parse `bridge.json`'s text. `None` when it is not a JSON object.
pub fn parse_bridge_info(raw: &str) -> Option<BridgeInfo> {
    let json: Value = serde_json::from_str(raw).ok()?;
    json.as_object()?;
    Some(BridgeInfo {
        editor: json
            .get("editor")
            .and_then(Value::as_str)
            .filter(|e| !e.is_empty())
            .map(str::to_string),
        editor_pane: parse_editor_pane(&json),
    })
}

/// `bridge.json` of the running bridge, when it is there.
pub fn read_bridge_info(dir: &Path) -> Option<BridgeInfo> {
    parse_bridge_info(&fs::read_to_string(dir.join("bridge.json")).ok()?)
}

/// The program of a command line such as `"/a b/agents-bridge" editor`: a double-quoted
/// path, or the text up to the first space.
pub fn command_program(cmd: &str) -> String {
    if let Some(rest) = cmd.strip_prefix('"') {
        return rest.split('"').next().unwrap_or("").to_string();
    }
    cmd.split(' ').next().unwrap_or("").to_string()
}

#[cfg(unix)]
fn is_executable(path: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt;
    fs::metadata(path)
        .map(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
        .unwrap_or(false)
}

#[cfg(not(unix))]
fn is_executable(path: &Path) -> bool {
    path.is_file()
}

fn program_usable(program: &str) -> bool {
    if program.is_empty() {
        return false;
    }
    if program.contains('/') || program.contains('\\') {
        return is_executable(Path::new(program));
    }
    std::env::var_os("PATH")
        .map(|paths| std::env::split_paths(&paths).any(|d| is_executable(&d.join(program))))
        .unwrap_or(false)
}

/// The bridge's `editor` command, when it is set and its program is executable.
pub fn usable_bridge_editor(info: &BridgeInfo) -> Option<String> {
    let editor = info.editor.as_ref()?;
    program_usable(&command_program(editor)).then(|| editor.clone())
}

/// The agent's key, as `agents-bridge editor` derives it (agents-bridge SPEC 5.2).
pub fn caller_key() -> Option<String> {
    if let Some(agent) = var("AGENTS_BRIDGE_AGENT") {
        return Some(agent);
    }
    let scoped = |id: String, prefix: &str, sock: &str| match var(sock) {
        Some(s) => format!("{prefix}:{id}@{s}"),
        None => format!("{prefix}:{id}"),
    };
    if let Some(id) = var("HERDR_PANE_ID") {
        return Some(scoped(id, "herdr", "HERDR_SOCKET_PATH"));
    }
    var("HC_TERMINAL_ID").map(|id| scoped(id, "app", "HC_TERMINAL_SOCKET"))
}

/// The pane host the agent runs in. The innermost wins, as for the key.
#[derive(Debug, Clone, PartialEq)]
pub enum Host {
    Herdr { pane: String },
    HerdrApp { terminal: String },
}

pub fn detect_host() -> Option<Host> {
    if let Some(pane) = var("HERDR_PANE_ID") {
        return Some(Host::Herdr { pane });
    }
    var("HC_TERMINAL_ID").map(|terminal| Host::HerdrApp { terminal })
}

/// Quote a word for `sh`.
pub fn sh_quote(word: &str) -> String {
    if !word.is_empty()
        && word
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "_-./=:@+,%".contains(c))
    {
        return word.to_string();
    }
    format!("'{}'", word.replace('\'', "'\\''"))
}

/// The environment the prompt pane needs from the agent's own: the pane starts with its host's.
fn passthrough_env() -> Vec<(String, String)> {
    [
        "PATH",
        "AGENTS_BRIDGE_DIR",
        "KV_ENV",
        "XDG_CONFIG_HOME",
        "XDG_DATA_HOME",
        "XDG_STATE_HOME",
        "XDG_CACHE_HOME",
        "HERDR_APP_HOME",
    ]
    .iter()
    .filter_map(|k| var(k).map(|v| (k.to_string(), v)))
    .collect()
}

/// `kv` (this binary) with the flags a re-run needs to find the same env and nvim.
fn self_args(cli: &Cli, stage: &str) -> Result<Vec<String>, String> {
    let exe = std::env::current_exe().map_err(|e| format!("cannot find the kv binary: {e}"))?;
    let mut args = vec![
        exe.to_string_lossy().into_owned(),
        "--edit-prompt".to_string(),
        stage.to_string(),
    ];
    if let Some(env) = &cli.env {
        args.push("--env".into());
        args.push(env.clone());
    }
    if let Some(nvim) = &cli.nvim_bin_path {
        args.push("--nvim-bin-path".into());
        args.push(nvim.to_string_lossy().into_owned());
    }
    Ok(args)
}

/// The prompt file and any other arguments the agent gave (`+<line>`), in order.
fn prompt_file(cli: &Cli) -> Result<OsString, String> {
    cli.nvim_args
        .iter()
        .find(|a| !a.to_string_lossy().starts_with('+'))
        .cloned()
        .ok_or_else(|| "--edit-prompt needs the prompt file".to_string())
}

// ---------------------------------------------------------------- pane split

/// What a split needs.
pub struct SplitRequest {
    pub host: Host,
    pub pane: EditorPane,
    /// The pane's program and arguments.
    pub argv: Vec<String>,
    pub env: Vec<(String, String)>,
    pub folder: Option<String>,
}

fn run_capture(cmd: &mut Command, what: &str) -> Result<String, String> {
    let out = cmd
        .stdin(Stdio::null())
        .output()
        .map_err(|e| format!("{what}: {e}"))?;
    if !out.status.success() {
        return Err(format!(
            "{what} failed: {}",
            String::from_utf8_lossy(&out.stderr).trim()
        ));
    }
    Ok(String::from_utf8_lossy(&out.stdout).into_owned())
}

/// The pane showing a herdr-app terminal, from `herdr-app ls` (`pane.split` takes pane ids).
pub fn pane_of_terminal(ls: &str, terminal: &str) -> Option<String> {
    let json: Value = serde_json::from_str(ls).ok()?;
    json.get("spaces")?
        .as_array()?
        .iter()
        .flat_map(|s| {
            s.get("tabs")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
        })
        .flat_map(|t| {
            t.get("terminals")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
        })
        .find(|t| t.get("terminal").and_then(Value::as_str) == Some(terminal))
        .and_then(|t| t.get("pane").and_then(Value::as_str))
        .map(str::to_string)
}

/// The arguments of `herdr-app do pane.split <json>`.
pub fn herdr_app_split_json(req: &SplitRequest, pane: &str) -> Value {
    let env: serde_json::Map<String, Value> = req
        .env
        .iter()
        .map(|(k, v)| (k.clone(), Value::String(v.clone())))
        .collect();
    let mut json = json!({
        "pane": pane,
        "direction": req.pane.direction.as_str(),
        // herdr-app: the new pane's own share
        "size": req.pane.size,
        "argv": req.argv,
        "env": env,
        "labels": { "koala.edit-prompt": "pane" },
        "focus": true,
    });
    if let Some(folder) = &req.folder {
        json["folder"] = Value::String(folder.clone());
    }
    json
}

/// `--ratio` for `herdr pane split`: herdr's ratio is the share of the pane that is split (the
/// first child), the new pane takes the rest.
pub fn herdr_ratio(size: f64) -> f64 {
    1.0 - size
}

/// The new pane's id in `herdr pane split`'s JSON reply.
pub fn herdr_new_pane(reply: &str) -> Option<String> {
    let json: Value = serde_json::from_str(reply).ok()?;
    let pane = json
        .pointer("/result/pane/pane_id")
        .or_else(|| json.pointer("/pane/pane_id"))
        .or_else(|| json.get("pane_id"))?;
    pane.as_str().map(str::to_string)
}

fn split(req: &SplitRequest) -> Result<(), String> {
    match &req.host {
        Host::HerdrApp { terminal } => {
            let ls = run_capture(Command::new("herdr-app").arg("ls"), "herdr-app ls")?;
            let pane = pane_of_terminal(&ls, terminal)
                .ok_or_else(|| format!("herdr-app shows no pane for terminal {terminal}"))?;
            let json = herdr_app_split_json(req, &pane).to_string();
            let reply = run_capture(
                Command::new("herdr-app").args(["do", "pane.split", &json]),
                "herdr-app do pane.split",
            )?;
            if let Ok(v) = serde_json::from_str::<Value>(&reply) {
                if let Some(err) = v.get("error") {
                    return Err(format!("herdr-app pane.split: {err}"));
                }
            }
            Ok(())
        }
        Host::Herdr { pane } => {
            let mut cmd = Command::new("herdr");
            cmd.args(["pane", "split", pane, "--direction"])
                .arg(req.pane.direction.as_str())
                .arg("--ratio")
                .arg(format!("{:.4}", herdr_ratio(req.pane.size)))
                .arg("--focus");
            if let Some(folder) = &req.folder {
                cmd.args(["--cwd", folder]);
            }
            for (k, v) in &req.env {
                cmd.arg("--env").arg(format!("{k}={v}"));
            }
            let reply = run_capture(&mut cmd, "herdr pane split")?;
            let new_pane = herdr_new_pane(&reply)
                .ok_or_else(|| "herdr pane split did not name the new pane".to_string())?;
            // The pane starts a shell: `exec` makes the pane end with the editor.
            let line = format!(
                "exec {}",
                req.argv
                    .iter()
                    .map(|a| sh_quote(a))
                    .collect::<Vec<_>>()
                    .join(" ")
            );
            run_capture(
                Command::new("herdr").args(["pane", "run", &new_pane, &line]),
                "herdr pane run",
            )?;
            Ok(())
        }
    }
}

// --------------------------------------------------------------------- FIFOs

/// The files one prompt pane shares with the kv that waits for it.
struct Rendezvous {
    dir: PathBuf,
    ready: PathBuf,
    done: PathBuf,
    /// Our ends of the FIFOs, open before the pane starts: a line the pane writes at once is
    /// kept for us, and the FIFOs never read as closed.
    ready_end: Fifo,
    done_end: Fifo,
}

impl Rendezvous {
    #[cfg(unix)]
    fn create() -> Result<Self, String> {
        let dir = std::env::temp_dir().join(format!(
            "kv-edit-prompt-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0)
        ));
        fs::create_dir_all(&dir).map_err(|e| format!("cannot create {}: {e}", dir.display()))?;
        let (ready, done) = (dir.join("ready"), dir.join("done"));
        for fifo in [&ready, &done] {
            run_capture(Command::new("mkfifo").arg(fifo), "mkfifo")?;
        }
        Ok(Rendezvous {
            ready_end: Fifo::open(&ready)?,
            done_end: Fifo::open(&done)?,
            ready,
            done,
            dir,
        })
    }

    #[cfg(not(unix))]
    fn create() -> Result<Self, String> {
        Err("the prompt pane is not supported on this OS".to_string())
    }

    fn pid_file(&self) -> PathBuf {
        pid_file_of(&self.done)
    }

    /// Tell the pane the bridge hand-off failed: it edits the file directly.
    fn mark_direct(&self) {
        let _ = fs::write(direct_marker_of(&self.done), "");
    }
}

impl Drop for Rendezvous {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.dir);
    }
}

pub fn pid_file_of(done: &Path) -> PathBuf {
    done.with_file_name("pane.pid")
}

pub fn direct_marker_of(done: &Path) -> PathBuf {
    done.with_file_name("direct")
}

#[derive(Debug, PartialEq)]
enum Wait {
    Message(String),
    Timeout,
    /// The pane's process is gone and said nothing.
    Dead,
}

/// Our end of a FIFO: opened read-write and non-blocking, so opening never waits for the pane
/// and reading never sees an end of file.
struct Fifo {
    #[cfg(unix)]
    file: fs::File,
}

impl Fifo {
    #[cfg(unix)]
    fn open(path: &Path) -> Result<Self, String> {
        use std::os::unix::fs::OpenOptionsExt;
        let file = fs::OpenOptions::new()
            .read(true)
            .write(true)
            .custom_flags(libc::O_NONBLOCK)
            .open(path)
            .map_err(|e| format!("cannot open {}: {e}", path.display()))?;
        Ok(Fifo { file })
    }

    #[cfg(not(unix))]
    fn open(_path: &Path) -> Result<Self, String> {
        Err("the prompt pane is not supported on this OS".to_string())
    }

    /// Wait for a line, until `timeout` (if any) or `dead` says the writer is gone.
    #[cfg(unix)]
    fn wait_line(
        &mut self,
        timeout: Option<Duration>,
        dead: &mut dyn FnMut() -> bool,
    ) -> Result<Wait, String> {
        let start = Instant::now();
        let mut got = Vec::new();
        let mut buf = [0u8; 256];
        loop {
            match self.file.read(&mut buf) {
                Ok(n) if n > 0 => {
                    got.extend_from_slice(&buf[..n]);
                    if got.contains(&b'\n') {
                        let text = String::from_utf8_lossy(&got);
                        return Ok(Wait::Message(
                            text.lines().next().unwrap_or("").trim().to_string(),
                        ));
                    }
                }
                Ok(_) => {}
                Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {}
                Err(e) => return Err(format!("cannot read the pane's FIFO: {e}")),
            }
            if timeout.is_some_and(|t| start.elapsed() >= t) {
                return Ok(Wait::Timeout);
            }
            if dead() {
                return Ok(Wait::Dead);
            }
            std::thread::sleep(POLL);
        }
    }

    #[cfg(not(unix))]
    fn wait_line(
        &mut self,
        _timeout: Option<Duration>,
        _dead: &mut dyn FnMut() -> bool,
    ) -> Result<Wait, String> {
        Err("the prompt pane is not supported on this OS".to_string())
    }
}

/// Write a line to a FIFO without blocking; nobody listening is not an error.
pub fn signal(fifo: &Path, line: &str) {
    #[cfg(unix)]
    {
        use std::io::Write;
        use std::os::unix::fs::OpenOptionsExt;
        if let Ok(mut f) = fs::OpenOptions::new()
            .write(true)
            .custom_flags(libc::O_NONBLOCK)
            .open(fifo)
        {
            let _ = writeln!(f, "{line}");
        }
    }
    #[cfg(not(unix))]
    let _ = (fifo, line);
}

fn process_alive(pid: u32) -> bool {
    Command::new("kill")
        .args(["-0", &pid.to_string()])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .map(|s| s.success())
        .unwrap_or(true)
}

/// Whether the pane's process ended: it reports its pid when it starts, and has a grace
/// period to do so.
fn pane_gone(pid_file: &Path, since: Instant) -> bool {
    match fs::read_to_string(pid_file)
        .ok()
        .and_then(|s| s.trim().parse().ok())
    {
        Some(pid) => !process_alive(pid),
        None => since.elapsed() >= PANE_START_GRACE,
    }
}

// -------------------------------------------------------------------- stages

/// `kv --edit-prompt`: returns the exit code `kv` ends with.
pub fn run(cli: Cli) -> Result<i32, String> {
    if cli.pane {
        return run_pane(&cli);
    }
    let file = prompt_file(&cli)?;
    let info = read_bridge_info(&bridge_state_dir());
    let bridge_editor = info.as_ref().and_then(usable_bridge_editor);
    if cli.fallback {
        return run_fallback(&cli, &file, info.as_ref(), bridge_editor.as_deref());
    }
    let opted_out = var("KOALA_EDITOR_NO_BRIDGE").is_some_and(|v| v != "0");
    match bridge_editor {
        Some(editor) if !opted_out => hand_off(&cli, &editor),
        _ => run_fallback(&cli, &file, info.as_ref(), None),
    }
}

/// `sh -c '<editor> "$@"'`: the bridge's `editor` value is a command line.
fn editor_command(editor: &str, args: &[OsString]) -> Command {
    let mut cmd = Command::new("sh");
    cmd.arg("-c")
        .arg(format!("{editor} \"$@\""))
        .arg("sh")
        .args(args);
    cmd
}

/// Hand the call to `agents-bridge editor`, with this binary as the fallback editor.
fn hand_off(cli: &Cli, editor: &str) -> Result<i32, String> {
    let fallback = self_args(cli, "--fallback")?
        .iter()
        .map(|a| sh_quote(a))
        .collect::<Vec<_>>()
        .join(" ");
    let mut cmd = editor_command(editor, &cli.nvim_args);
    cmd.env("AGENTS_BRIDGE_FALLBACK_EDITOR", fallback);
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        let err = cmd.exec();
        Err(format!("cannot run the bridge's editor: {err}"))
    }
    #[cfg(not(unix))]
    {
        let status = cmd
            .status()
            .map_err(|e| format!("cannot run the bridge's editor: {e}"))?;
        Ok(status.code().unwrap_or(1))
    }
}

/// Open the light KoalaVim for the prompt, in a pane split off the agent's, and see it through.
///
/// `bridge_editor` is set when the pane may join the bridge (the fallback stage, with a running
/// bridge).
fn run_fallback(
    cli: &Cli,
    file: &OsString,
    info: Option<&BridgeInfo>,
    bridge_editor: Option<&str>,
) -> Result<i32, String> {
    let Some(host) = detect_host() else {
        // Outside a pane host: in the agent's terminal.
        return launcher::launch_edit_prompt(cli, file);
    };
    if let (Some(editor), Some(agent)) = (bridge_editor, caller_key()) {
        return open_and_return(cli, file, info, host, editor, agent);
    }
    let mut rendezvous = Rendezvous::create()?;
    let mut env = passthrough_env();
    env.push((
        ENV_DONE.into(),
        rendezvous.done.to_string_lossy().into_owned(),
    ));
    if let (Some(_), Some(agent)) = (bridge_editor, caller_key()) {
        env.push((ENV_AGENT.into(), agent));
        env.push((
            ENV_READY.into(),
            rendezvous.ready.to_string_lossy().into_owned(),
        ));
    }
    let joins_bridge = env.iter().any(|(k, _)| k == ENV_AGENT);
    let mut argv = self_args(cli, "--pane")?;
    argv.push(file.to_string_lossy().into_owned());
    let req = SplitRequest {
        host,
        pane: info.map(|i| i.editor_pane).unwrap_or_default(),
        argv,
        env,
        folder: std::env::current_dir()
            .ok()
            .map(|d| d.to_string_lossy().into_owned()),
    };
    split(&req)?;
    let since = Instant::now();

    if joins_bridge {
        let timeout = var("KOALA_EDIT_PROMPT_READY_TIMEOUT_MS")
            .and_then(|ms| ms.parse().ok())
            .map(Duration::from_millis)
            .unwrap_or(READY_TIMEOUT);
        let ready = rendezvous
            .ready_end
            .wait_line(Some(timeout), &mut || false)?;
        if ready == Wait::Message("ready".into()) {
            if let Some(editor) = bridge_editor {
                if ask_again(editor, &cli.nvim_args) {
                    return Ok(0);
                }
            }
        }
        // The pane edits the file itself and we wait for it.
        rendezvous.mark_direct();
    }

    let pid_file = rendezvous.pid_file();
    match rendezvous
        .done_end
        .wait_line(None, &mut || pane_gone(&pid_file, since))?
    {
        Wait::Message(status) => Ok(status.parse().unwrap_or(1)),
        _ => Ok(1),
    }
}

/// With a bridge: start the pane on a copy of the prompt and return at once, so the agent draws
/// again within milliseconds instead of waiting for the pane's KoalaVim to start and join the
/// bridge. The pane asks the bridge for the edit itself (`KOALA_EDIT_PROMPT_ASK`) and hands the
/// text back on close through `agent.fill`; the agent's own file is left as it was. The copy is
/// needed because the agent may remove its file once `$EDITOR` returns.
fn open_and_return(
    cli: &Cli,
    file: &OsString,
    info: Option<&BridgeInfo>,
    host: Host,
    editor: &str,
    agent: String,
) -> Result<i32, String> {
    let copy = std::env::temp_dir().join(format!(
        "kv-edit-prompt-{}-{}.md",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0)
    ));
    fs::copy(file, &copy).map_err(|e| format!("cannot copy the prompt to {}: {e}", copy.display()))?;
    let mut env = passthrough_env();
    env.push((ENV_AGENT.into(), agent));
    env.push((ENV_ASK.into(), editor.to_string()));
    let mut argv = self_args(cli, "--pane")?;
    argv.push(copy.to_string_lossy().into_owned());
    split(&SplitRequest {
        host,
        pane: info.map(|i| i.editor_pane).unwrap_or_default(),
        argv,
        env,
        folder: std::env::current_dir()
            .ok()
            .map(|d| d.to_string_lossy().into_owned()),
    })?;
    Ok(0)
}

/// Ask the bridge again: the pane has joined it, so `opened` ends the call. The fallback editor
/// is `false` so a refusal cannot start another pane.
fn ask_again(editor: &str, args: &[OsString]) -> bool {
    editor_command(editor, args)
        .env("AGENTS_BRIDGE_FALLBACK_EDITOR", "false")
        .stdin(Stdio::null())
        .status()
        .map(|s| s.success())
        .unwrap_or(false)
}

/// The light KoalaVim.
fn run_pane(cli: &Cli) -> Result<i32, String> {
    let file = prompt_file(cli)?;
    let done = var(ENV_DONE).map(PathBuf::from);
    if let Some(done) = &done {
        let _ = fs::write(pid_file_of(done), std::process::id().to_string());
    }
    let code = launcher::launch_edit_prompt(cli, &file);
    let status = code.as_ref().copied().unwrap_or(1);
    if let Some(done) = &done {
        signal(done, &status.to_string());
    }
    code
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn editor_pane_defaults_without_the_section() {
        let info = parse_bridge_info(r#"{"port":1,"editor":"/x/agents-bridge editor"}"#).unwrap();
        assert_eq!(info.editor_pane, EditorPane::default());
        assert_eq!(info.editor_pane.direction, Direction::Right);
        assert_eq!(info.editor_pane.size, 0.5);
    }

    #[test]
    fn editor_pane_is_read_from_bridge_json() {
        let info =
            parse_bridge_info(r#"{"editor":"e","editor_pane":{"direction":"down","size":0.35}}"#)
                .unwrap();
        assert_eq!(
            info.editor_pane,
            EditorPane {
                direction: Direction::Down,
                size: 0.35
            }
        );
    }

    #[test]
    fn editor_pane_keeps_a_default_for_each_invalid_field() {
        for (raw, want) in [
            (
                r#"{"editor_pane":{"direction":"left","size":0.3}}"#,
                (Direction::Right, 0.3),
            ),
            (
                r#"{"editor_pane":{"direction":"down","size":1.5}}"#,
                (Direction::Down, 0.5),
            ),
            (r#"{"editor_pane":{"size":0}}"#, (Direction::Right, 0.5)),
            (r#"{"editor_pane":{"size":"big"}}"#, (Direction::Right, 0.5)),
            (r#"{"editor_pane":3}"#, (Direction::Right, 0.5)),
        ] {
            let pane = parse_bridge_info(raw).unwrap().editor_pane;
            assert_eq!((pane.direction, pane.size), want, "{raw}");
        }
    }

    #[test]
    fn bridge_info_needs_a_json_object() {
        assert!(parse_bridge_info("not json").is_none());
        assert!(parse_bridge_info("[]").is_none());
    }

    #[test]
    fn no_bridge_json_is_no_bridge() {
        let dir = tempfile::TempDir::new().unwrap();
        assert!(read_bridge_info(dir.path()).is_none());
        fs::write(
            dir.path().join("bridge.json"),
            r#"{"editor_pane":{"size":0.2}}"#,
        )
        .unwrap();
        let info = read_bridge_info(dir.path()).unwrap();
        assert_eq!(info.editor, None);
        assert_eq!(info.editor_pane.size, 0.2);
        assert!(usable_bridge_editor(&info).is_none());
    }

    #[test]
    fn command_program_handles_quoted_paths() {
        assert_eq!(
            command_program("/a/agents-bridge editor"),
            "/a/agents-bridge"
        );
        assert_eq!(
            command_program("\"/a b/agents-bridge\" editor"),
            "/a b/agents-bridge"
        );
    }

    #[test]
    fn sh_quote_quotes_what_the_shell_would_split() {
        assert_eq!(sh_quote("/tmp/a-b.md"), "/tmp/a-b.md");
        assert_eq!(sh_quote("/tmp/a b"), "'/tmp/a b'");
        assert_eq!(sh_quote("it's"), "'it'\\''s'");
        assert_eq!(sh_quote(""), "''");
    }

    fn request(host: Host, pane: EditorPane) -> SplitRequest {
        SplitRequest {
            host,
            pane,
            argv: vec![
                "kv".into(),
                "--edit-prompt".into(),
                "--pane".into(),
                "f.md".into(),
            ],
            env: vec![("K".into(), "V".into())],
            folder: Some("/work".into()),
        }
    }

    #[test]
    fn herdr_app_split_takes_the_new_panes_share_as_size() {
        let req = request(
            Host::HerdrApp {
                terminal: "t1".into(),
            },
            EditorPane {
                direction: Direction::Down,
                size: 0.35,
            },
        );
        let json = herdr_app_split_json(&req, "p1");
        assert_eq!(json["pane"], "p1");
        assert_eq!(json["direction"], "down");
        assert_eq!(json["size"], 0.35);
        assert_eq!(json["focus"], true);
        assert_eq!(json["env"]["K"], "V");
        assert_eq!(json["folder"], "/work");
        assert_eq!(json["argv"][1], "--edit-prompt");
    }

    #[test]
    fn herdr_ratio_is_the_split_panes_share() {
        // herdr's `--ratio` is the first child's share: the pane being split keeps it
        assert!((herdr_ratio(0.35) - 0.65).abs() < 1e-9);
        assert!((herdr_ratio(0.5) - 0.5).abs() < 1e-9);
    }

    #[test]
    fn herdr_new_pane_is_found_in_the_reply() {
        assert_eq!(
            herdr_new_pane(
                r#"{"id":"cli","result":{"type":"pane_info","pane":{"pane_id":"w1-3"}}}"#
            ),
            Some("w1-3".into())
        );
        assert_eq!(herdr_new_pane("nope"), None);
    }

    #[test]
    fn pane_of_terminal_reads_herdr_app_ls() {
        let ls = r#"{"spaces":[{"tabs":[{"id":"x","terminals":[
            {"terminal":"t1","pane":"p1"},{"terminal":"t2","pane":"p2"}]}]}]}"#;
        assert_eq!(pane_of_terminal(ls, "t2"), Some("p2".into()));
        assert_eq!(pane_of_terminal(ls, "t9"), None);
    }

    #[test]
    fn wait_line_reads_a_line_and_times_out() {
        let dir = tempfile::TempDir::new().unwrap();
        let path = dir.path().join("f");
        run_capture(Command::new("mkfifo").arg(&path), "mkfifo").unwrap();
        let mut fifo = Fifo::open(&path).unwrap();
        assert_eq!(
            fifo.wait_line(Some(Duration::from_millis(80)), &mut || false)
                .unwrap(),
            Wait::Timeout
        );
        // a line written before anyone waits is kept
        signal(&path, "early");
        assert_eq!(
            fifo.wait_line(Some(Duration::from_secs(5)), &mut || false)
                .unwrap(),
            Wait::Message("early".into())
        );
        let p = path.clone();
        let writer = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(100));
            signal(&p, "ready");
        });
        assert_eq!(
            fifo.wait_line(Some(Duration::from_secs(5)), &mut || false)
                .unwrap(),
            Wait::Message("ready".into())
        );
        writer.join().unwrap();
        assert_eq!(fifo.wait_line(None, &mut || true).unwrap(), Wait::Dead);
    }
}
