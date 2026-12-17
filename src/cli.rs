use clap::{Parser, Subcommand};
use clap_complete::Shell;
use std::env;
use std::ffi::OsString;
use std::path::PathBuf;

fn default_debug_dir() -> PathBuf {
    env::temp_dir().join("kvim")
}

fn default_kvim_conf() -> PathBuf {
    let home = env::var("HOME")
        .or_else(|_| env::var("USERPROFILE"))
        .unwrap_or_else(|_| String::from("/tmp"));
    PathBuf::from(home).join(".kvim.conf")
}

#[derive(Debug, Parser)]
#[command(
    name = "kv",
    version,
    about = "CLI tool to launch and manage KoalaVim",
    trailing_var_arg = true
)]
pub struct Cli {
    /// Verbose
    #[arg(short, long)]
    pub verbose: bool,

    /// Start KoalaVim in git mode
    #[arg(short, long)]
    pub git: bool,

    /// Start KoalaVim in git tree mode
    #[arg(short, long)]
    pub tree: bool,

    /// Start KoalaVim in git diff mode
    #[arg(long)]
    pub git_diff: bool,

    /// Start KoalaVim in ai mode
    #[arg(long)]
    pub ai: bool,

    /// First message for the AI agent (with --ai). A bare `--prompt` (no
    /// value) means no message, so launchers can append one or not.
    #[arg(
        long,
        value_name = "MSG",
        requires = "ai",
        num_args = 0..=1,
        default_missing_value = "",
        allow_hyphen_values = true
    )]
    pub prompt: Option<OsString>,

    /// Edit an agent's prompt file (set as its $EDITOR): hands the call to
    /// agents-bridge, else opens a light KoalaVim in a pane beside the agent.
    /// Takes the prompt file as its argument.
    #[arg(long, conflicts_with_all = ["git", "tree", "git_diff", "ai"])]
    pub edit_prompt: bool,

    /// (internal) --edit-prompt as agents-bridge's fallback editor
    #[arg(long, hide = true, requires = "edit_prompt", conflicts_with = "pane")]
    pub fallback: bool,

    /// (internal) --edit-prompt: the light KoalaVim itself
    #[arg(long, hide = true, requires = "edit_prompt")]
    pub pane: bool,

    /// Start KoalaVim in debug mode, output goes to --debug_dir/<time_stamp>
    #[arg(short, long)]
    pub debug: bool,

    /// Disable noice. disables notifications, helpful for debugging messages
    #[arg(short, long)]
    pub no_noice: bool,

    /// Change output log for debug
    #[arg(long, default_value_os_t = default_debug_dir())]
    pub debug_dir: PathBuf,

    /// Override debug file name (default is timestamp)
    #[arg(long)]
    pub debug_file: Option<String>,

    /// Launch with given kvim.conf
    #[arg(short, long, default_value_os_t = default_kvim_conf())]
    pub cfg: PathBuf,

    /// Launch with given lua cfg
    #[arg(short, long)]
    pub lua_cfg: Option<PathBuf>,

    /// Virtual koala env to operate on (default: main)
    #[arg(long)]
    pub env: Option<String>,

    /// Arguments to pass to nvim binary.
    /// On mode (git/tree) arguments passed to KoalaVim.
    #[arg(allow_hyphen_values = true)]
    pub nvim_args: Vec<OsString>,

    /// Override nvim's binary path
    #[arg(long)]
    pub nvim_bin_path: Option<PathBuf>,

    #[command(subcommand)]
    pub command: Option<Commands>,
}

#[derive(Debug, Subcommand)]
pub enum Commands {
    /// Manage virtual koala envs
    Env {
        #[command(subcommand)]
        action: EnvAction,
    },
    /// Initialize a koala env interactively
    Init {
        /// Name of the env to initialize (default: main)
        #[arg(long)]
        env: Option<String>,
    },
    /// Generate shell completions
    Completions {
        /// Shell to generate completions for
        shell: Shell,
    },
    /// Manage the lazy.nvim plugin lockfile
    Lockfile {
        #[command(subcommand)]
        action: LockfileAction,
    },
    /// Update KoalaVim to a target version
    Update {
        /// Target commit or branch (default: master)
        #[arg(long, default_value = "master")]
        target: String,
        /// Git remote name
        #[arg(long, default_value = "origin")]
        remote: String,
        /// Force update even if KoalaVim dir is dirty or on another branch
        #[arg(short, long)]
        force: bool,
        /// Skip running lazy restore after update
        #[arg(long)]
        no_restore: bool,
    },
    /// Install KoalaVim dependencies into the current env
    Install {
        /// Show what would be done without making changes
        #[arg(long)]
        dry_run: bool,
        /// Force reinstall even if versions match
        #[arg(long)]
        force_reinstall: bool,
    },
    /// Check health of KoalaVim dependencies
    Health,
    /// Exit 0 when the env is installed (nvim from `kv install` and a KoalaVim checkout)
    Check,
    /// Print the commit KoalaVim is checked out at in the env
    Version,
    /// Print the commit `kv update` would move KoalaVim to
    Latest {
        /// Target commit or branch (default: master)
        #[arg(long, default_value = "master")]
        target: String,
        /// Git remote name
        #[arg(long, default_value = "origin")]
        remote: String,
    },
}

