//! Machine-readable state of an env's KoalaVim checkout, for package managers
//! (`kv check`, `kv version`, `kv latest`).

use crate::paths::{env_bin_dir, env_kvim_dir};
use std::path::Path;
use std::process::Command;

/// Upstream KoalaVim, used by `kv latest` before the env has a checkout.
const KOALAVIM_URL: &str = "https://github.com/KoalaVim/KoalaVim";

/// Length of the commit ids `kv version` and `kv latest` print.
const SHA_LEN: usize = 12;

/// Exit 0 when the env is installed: `kv install` put nvim in the env and
/// lazy.nvim cloned KoalaVim into it.
pub fn cmd_check(env_name: &str) -> Result<(), String> {
    let bin_dir = env_bin_dir(env_name);
    if !bin_dir.join("nvim").exists() && !bin_dir.join("nvim.exe").exists() {
        return Err(format!("env '{}' has no nvim (run `kv install`)", env_name));
    }
    let kvim_dir = env_kvim_dir(env_name);
    if !kvim_dir.join(".git").exists() {
        return Err(format!(
            "env '{}' has no KoalaVim checkout at {} (run `kv update`)",
            env_name,
            kvim_dir.display()
        ));
    }
    Ok(())
}

/// Print the commit KoalaVim is checked out at in the env.
pub fn cmd_version(env_name: &str) -> Result<(), String> {
    let kvim_dir = env_kvim_dir(env_name);
    if !kvim_dir.join(".git").exists() {
        return Err(format!("KoalaVim not found at: {}", kvim_dir.display()));
    }
    let out = git_output(&kvim_dir, &["rev-parse", "HEAD"])?;
    println!("{}", short_sha(&out)?);
    Ok(())
}

/// Print the commit `kv update` with the same `--target`/`--remote` would move to.
pub fn cmd_latest(env_name: &str, target: &str, remote: &str) -> Result<(), String> {
    let kvim_dir = env_kvim_dir(env_name);
    if is_commit_hash(target) {
        // Expand an abbreviated id so it compares equal to `kv version`.
        let full = if kvim_dir.join(".git").exists() {
            let spec = format!("{}^{{commit}}", target);
            git_output(&kvim_dir, &["rev-parse", "--verify", "--quiet", &spec])
                .unwrap_or_else(|_| target.to_string())
        } else {
            target.to_string()
        };
        println!("{}", short_sha(&full)?);
        return Ok(());
    }

    let refname = format!("refs/heads/{}", target);
    let out = if kvim_dir.join(".git").exists() {
        git_output(&kvim_dir, &["ls-remote", remote, &refname])?
    } else {
        git_output(Path::new("."), &["ls-remote", KOALAVIM_URL, &refname])?
    };
    let sha = parse_ls_remote(&out, &refname)
        .ok_or_else(|| format!("branch '{}' not found on the remote", target))?;
    println!("{}", short_sha(sha)?);
    Ok(())
}

pub fn is_commit_hash(target: &str) -> bool {
    target.len() >= 4 && target.len() <= 40 && target.chars().all(|c| c.is_ascii_hexdigit())
}

fn short_sha(sha: &str) -> Result<&str, String> {
    let sha = sha.trim();
    if !is_commit_hash(sha) {
        return Err(format!("not a commit id: '{}'", sha));
    }
    Ok(&sha[..sha.len().min(SHA_LEN)])
}

/// The sha of exactly `refname` in `git ls-remote` output.
fn parse_ls_remote<'a>(output: &'a str, refname: &str) -> Option<&'a str> {
    output.lines().find_map(|line| {
        let (sha, name) = line.split_once('\t')?;
        (name.trim() == refname).then_some(sha.trim())
    })
}

fn git_output(dir: &Path, args: &[&str]) -> Result<String, String> {
    let output = Command::new("git")
        .args(args)
        .current_dir(dir)
        .output()
        .map_err(|e| format!("Failed to run git {}: {}", args[0], e))?;
    if !output.status.success() {
        return Err(format!(
            "git {} failed: {}",
            args.join(" "),
            String::from_utf8_lossy(&output.stderr).trim()
        ));
    }
    Ok(String::from_utf8_lossy(&output.stdout).into_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    const SHA: &str = "012e3c5a1b2c3d4e5f60718293a4b5c6d7e8f901";

    #[test]
    fn test_short_sha() {
        assert_eq!(short_sha(SHA).unwrap(), "012e3c5a1b2c");
        assert_eq!(short_sha(&format!("{}\n", SHA)).unwrap(), "012e3c5a1b2c");
        assert_eq!(short_sha("abcd").unwrap(), "abcd");
        assert!(short_sha("").is_err());
        assert!(short_sha("not-a-sha").is_err());
    }

    #[test]
    fn test_parse_ls_remote_exact_ref() {
        let out = format!(
            "{}\trefs/heads/master-old\n{}\trefs/heads/master\n",
            "f".repeat(40),
            SHA
        );
        assert_eq!(parse_ls_remote(&out, "refs/heads/master"), Some(SHA));
    }

    #[test]
    fn test_parse_ls_remote_missing() {
        assert_eq!(parse_ls_remote("", "refs/heads/master"), None);
    }
}
