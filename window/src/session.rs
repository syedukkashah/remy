//! A shell running in a pseudoconsole, and the terminal state it draws into.

use std::borrow::Cow;
use std::collections::HashMap;
use std::io;
use std::path::PathBuf;
use std::sync::Arc;
use std::thread::JoinHandle;

use alacritty_terminal::event::{Event, EventListener, WindowSize};
use alacritty_terminal::event_loop::{EventLoop, EventLoopSender, Msg, State};
use alacritty_terminal::grid::{Dimensions, Scroll};
use alacritty_terminal::sync::FairMutex;
use alacritty_terminal::term::{Config, Term, TermMode};
use alacritty_terminal::tty::{self, Pty, Shell};
use alacritty_terminal::vte::ansi::{CursorShape, CursorStyle};
use windows_sys::Win32::System::Console::SetConsoleCtrlHandler;

use crate::settings;

/// Passes terminal events to whoever owns the session.
#[derive(Clone)]
pub struct Listener(Arc<dyn Fn(Event) + Send + Sync>);

impl EventListener for Listener {
    fn send_event(&self, event: Event) {
        (self.0)(event);
    }
}

/// The terminal's size in cells, and the size of a cell in pixels.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Size {
    pub columns: u16,
    pub lines: u16,
    pub cell_width: u16,
    pub cell_height: u16,
}

impl Dimensions for Size {
    fn total_lines(&self) -> usize {
        self.screen_lines()
    }

    fn screen_lines(&self) -> usize {
        self.lines.into()
    }

    fn columns(&self) -> usize {
        self.columns.into()
    }
}

impl From<Size> for WindowSize {
    fn from(size: Size) -> Self {
        Self {
            num_lines: size.lines,
            num_cols: size.columns,
            cell_width: size.cell_width,
            cell_height: size.cell_height,
        }
    }
}

pub struct Session {
    pub term: Arc<FairMutex<Term<Listener>>>,
    size: Size,
    cursor: settings::CursorStyle,
    sender: EventLoopSender,
    io_thread: Option<JoinHandle<(EventLoop<Pty, Listener>, State)>>,
}

impl Session {
    /// Starts `program` in `folder`, or else in the window's own folder.
    /// `on_event` is called from the thread that reads its output.
    pub fn spawn(
        program: &str,
        args: Vec<String>,
        folder: Option<PathBuf>,
        env: Vec<(&str, String)>,
        size: Size,
        on_event: impl Fn(Event) + Send + Sync + 'static,
    ) -> io::Result<Self> {
        let options = tty::Options {
            // The program name is not escaped for us, and its path may have spaces.
            shell: Some(Shell::new(format!("\"{program}\""), args)),
            escape_args: true,
            working_directory: folder,
            drain_on_exit: true,
            env: HashMap::from([
                ("TERM".into(), "xterm-256color".into()),
                ("COLORTERM".into(), "truecolor".into()),
                ("TERM_PROGRAM".into(), "remy".into()),
            ])
            .into_iter()
            .chain(env.into_iter().map(|(name, value)| (name.into(), value)))
            .collect(),
        };
        // Programs inherit whether Ctrl+C is ignored, and whatever started the window may ignore it.
        // SAFETY: Without a handler, this only sets that flag for this process.
        unsafe { SetConsoleCtrlHandler(None, 0) };
        let pty = tty::new(&options, size.into(), 0)?;
        let listener = Listener(Arc::new(on_event));
        let term = Term::new(Config::default(), &size, listener.clone());
        let term = Arc::new(FairMutex::new(term));
        let event_loop = EventLoop::new(term.clone(), listener, pty, true, false)?;
        Ok(Self {
            term,
            size,
            cursor: settings::CursorStyle::default(),
            sender: event_loop.channel(),
            io_thread: Some(event_loop.spawn()),
        })
    }

    pub fn size(&self) -> Size {
        self.size
    }

    pub fn resize(&mut self, size: Size) {
        if size != self.size {
            self.size = size;
            self.term.lock().resize(size);
            let _ = self.sender.send(Msg::Resize(size.into()));
        }
    }

    /// The cursor to show, unless a program chooses another one.
    pub fn set_cursor(&mut self, cursor: settings::CursorStyle) {
        if cursor == self.cursor {
            return;
        }
        self.cursor = cursor;
        let shape = match cursor {
            settings::CursorStyle::Block => CursorShape::Block,
            settings::CursorStyle::Beam => CursorShape::Beam,
            settings::CursorStyle::Underline => CursorShape::Underline,
        };
        self.term.lock().set_options(Config {
            default_cursor_style: CursorStyle {
                shape,
                blinking: false,
            },
            ..Default::default()
        });
    }