#[derive(Debug, Subcommand)]
pub enum EnvAction {
    /// Create a new virtual koala env
    Create {
        /// Name of the env
        name: String,
        /// Copy config from an existing env, path, or git URL
        #[arg(long)]
        from: Option<String>,
        /// Clone a specific branch/tag (only with git URL source)
        #[arg(long)]
        branch: Option<String>,
    },
    /// List virtual koala envs
    List,
    /// Fork an existing env (copies config, data, state, and cache)
    Fork {
        /// Name of the existing env to fork from
        source: String,
        /// Name for the new env
        name: String,
    },
    /// Delete a virtual koala env
    Delete {
        /// Name of the env to delete
        name: String,
        /// Skip confirmation prompt
        #[arg(short, long)]
        force: bool,
    },
    /// Rename a virtual koala env
    Rename {
        /// Current env name
        current: String,
        /// New env name
        new_name: String,
    },
    /// Print the KoalaVim directory path for an env
    Path {
        /// Name of the env
        name: String,
    },
    /// Edit the env's .kvim.conf
    Config {
        /// Name of the env (default: resolved like a launch)
        name: Option<String>,
        /// Only print the env conf path
        #[arg(long)]
        path: bool,
    },
}

#[derive(Debug, Subcommand)]
pub enum LockfileAction {
    /// Show differences between user and KoalaVim lockfiles
    Diff,
    /// Overwrite user lockfile with KoalaVim's and run lazy restore
    Overwrite {
        /// Skip confirmation prompt
        #[arg(short, long)]
        yes: bool,
    },
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_cli_default_parse() {
        let cli = Cli::try_parse_from(["kv"]).unwrap();
        assert!(!cli.verbose);
        assert!(!cli.git);
        assert!(cli.env.is_none());
        assert!(cli.command.is_none());
    }

    #[test]
    fn test_cli_ai_prompt_takes_one_whole_value() {
        let cli = Cli::try_parse_from(["kv", "--ai", "--prompt", "-- fix it --now", "--", "codex"])
            .unwrap();
        assert!(cli.ai);
        assert_eq!(cli.prompt, Some(OsString::from("-- fix it --now")));
        assert_eq!(cli.nvim_args, vec![OsString::from("codex")]);
    }

    #[test]
    fn test_cli_ai_bare_prompt_is_empty() {
        let cli = Cli::try_parse_from(["kv", "--ai", "--prompt"]).unwrap();
        assert_eq!(cli.prompt, Some(OsString::new()));
        assert!(cli.nvim_args.is_empty());
    }

    #[test]
    fn test_cli_prompt_requires_ai() {
        assert!(Cli::try_parse_from(["kv", "--prompt", "hi"]).is_err());
    }

    #[test]
    fn test_cli_edit_prompt_takes_the_file() {
        let cli = Cli::try_parse_from(["kv", "--edit-prompt", "/tmp/p.md"]).unwrap();
        assert!(cli.edit_prompt && !cli.fallback && !cli.pane);
        assert_eq!(cli.nvim_args, vec![OsString::from("/tmp/p.md")]);
    }

    #[test]
    fn test_cli_edit_prompt_stages_and_line_argument() {
        let cli =
            Cli::try_parse_from(["kv", "--edit-prompt", "--fallback", "/tmp/p.md", "+3"]).unwrap();
        assert!(cli.fallback && !cli.pane);
        assert_eq!(
            cli.nvim_args,
            vec![OsString::from("/tmp/p.md"), OsString::from("+3")]
        );
        let cli = Cli::try_parse_from(["kv", "--edit-prompt", "--pane", "/tmp/p.md"]).unwrap();
        assert!(cli.pane && !cli.fallback);
    }

