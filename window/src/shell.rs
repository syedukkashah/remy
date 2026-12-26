//! The two shells of a pane, and how one gets the current folder of the other.
//!
//! Each shell in the window gets a folder for messages, in `REMY_WINDOW_DIR`. The shell keeps the
//! file `state` there up to date: `idle` at its prompt or else `busy`, and its current folder on
//! the next line. To move a shell, the window writes a path to the file `go` and presses Alt+P.
//! remy's side of this is in `backend.rs` and `default.remyrc`, PowerShell's in `powershell.ps1`.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::{fs, io};

use alacritty_terminal::event::Event;

use crate::session::{Session, Size};
use crate::{Error, TITLE, remy_path};

const POWERSHELL_SETUP: &str = include_str!("powershell.ps1");
const ALT_P: &[u8] = b"\x1bp";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Remy,
    PowerShell,
}

impl Kind {
    pub fn other(self) -> Self {
        match self {
            Self::Remy => Self::PowerShell,
            Self::PowerShell => Self::Remy,
        }
    }

    /// The title until the shell sets one.
    pub fn title(self) -> &'static str {
        match self {
            Self::Remy => TITLE,
            Self::PowerShell => "PowerShell",
        }
    }

    pub fn program(self) -> String {
        match self {
            Self::Remy => remy_path(),
            Self::PowerShell => {
                let windows = std::env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".into());
                format!(r"{windows}\System32\WindowsPowerShell\v1.0\powershell.exe")
            }
        }
    }

    fn args(self) -> Vec<String> {
        match self {
            Self::Remy => Vec::new(),
            Self::PowerShell => ["-NoLogo", "-NoExit", "-Command", POWERSHELL_SETUP]
                .map(String::from)
                .to_vec(),
        }
    }
}

pub struct Shell {
    // Dropped first, so the shell has ended when its messages are deleted.
    pub session: Session,
    pub title: String,
    messages: Messages,
}

impl Shell {
    /// Starts in `folder` if it exists.
    pub fn start(
        kind: Kind,
        folder: Option<PathBuf>,
        size: Size,
        on_event: impl Fn(Event) + Send + Sync + 'static,
    ) -> Result<Self, Error> {
        let program = kind.program();
        let explain = |error| format!("Can't start {program}: {error}");
        let messages = Messages::new().map_err(explain)?;
        let mut environment = vec![("REMY_WINDOW_DIR", messages.0.to_string_lossy().into())];
        // Only the first shell greets the user, unless the settings of `fetch` say otherwise.
        static HAS_STARTED: AtomicBool = AtomicBool::new(false);
        if !HAS_STARTED.swap(true, Ordering::Relaxed) {
            environment.push(("REMY_FIRST_SHELL", "1".into()));
        }
        let session = Session::spawn(
            &program,
            kind.args(),
            folder.filter(|folder| folder.is_dir()),
            environment,
            size,
            on_event,
        )
        .map_err(explain)?;
        Ok(Self {
            session,
            title: kind.title().into(),
            messages,
        })
    }

    /// None if the shell hasn't shown its prompt yet.
    pub fn state(&self) -> Option<State> {
        self.messages.state()
    }

    /// Changes the shell's current folder, unless a program is running in it.
    pub fn go_to(&self, folder: &Path) {
        let Some(State {
            idle: true,
            folder: current,
        }) = self.state()
        else {
            return;
        };
        if current != folder && self.messages.ask_to_go(folder).is_ok() {
            self.session.write(ALT_P);
        }
    }
}

#[derive(Debug, PartialEq, Eq)]
pub struct State {
    /// Whether the shell is at its prompt.
    pub idle: bool,
    pub folder: PathBuf,
}

/// Holds the messages of every shell in this window.
fn all_messages() -> PathBuf {
    std::env::temp_dir().join(format!("remy-window-{}", std::process::id()))
}

/// For when the window closes, which doesn't wait for every shell to be dropped.
pub fn delete_all_messages() {
    let _ = fs::remove_dir_all(all_messages());
}

/// The folder for messages, deleted when dropped.
struct Messages(PathBuf);

impl Messages {
    fn new() -> io::Result<Self> {
        static COUNT: AtomicU32 = AtomicU32::new(0);
        let count = COUNT.fetch_add(1, Ordering::Relaxed);
        let dir = all_messages().join(count.to_string());
        // A window that crashed may have left one with the same name.
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir)?;
        Ok(Self(dir))
    }

    fn state(&self) -> Option<State> {
        let text = fs::read_to_string(self.0.join("state")).ok()?;
        let (state, folder) = text.split_once('\n')?;
        (!folder.is_empty()).then(|| State {
            idle: state == "idle",
            folder: folder.into(),
        })
    }

    fn ask_to_go(&self, folder: &Path) -> io::Result<()> {
        let folder = folder.to_string_lossy();
        fs::write(self.0.join("go"), &*folder)?;
        // Holds until the shell has moved, in case the user switches again before that.
        fs::write(self.0.join("state"), format!("busy\n{folder}"))
    }
}

impl Drop for Messages {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
