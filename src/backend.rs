//! Line input: brush's reedline editor, with remy's prompt and directory tracking around it.

use std::io::{IsTerminal, Write};
use std::path::{Path, PathBuf};
use std::time::Instant;

use brush_core::ShellExtensions;
use brush_interactive::{
    InputBackend, InteractivePrompt, ReadResult, ReedlineInputBackend, ShellError, ShellRef,
    UIOptions,
};

use crate::{jump, prompt};

pub struct RemyBackend {
    editor: ReedlineInputBackend,
    /// When the command now running was entered.
    command_started: Option<Instant>,
    last_dir: Option<PathBuf>,
}

impl RemyBackend {
    pub fn new(
        options: &UIOptions,
        shell: &ShellRef<impl ShellExtensions>,
    ) -> Result<Self, ShellError> {
        Ok(Self {
            editor: ReedlineInputBackend::new(options, shell)?,
            command_started: None,
            last_dir: None,
        })
    }
}

impl InputBackend for RemyBackend {
    async fn read_line(
        &mut self,
        shell: &ShellRef<impl ShellExtensions>,
        mut prompt: InteractivePrompt,
    ) -> Result<ReadResult, ShellError> {
        let elapsed = self.command_started.take().map(|start| start.elapsed());
        let (cwd, status, venv, window_dir) = {
            let shell = shell.lock().await;
            (
                shell.working_dir().to_path_buf(),
                shell.last_exit_status(),
                shell.env_str("VIRTUAL_ENV").map(|v| v.into_owned()),
                shell.env_str("REMY_WINDOW_DIR").map(|v| v.into_owned()),
            )
        };
        let window_dir = window_dir.as_deref().map(Path::new);
        // Keys pressed from here on wait for the editor.
        report(window_dir, "idle", &cwd);

        if self.last_dir.as_ref() != Some(&cwd) {
            // The shell's starting directory is not a visit.
            if self.last_dir.is_some() {
                // Losing a visit only affects ranking, so it must not disturb the prompt.
                let _ = jump::record_visit(&cwd);
            }
            self.last_dir = Some(cwd.clone());
        }

        let home = std::env::home_dir();
        set_title(&prompt::display_dir(&cwd, home.as_deref()));
        prompt.prompt = prompt::render(&prompt::State {
            git: prompt::git_status(&cwd).await,
            cwd: &cwd,
            home: home.as_deref(),
            venv: venv.as_deref(),
            status,
            elapsed,
        });

        let result = self.editor.read_line(shell, prompt).await?;
        report(window_dir, "busy", &cwd);
        if matches!(result, ReadResult::Input(_)) {
            self.command_started = Some(Instant::now());
        }
        Ok(result)
    }

    fn get_read_buffer(&self) -> Option<(String, usize)> {
        self.editor.get_read_buffer()
    }

    fn set_read_buffer(&mut self, buffer: String, cursor: usize) {
        self.editor.set_read_buffer(buffer, cursor);
    }
}

/// Tells the remy window what this shell does, and where. `window/src/shell.rs` explains the file.
fn report(window_dir: Option<&Path>, state: &str, cwd: &Path) {
    if let Some(dir) = window_dir {
        // Without a report, only switching to PowerShell loses the folder.
        let _ = std::fs::write(dir.join("state"), format!("{state}\n{}", cwd.display()));
    }
}

/// Names the terminal's tab after the folder. Set at every prompt, since programs change it too.
fn set_title(title: &str) {
    let mut stdout = std::io::stdout();
    if stdout.is_terminal() {
        // Without a title, the shell still works.
        let _ = write!(stdout, "\x1b]0;{title}\x07").and_then(|()| stdout.flush());
    }
}