    #[test]
    fn test_cli_edit_prompt_stages_are_exclusive_and_need_edit_prompt() {
        assert!(Cli::try_parse_from(["kv", "--edit-prompt", "--fallback", "--pane", "f"]).is_err());
        assert!(Cli::try_parse_from(["kv", "--fallback", "f"]).is_err());
        assert!(Cli::try_parse_from(["kv", "--pane", "f"]).is_err());
    }

    #[test]
    fn test_cli_edit_prompt_excludes_the_other_modes() {
        for mode in ["--git", "--tree", "--git-diff", "--ai"] {
            assert!(
                Cli::try_parse_from(["kv", "--edit-prompt", mode, "f"]).is_err(),
                "{mode}"
            );
        }
    }

    #[test]
    fn test_cli_env_flag() {
        let cli = Cli::try_parse_from(["kv", "--env", "myenv"]).unwrap();
        assert_eq!(cli.env.as_deref(), Some("myenv"));
    }

    #[test]
    fn test_cli_verbose_and_git() {
        let cli = Cli::try_parse_from(["kv", "-v", "-g"]).unwrap();
        assert!(cli.verbose);
        assert!(cli.git);
    }

    #[test]
    fn test_cli_env_create_subcommand() {
        let cli = Cli::try_parse_from(["kv", "env", "create", "test-env"]).unwrap();
        match cli.command {
            Some(Commands::Env {
                action:
                    EnvAction::Create {
                        ref name,
                        ref from,
                        ref branch,
                    },
            }) => {
                assert_eq!(name, "test-env");
                assert!(from.is_none());
                assert!(branch.is_none());
            }
            _ => panic!("Expected Env Create subcommand"),
        }
    }

    #[test]
    fn test_cli_env_create_with_from() {
        let cli =
            Cli::try_parse_from(["kv", "env", "create", "new-env", "--from", "old-env"]).unwrap();
        match cli.command {
            Some(Commands::Env {
                action:
                    EnvAction::Create {
                        ref name,
                        ref from,
                        ref branch,
                    },
            }) => {
                assert_eq!(name, "new-env");
                assert_eq!(from.as_deref(), Some("old-env"));
                assert!(branch.is_none());
            }
            _ => panic!("Expected Env Create subcommand"),
        }
    }

    #[test]
    fn test_cli_env_list_subcommand() {
        let cli = Cli::try_parse_from(["kv", "env", "list"]).unwrap();
        assert!(matches!(
            cli.command,
            Some(Commands::Env {
                action: EnvAction::List
            })
        ));
    }

    #[test]
    fn test_cli_env_delete_subcommand() {
        let cli = Cli::try_parse_from(["kv", "env", "delete", "old-env"]).unwrap();
        match cli.command {
            Some(Commands::Env {
                action: EnvAction::Delete { ref name, force },
            }) => {
                assert_eq!(name, "old-env");
                assert!(!force);
            }
            _ => panic!("Expected Env Delete subcommand"),
        }
    }

    #[test]
    fn test_cli_env_delete_force() {
        let cli = Cli::try_parse_from(["kv", "env", "delete", "old-env", "-f"]).unwrap();
        match cli.command {
            Some(Commands::Env {
                action: EnvAction::Delete { ref name, force },
            }) => {
                assert_eq!(name, "old-env");
                assert!(force);
            }
            _ => panic!("Expected Env Delete subcommand"),
        }
    }

    #[test]
    fn test_cli_env_rename_subcommand() {
        let cli = Cli::try_parse_from(["kv", "env", "rename", "old", "new"]).unwrap();
        match cli.command {
            Some(Commands::Env {
                action:
                    EnvAction::Rename {
                        ref current,
                        ref new_name,
                    },
            }) => {
                assert_eq!(current, "old");
                assert_eq!(new_name, "new");
            }
            _ => panic!("Expected Env Rename subcommand"),
        }
    }

    #[test]
    fn test_cli_completions_subcommand() {
        let cli = Cli::try_parse_from(["kv", "completions", "zsh"]).unwrap();
        assert!(matches!(cli.command, Some(Commands::Completions { .. })));
    }

