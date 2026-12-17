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
| `KOALA_MODE` | The active mode name (git, git_tree, git_diff, ai) |
| `KOALA_ARGS` | Joined positional args (in mode launches) |
| `KOALA_AI_PROMPT` | The agent's first message (`--prompt`, when not empty) |
| `KOALA_RESTART` | Set to `1` on restart iterations |
| `PATH` | Prepended with env's bin dir if it exists |