    /// Sends bytes to the shell. Sending fails only once the shell has exited.
    pub fn write(&self, bytes: impl Into<Cow<'static, [u8]>>) {
        let _ = self.sender.send(Msg::Input(bytes.into()));
    }

    /// Sends something the user typed, so the view returns to the prompt.
    pub fn type_input(&self, bytes: impl Into<Cow<'static, [u8]>>) {
        let mut term = self.term.lock();
        term.selection = None;
        term.scroll_display(Scroll::Bottom);
        drop(term);
        self.write(bytes);
    }

    pub fn paste(&self, text: &str) {
        let bracketed = self.term.lock().mode().contains(TermMode::BRACKETED_PASTE);
        let bytes = paste_bytes(text, bracketed);
        if !bytes.is_empty() {
            self.type_input(bytes);
        }
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        // The thread owns the pseudoconsole. Waiting for it closes the shell cleanly.
        let _ = self.sender.send(Msg::Shutdown);
        if let Some(thread) = self.io_thread.take() {
            let _ = thread.join();
        }
    }
}

/// Newlines become Enter. Other control characters are dropped, so pasted text
/// can't send escape sequences, such as one that ends the bracketed paste early.
fn paste_bytes(text: &str, bracketed: bool) -> Vec<u8> {
    let text: String = text
        .replace("\r\n", "\r")
        .replace('\n', "\r")
        .chars()
        .filter(|c| !c.is_control() || matches!(c, '\r' | '\t'))
        .collect();
    if bracketed && !text.is_empty() {
        format!("\x1b[200~{text}\x1b[201~").into_bytes()
    } else {
        text.into_bytes()
    }
}

#[cfg(test)]
mod tests {
    use std::sync::mpsc;
    use std::time::{Duration, Instant};

    use alacritty_terminal::index::{Column, Line, Point};

    use super::*;

    const SIZE: Size = Size {
        columns: 80,
        lines: 24,
        cell_width: 8,
        cell_height: 16,
    };

    #[test]
    fn paste_cannot_escape_brackets() {
        assert_eq!(paste_bytes("a\r\nb\nc\t", false), b"a\rb\rc\t");
        assert_eq!(
            paste_bytes("x\x1b[201~\x03y", true),
            b"\x1b[200~x[201~y\x1b[201~"
        );
        assert_eq!(paste_bytes("\x1b", true), b"");
    }

    /// Runs events until `done` is true for the text on screen.
    fn wait_for(session: &Session, events: &mpsc::Receiver<Event>, done: impl Fn(&str) -> bool) {
        let deadline = Instant::now() + Duration::from_secs(20);
        loop {
            let text = {
                let term = session.term.lock();
                let end = Point::new(term.bottommost_line(), term.last_column());
                term.bounds_to_string(Point::new(Line(0), Column(0)), end)
            };
            if done(&text) {
                return;
            }
            assert!(Instant::now() < deadline, "timed out; screen:\n{text}");
            if let Ok(Event::PtyWrite(reply)) = events.recv_timeout(Duration::from_millis(100)) {
                session.write(reply.into_bytes());
            }
        }
    }

    #[test]
    fn runs_a_shell_and_resizes_it() {
        let (tx, rx) = mpsc::channel();
        let mut session = Session::spawn(
            "cmd.exe",
            vec!["/q".into()],
            None,
            Vec::new(),
            SIZE,
            move |event| {
                let _ = tx.send(event);
            },
        )
        .unwrap();
        session.type_input(&b"echo %TERM_PROGRAM%-works\r"[..]);
        wait_for(&session, &rx, |text| text.contains("remy-works"));

        session.resize(Size {
            columns: 100,
            lines: 30,
            ..SIZE
        });
        session.type_input(&b"cls & mode con\r"[..]);
        wait_for(&session, &rx, |text| {
            text.lines()
                .any(|line| line.contains("Columns:") && line.ends_with("100"))
        });

        session.type_input(&b"exit\r"[..]);
        let deadline = Instant::now() + Duration::from_secs(20);
        while !matches!(rx.recv_timeout(Duration::from_secs(20)), Ok(Event::Exit)) {
            assert!(Instant::now() < deadline, "the shell did not exit");
        }
    }
}
