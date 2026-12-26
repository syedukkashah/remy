//! remy: a bash shell for Windows.
//!
//! The bash language comes from the `brush` crates and the Unix commands (`grep`, `sed`, `awk`...)
//! are the GNU builds shipped with Git for Windows. This crate adds the prompt, directory jumping,
//! and fuzzy history search.

mod backend;
mod fetch;
mod history_search;
mod jump;
mod launcher;
mod prompt;
mod unix_tools;

use std::io::IsTerminal;
use std::path::PathBuf;
use std::process::ExitCode;
use std::sync::Arc;

use brush_builtins::{BuiltinSet, ShellBuilderExt};
use brush_core::builtins::Registration;
use brush_core::{ProfileLoadBehavior, RcLoadBehavior, Shell, SourceInfo};
use brush_interactive::{InteractiveOptions, InteractiveShell, UIOptions};

const DEFAULT_RC: &str = include_str!("default.remyrc");
const USAGE: &str = "usage: remy [-c COMMAND [NAME [ARG...]] | SCRIPT [ARG...]]";

type Error = Box<dyn std::error::Error>;

enum Mode {
    Interactive,
    Command(String),
    Script(PathBuf),
}

struct Invocation {
    mode: Mode,
    /// `$0`
    name: String,
    /// `$1`, `$2`, ...
    args: Vec<String>,
}

fn parse_args(args: impl Iterator<Item = String>) -> Result<Invocation, String> {
    let mut args = args.peekable();
    let default_name = || "remy".to_string();
    match args.next() {
        None => Ok(Invocation {
            mode: Mode::Interactive,
            name: default_name(),
            args: vec![],
        }),
        Some(flag) if flag == "-c" => {
            let command = args.next().ok_or("-c: option requires an argument")?;
            Ok(Invocation {
                mode: Mode::Command(command),
                name: args.next().unwrap_or_else(default_name),
                args: args.collect(),
            })
        }
        Some(flag) if flag.starts_with('-') => Err(format!("{flag}: unknown option")),
        Some(script) => Ok(Invocation {
            mode: Mode::Script(PathBuf::from(&script)),
            name: script,
            args: args.collect(),
        }),
    }
}

fn main() -> ExitCode {
    let invocation = match parse_args(std::env::args().skip(1)) {
        Ok(invocation) => invocation,
        Err(message) => {
            eprintln!("remy: {message}\n{USAGE}");
            return ExitCode::from(2);
        }
    };

    if !unix_tools::add_to_path() {
        eprintln!("remy: Git for Windows not found; grep, sed, ls and similar will be missing");
    }

    let runtime = match tokio::runtime::Runtime::new() {
        Ok(runtime) => runtime,
        Err(err) => {
            eprintln!("remy: {err}");
            return ExitCode::FAILURE;
        }
    };
    match runtime.block_on(run(invocation)) {
        Ok(status) => ExitCode::from(status),
        Err(err) => {
            eprintln!("remy: {err}");
            ExitCode::FAILURE
        }
    }
}

async fn run(invocation: Invocation) -> Result<u8, Error> {
    let interactive =
        matches!(invocation.mode, Mode::Interactive) && std::io::stdin().is_terminal();

    let mut shell = Shell::builder_with_extensions::<launcher::Extensions>()
        .interactive(interactive)
        .profile(ProfileLoadBehavior::Skip)
        .rc(RcLoadBehavior::Skip)
        .shell_name(invocation.name)
        .shell_args(invocation.args.clone())
        .default_builtins(BuiltinSet::BashMode)
        .builtin("fetch", Registration::of::<fetch::FetchCommand>())
        .builtin("z", Registration::of::<jump::JumpCommand>())
        .builtin(
            history_search::BUILTIN_NAME,
            Registration::of::<history_search::HistorySearchCommand>(),
        )
        .build()
        .await?;

    match invocation.mode {
        Mode::Command(command) => {
            let params = shell.default_exec_params();
            let result = shell
                .run_string(command, &SourceInfo::from("-c"), &params)
                .await?;
            Ok(result.exit_code.into())
        }
        Mode::Script(path) => {
            let result = shell.run_script(&path, invocation.args.into_iter()).await?;
            Ok(result.exit_code.into())
        }
        Mode::Interactive if !interactive => {
            let script = std::io::read_to_string(std::io::stdin())?;
            let params = shell.default_exec_params();
            let result = shell
                .run_string(script, &SourceInfo::from("stdin"), &params)
                .await?;
            Ok(result.exit_code.into())
        }
        Mode::Interactive => run_interactive(shell).await,
    }
}

async fn run_interactive(shell: Shell<launcher::Extensions>) -> Result<u8, Error> {
    let home = std::env::home_dir().unwrap_or_default();
    let shell = Arc::new(tokio::sync::Mutex::new(shell));

    let mut input = backend::RemyBackend::new(&UIOptions::builder().build(), &shell)?;
    {
        // Runs after the backend exists, because `bind` needs its key bindings.
        let mut shell = shell.lock().await;
        let params = shell.default_exec_params();
        let result = shell
            .run_string(DEFAULT_RC, &SourceInfo::from("default.remyrc"), &params)
            .await?;
        if !result.is_success() {
            eprintln!("remy: some built-in settings failed to load");
        }

        let user_rc = home.join(".remyrc");
        let rc = if user_rc.is_file() {
            RcLoadBehavior::LoadCustom(user_rc)
        } else {
            RcLoadBehavior::Skip
        };
        // Also loads the history file.
        shell.load_config(&ProfileLoadBehavior::Skip, &rc).await?;
    }

    InteractiveShell::new(&shell, &mut input, &InteractiveOptions::default())?
        .run_interactively()
        .await?;

    let status = shell.lock().await.last_exit_status();
    Ok(status)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(args: &[&str]) -> Result<Invocation, String> {
        parse_args(args.iter().map(ToString::to_string))
    }

    #[test]
    fn command_mode_takes_name_and_args() {
        let parsed = parse(&["-c", "echo $1", "me", "x", "-y"]).unwrap();
        assert!(matches!(parsed.mode, Mode::Command(c) if c == "echo $1"));
        assert_eq!(parsed.name, "me");
        assert_eq!(parsed.args, ["x", "-y"]);
    }

    #[test]
    fn script_mode_passes_flags_through() {
        let parsed = parse(&["build.sh", "-v"]).unwrap();
        assert!(matches!(parsed.mode, Mode::Script(_)));
        assert_eq!(parsed.args, ["-v"]);
    }

    #[test]
    fn rejects_bad_options() {
        assert!(parse(&["-c"]).is_err());
        assert!(parse(&["--nope"]).is_err());
    }
}