    #[test]
    fn test_cli_nvim_args_passthrough() {
        let cli = Cli::try_parse_from(["kv", "--", "file.txt", "+42"]).unwrap();
        assert_eq!(cli.nvim_args.len(), 2);
        assert_eq!(cli.nvim_args[0], "file.txt");
        assert_eq!(cli.nvim_args[1], "+42");
    }

    #[test]
    fn test_cli_nvim_args_direct() {
        let cli = Cli::try_parse_from(["kv", "file.txt"]).unwrap();
        assert_eq!(cli.nvim_args.len(), 1);
        assert_eq!(cli.nvim_args[0], "file.txt");
    }

    #[test]
    fn test_cli_nvim_args_direct_multiple() {
        let cli = Cli::try_parse_from(["kv", "file1.txt", "file2.txt"]).unwrap();
        assert_eq!(cli.nvim_args.len(), 2);
        assert_eq!(cli.nvim_args[0], "file1.txt");
        assert_eq!(cli.nvim_args[1], "file2.txt");
    }

    #[test]
    fn test_cli_nvim_args_with_kv_flags() {
        let cli = Cli::try_parse_from(["kv", "-v", "file.txt"]).unwrap();
        assert!(cli.verbose);
        assert_eq!(cli.nvim_args.len(), 1);
        assert_eq!(cli.nvim_args[0], "file.txt");
    }

    #[test]
    fn test_cli_nvim_args_with_flags() {
        let cli = Cli::try_parse_from(["kv", "-v", "--", "-u", "NONE"]).unwrap();
        assert!(cli.verbose);
        assert_eq!(cli.nvim_args.len(), 2);
    }

    #[test]
    fn test_cli_env_create_with_branch() {
        let cli = Cli::try_parse_from([
            "kv",
            "env",
            "create",
            "lazyvim",
            "--from",
            "https://github.com/LazyVim/starter",
            "--branch",
            "stable",
        ])
        .unwrap();
        match cli.command {
            Some(Commands::Env {
                action:
                    EnvAction::Create {
                        ref name,
                        ref from,
                        ref branch,
                    },
            }) => {
                assert_eq!(name, "lazyvim");
                assert_eq!(from.as_deref(), Some("https://github.com/LazyVim/starter"));
                assert_eq!(branch.as_deref(), Some("stable"));
            }
            _ => panic!("Expected Env Create subcommand"),
        }
    }

    #[test]
    fn test_cli_init_subcommand() {
        let cli = Cli::try_parse_from(["kv", "init"]).unwrap();
        assert!(matches!(cli.command, Some(Commands::Init { env: None })));
    }

    #[test]
    fn test_cli_init_with_env() {
        let cli = Cli::try_parse_from(["kv", "init", "--env", "myenv"]).unwrap();
        match cli.command {
            Some(Commands::Init { ref env }) => {
                assert_eq!(env.as_deref(), Some("myenv"));
            }
            _ => panic!("Expected Init subcommand"),
        }
    }

    #[test]
    fn test_cli_env_fork_subcommand() {
        let cli = Cli::try_parse_from(["kv", "env", "fork", "source-env", "new-env"]).unwrap();
        match cli.command {
            Some(Commands::Env {
                action:
                    EnvAction::Fork {
                        ref source,
                        ref name,
                    },
            }) => {
                assert_eq!(source, "source-env");
                assert_eq!(name, "new-env");
            }
            _ => panic!("Expected Env Fork subcommand"),
        }
    }

    #[test]
    fn test_cli_lockfile_diff() {
        let cli = Cli::try_parse_from(["kv", "lockfile", "diff"]).unwrap();
        assert!(matches!(
            cli.command,
            Some(Commands::Lockfile {
                action: LockfileAction::Diff
            })
        ));
    }

    #[test]
    fn test_cli_lockfile_overwrite() {
        let cli = Cli::try_parse_from(["kv", "lockfile", "overwrite", "--yes"]).unwrap();
        match cli.command {
            Some(Commands::Lockfile {
                action: LockfileAction::Overwrite { yes },
            }) => {
                assert!(yes);
            }
            _ => panic!("Expected Lockfile Overwrite subcommand"),
        }
    }

    #[test]
    fn test_cli_update_defaults() {
        let cli = Cli::try_parse_from(["kv", "update"]).unwrap();
        match cli.command {
            Some(Commands::Update {
                ref target,
                ref remote,
                force,
                no_restore,
            }) => {
                assert_eq!(target, "master");
                assert_eq!(remote, "origin");
                assert!(!force);
                assert!(!no_restore);
            }
            _ => panic!("Expected Update subcommand"),
        }
    }

