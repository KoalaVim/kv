# Launcher

The default behavior of `kv` (no subcommand) is to launch KoalaVim via neovim.

## Basic Usage

```bash
kv                        # launch KoalaVim in the default "main" env
kv file.txt               # open a file
kv file1.txt file2.txt    # open multiple files
kv -- -u NONE             # pass flags to nvim after --
```

## Modes

KoalaVim supports several launch modes. Only one mode can be active at a time.

```bash
kv -g                     # git mode
kv -t                     # git tree mode
kv --git-diff             # git diff mode
kv --ai                   # ai mode
```

In mode launches, positional arguments are passed to KoalaVim (via `KOALA_ARGS`) rather than directly to nvim:

```bash
kv -g -- file1 file2      # git mode with args passed to KoalaVim
```

In ai mode, `--prompt` gives the agent its first message (passed whole via `KOALA_AI_PROMPT`, appended as the agent's last argument, e.g. `claude "<msg>"`). A bare `--prompt` with no value means no message, so a launcher can always end with `--prompt` and append the message or not:

```bash
kv --ai --prompt "fix the login bug"            # default agent with a first message
kv --ai --prompt "fix the login bug" -- codex   # pick the agent
```

## Editing an agent's prompt

`kv --edit-prompt <file>` is meant as an agent's `$EDITOR` / `$VISUAL` (`EDITOR="kv --edit-prompt"`). It edits the prompt file in a light KoalaVim (`KOALA_MODE=edit-prompt`) beside the agent:

- With agents-bridge running (its `bridge.json` names an executable `editor`), `kv` hands the call to `agents-bridge editor <file>`, with `kv --edit-prompt --fallback` as the fallback editor. A KoalaVim already subscribed for the agent takes the prompt there.
- When no editor client takes it, or no bridge runs, and the agent is in a herdr or herdr-app pane (`HERDR_PANE_ID`, else `HC_TERMINAL_ID`), `kv` splits that pane and runs `kv --edit-prompt --pane <file>` in the new one. The layout is the bridge's `editor_pane` (`direction` `right` or `down`, `size` the new pane's share), default `right` / `0.5`. herdr-app gets `size` as is; herdr's `--ratio` is the share of the pane being split, so `1 - size`. Outside both hosts the light KoalaVim runs in place.
- With the bridge, `kv` splits the pane on a copy of the prompt and exits at once, so the agent draws again within milliseconds (as KoalaVim's editor proxy did before the bridge). The agent's own file is left as it was. The pane joins the bridge as an editor client for the agent (`KOALA_EDIT_PROMPT_AGENT`) and then runs the bridge's `editor` command itself (`KOALA_EDIT_PROMPT_ASK`) for the agent, so the bridge sends it the edit (the draft or the agent's text); closing it returns the text through `agent.fill`. If the bridge does not answer, the pane edits the copy as the prompt and still sends it on close.
- Without a bridge, `kv` waits for the pane (`KOALA_EDIT_PROMPT_DONE`) and exits with its status, so the agent reads the file.

`KOALA_EDITOR_NO_BRIDGE=1` skips the hand-off. `--fallback` and `--pane` are internal stages.

## Virtual Envs

Use `--env` to launch in a specific virtual koala env:

```bash
kv --env experiment       # launch using the "experiment" env
```

If no `--env` is specified, `kv` uses the `main` env. If `main` doesn't exist yet, `kv` prints setup instructions and exits.

Per-env binaries installed via `kv install` are automatically prepended to `PATH` when launching, so nvim and its subprocesses use the env's tools. The bundled Node is the exception: it is appended after your `PATH`, so a Node from your version manager wins and the bundled one is only a fallback.

## Debug

```bash
kv -d                     # debug mode, logs to /tmp/kvim/<timestamp>
kv -d --debug-file my-log # custom debug file name
kv -d --debug-dir /path   # custom debug directory
kv -n                     # disable noice (notifications)
```

## Other Options

```bash
kv -c /path/to/kvim.conf          # launch with custom kvim.conf
kv -l /path/to/config.lua         # launch with custom lua config
kv --nvim-bin-path /path/to/nvim  # override nvim binary
kv -v                             # verbose output (prints env vars, paths)
```

## Config Layers

KoalaVim merges `.kvim.conf` layers as defaults < user < env < repo. The env layer is `<env config dir>/.kvim.conf`, passed via `KOALA_ENV_KVIM_CONF` and edited with `kv env config [NAME] [--path]` (see [envs.md](envs.md)).

## Restart Loop

KoalaVim can request a restart by creating a `restart_kvim` file in the env's data directory. When `kv` detects this file after nvim exits, it removes the file and relaunches nvim with `KOALA_RESTART=1` set.

## Environment Variables Set by kv

| Variable | Description |
|---|---|
| `NVIM_APPNAME` | Set to `kvim-envs/<env>` for env isolation |
| `KOALA_KVIM_CONF` | Path to the user kvim.conf (`-c` affects only this layer) |
| `KOALA_ENV_KVIM_CONF` | Path to the env conf, `<env config dir>/.kvim.conf` (always set; the file may not exist) |
| `KOALA_DEBUG_OUT` | Debug output file (when `-d` is used) |
| `KOALA_NO_NOICE` | Set to `1` when `-n` is used |
| `KOALA_NO_SESSION` | Set to `1` in mode launches |
| `KOALA_MODE` | The active mode name (git, git_tree, git_diff, ai, edit-prompt) |
| `KOALA_ARGS` | Joined positional args (in mode launches) |
| `KOALA_EDIT_PROMPT_FILE` | The prompt file (`--edit-prompt`) |
| `KOALA_AI_PROMPT` | The agent's first message (`--prompt`, when not empty) |
| `KOALA_RESTART` | Set to `1` on restart iterations |
| `PATH` | Prepended with env's bin dir if it exists |
