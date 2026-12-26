//! Line input: brush's reedline editor with remy's prompt.

use std::time::Instant;

use brush_core::ShellExtensions;
use brush_interactive::{
    InputBackend, InteractivePrompt, ReadResult, ReedlineInputBackend, ShellError, ShellRef,
    UIOptions,
};

use crate::prompt;

pub struct RemyBackend {
    editor: ReedlineInputBackend,
    /// When the command now running was entered.
    command_started: Option<Instant>,
}

impl RemyBackend {
    pub fn new(
        options: &UIOptions,
        shell: &ShellRef<impl ShellExtensions>,
    ) -> Result<Self, ShellError> {
        Ok(Self {
            editor: ReedlineInputBackend::new(options, shell)?,
            command_started: None,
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
        let (cwd, status, venv) = {
            let shell = shell.lock().await;
            (
                shell.working_dir().to_path_buf(),
                shell.last_exit_status(),
                shell.env_str("VIRTUAL_ENV").map(|v| v.into_owned()),
            )
        };

        prompt.prompt = prompt::render(&prompt::State {
            git: prompt::git_status(&cwd).await,
            cwd: &cwd,
            home: std::env::home_dir().as_deref(),
            venv: venv.as_deref(),
            status,
            elapsed,
        });

        let result = self.editor.read_line(shell, prompt).await?;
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