    #[test]
    fn test_cli_update_with_options() {
        let cli = Cli::try_parse_from([
            "kv",
            "update",
            "--target",
            "v2.0",
            "--remote",
            "upstream",
            "--force",
            "--no-restore",
        ])
        .unwrap();
        match cli.command {
            Some(Commands::Update {
                ref target,
                ref remote,
                force,
                no_restore,
            }) => {
                assert_eq!(target, "v2.0");
                assert_eq!(remote, "upstream");
                assert!(force);
                assert!(no_restore);
            }
            _ => panic!("Expected Update subcommand"),
        }
    }

    #[test]
    fn test_cli_install() {
        let cli = Cli::try_parse_from(["kv", "install"]).unwrap();
        match cli.command {
            Some(Commands::Install {
                dry_run,
                force_reinstall,
            }) => {
                assert!(!dry_run);
                assert!(!force_reinstall);
            }
            _ => panic!("Expected Install subcommand"),
        }
    }

    #[test]
    fn test_cli_install_dry_run() {
        let cli = Cli::try_parse_from(["kv", "install", "--dry-run"]).unwrap();
        match cli.command {
            Some(Commands::Install {
                dry_run,
                force_reinstall,
            }) => {
                assert!(dry_run);
                assert!(!force_reinstall);
            }
            _ => panic!("Expected Install subcommand"),
        }
    }

    #[test]
    fn test_cli_install_force_reinstall() {
        let cli = Cli::try_parse_from(["kv", "install", "--force-reinstall"]).unwrap();
        match cli.command {
            Some(Commands::Install {
                dry_run,
                force_reinstall,
            }) => {
                assert!(!dry_run);
                assert!(force_reinstall);
            }
            _ => panic!("Expected Install subcommand"),
        }
    }

    #[test]
    fn test_cli_check_version() {
        let cli = Cli::try_parse_from(["kv", "check"]).unwrap();
        assert!(matches!(cli.command, Some(Commands::Check)));
        let cli = Cli::try_parse_from(["kv", "--env", "e", "version"]).unwrap();
        assert!(matches!(cli.command, Some(Commands::Version)));
        assert_eq!(cli.env.as_deref(), Some("e"));
    }

    #[test]
    fn test_cli_latest() {
        let cli = Cli::try_parse_from(["kv", "latest", "--target", "dev"]).unwrap();
        match cli.command {
            Some(Commands::Latest { target, remote }) => {
                assert_eq!(target, "dev");
                assert_eq!(remote, "origin");
            }
            _ => panic!("Expected Latest subcommand"),
        }
    }

    #[test]
    fn test_cli_health() {
        let cli = Cli::try_parse_from(["kv", "health"]).unwrap();
        assert!(matches!(cli.command, Some(Commands::Health)));
    }

    #[test]
    fn test_cli_env_flag_with_subcommand() {
        let cli = Cli::try_parse_from(["kv", "--env", "myenv", "health"]).unwrap();
        assert_eq!(cli.env.as_deref(), Some("myenv"));
        assert!(matches!(cli.command, Some(Commands::Health)));
    }

    #[test]
    fn test_cli_env_config_default() {
        let cli = Cli::try_parse_from(["kv", "env", "config"]).unwrap();
        match cli.command {
            Some(Commands::Env {
                action: EnvAction::Config { ref name, path },
            }) => {
                assert!(name.is_none());
                assert!(!path);
            }
            _ => panic!("Expected Env Config subcommand"),
        }
    }

    #[test]
    fn test_cli_env_config_with_name() {
        let cli = Cli::try_parse_from(["kv", "env", "config", "work"]).unwrap();
        match cli.command {
            Some(Commands::Env {
                action: EnvAction::Config { ref name, path },
            }) => {
                assert_eq!(name.as_deref(), Some("work"));
                assert!(!path);
            }
            _ => panic!("Expected Env Config subcommand"),
        }
    }

    #[test]
    fn test_cli_env_config_with_name_and_path() {
        let cli = Cli::try_parse_from(["kv", "env", "config", "work", "--path"]).unwrap();
        match cli.command {
            Some(Commands::Env {
                action: EnvAction::Config { ref name, path },
            }) => {
                assert_eq!(name.as_deref(), Some("work"));
                assert!(path);
            }
            _ => panic!("Expected Env Config subcommand"),
        }
    }
}
