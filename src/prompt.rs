//! The prompt: folder, git state, Python venv, command duration, and exit code.

use std::fmt::Write;
use std::path::Path;
use std::process::Stdio;
use std::time::Duration;

/// Commands quicker than this don't get a duration.
const SLOW_COMMAND: Duration = Duration::from_secs(2);
/// A huge repository must not make every prompt wait.
const GIT_TIMEOUT: Duration = Duration::from_millis(400);

const RESET: &str = "\x1b[0m";
const RED: &str = "\x1b[31m";
const GREEN: &str = "\x1b[32m";
const YELLOW: &str = "\x1b[33m";
const MAGENTA: &str = "\x1b[35m";
const CYAN: &str = "\x1b[1;36m";
const DIM: &str = "\x1b[2m";

pub struct State<'a> {
    pub cwd: &'a Path,
    pub home: Option<&'a Path>,
    pub git: Option<GitStatus>,
    pub venv: Option<&'a str>,
    pub status: u8,
    pub elapsed: Option<Duration>,
}

#[derive(Debug, Default, PartialEq, Eq)]
pub struct GitStatus {
    branch: String,
    changed: usize,
    ahead: usize,
    behind: usize,
}

pub fn render(state: &State<'_>) -> String {
    let mut out = format!("{CYAN}{}{RESET}", display_dir(state.cwd, state.home));
    if let Some(git) = &state.git {
        let _ = write!(out, " {MAGENTA}{}{RESET}", git.branch);
        for (symbol, count) in [("*", git.changed), ("↑", git.ahead), ("↓", git.behind)] {
            if count > 0 {
                let _ = write!(out, " {YELLOW}{symbol}{count}{RESET}");
            }
        }
    }
    if let Some(name) = state.venv.and_then(|v| Path::new(v).file_name()) {
        let _ = write!(out, " {GREEN}({}){RESET}", name.to_string_lossy());
    }
    if let Some(elapsed) = state.elapsed.filter(|e| *e >= SLOW_COMMAND) {
        let _ = write!(out, " {DIM}{}{RESET}", format_duration(elapsed));
    }
    if state.status == 0 {
        let _ = write!(out, "\n{GREEN}${RESET} ");
    } else {
        let _ = write!(out, "\n{RED}{} ${RESET} ", state.status);
    }
    out
}

pub fn display_dir(cwd: &Path, home: Option<&Path>) -> String {
    let shown = match home.and_then(|home| cwd.strip_prefix(home).ok()) {
        Some(rest) if rest.as_os_str().is_empty() => "~".to_string(),
        Some(rest) => format!("~/{}", rest.display()),
        None => cwd.display().to_string(),
    };
    shown.replace('\\', "/")
}

fn format_duration(elapsed: Duration) -> String {
    let secs = elapsed.as_secs();
    match secs {
        0..60 => format!("{:.1}s", elapsed.as_secs_f64()),
        60..3600 => format!("{}m{}s", secs / 60, secs % 60),
        _ => format!("{}h{}m", secs / 3600, secs % 3600 / 60),
    }
}

/// Returns `None` outside a repository, or if git is missing or too slow.
pub async fn git_status(cwd: &Path) -> Option<GitStatus> {
    if !cwd.ancestors().any(|dir| dir.join(".git").exists()) {
        return None;
    }
    let output = tokio::process::Command::new("git")
        // Don't take locks that could break a git command running elsewhere.
        .args([
            "--no-optional-locks",
            "status",
            "--porcelain=v2",
            "--branch",
        ])
        .current_dir(cwd)
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .kill_on_drop(true)
        .output();
    let output = tokio::time::timeout(GIT_TIMEOUT, output).await.ok()?.ok()?;
    output
        .status
        .success()
        .then(|| parse_git_status(&String::from_utf8_lossy(&output.stdout)))
}

fn parse_git_status(porcelain: &str) -> GitStatus {
    let mut status = GitStatus::default();
    let mut commit = "";
    for line in porcelain.lines() {
        if let Some(oid) = line.strip_prefix("# branch.oid ") {
            commit = oid;
        } else if let Some(head) = line.strip_prefix("# branch.head ") {
            status.branch = head.to_string();
        } else if let Some(counts) = line.strip_prefix("# branch.ab ") {
            let mut counts = counts
                .split(' ')
                .map(|n| n.trim_start_matches(['+', '-']).parse().unwrap_or(0));
            status.ahead = counts.next().unwrap_or(0);
            status.behind = counts.next().unwrap_or(0);
        } else if !line.starts_with('#') {
            status.changed += 1;
        }
    }
    if status.branch == "(detached)" {
        status.branch = commit.chars().take(7).collect();
    }
    status
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_branch_counts_and_changes() {
        let status = parse_git_status(
            "# branch.oid abcdef1234\n# branch.head main\n# branch.upstream origin/main\n\
             # branch.ab +2 -1\n1 .M N... 100644 100644 100644 a b src/main.rs\n? new.txt\n",
        );
        let expected = GitStatus {
            branch: "main".into(),
            changed: 2,
            ahead: 2,
            behind: 1,
        };
        assert_eq!(status, expected);
    }

    #[test]
    fn detached_head_shows_short_commit() {
        let status = parse_git_status("# branch.oid abcdef1234\n# branch.head (detached)\n");
        assert_eq!(status.branch, "abcdef1");
    }

    #[test]
    fn home_is_shortened_only_on_whole_components() {
        let home = Some(Path::new(r"C:\Users\Hp"));
        assert_eq!(display_dir(Path::new(r"C:\Users\Hp"), home), "~");
        assert_eq!(display_dir(Path::new(r"C:\Users\Hp\a\b"), home), "~/a/b");
        assert_eq!(
            display_dir(Path::new(r"C:\Users\Hpx"), home),
            "C:/Users/Hpx"
        );
    }

    #[test]
    fn failure_and_slow_commands_are_shown() {
        let out = render(&State {
            cwd: Path::new(r"D:\x"),
            home: None,
            git: None,
            venv: Some(r"D:\x\.venv"),
            status: 127,
            elapsed: Some(Duration::from_secs(75)),
        });
        assert!(out.contains("(.venv)") && out.contains("1m15s") && out.contains("127 $"));
    }
}
