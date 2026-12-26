//! One pane: its shells, where the shown one is drawn, and what is selected in it.

use std::path::PathBuf;
use std::time::{Duration, Instant};

use alacritty_terminal::event::Event;
use alacritty_terminal::grid::Scroll;
use alacritty_terminal::index::{Point, Side};
use alacritty_terminal::selection::{Selection, SelectionType};
use alacritty_terminal::term::TermMode;
use egui::{Pos2, Rect};
use winit::event::{KeyEvent, MouseScrollDelta};
use winit::keyboard::{Key, ModifiersState, NamedKey};

use crate::chrome::Chrome;
use crate::colors::Palette;
use crate::session::{Session, Size};
use crate::settings::Settings;
use crate::shell::{Kind, Shell};
use crate::view::{self, Layout};
use crate::{Error, keys};

const DOUBLE_CLICK: Duration = Duration::from_millis(500);
const WHEEL_LINES: f32 = 3.0;

struct Click {
    time: Instant,
    cell: Point,
    count: u8,
}

pub struct Pane {
    /// Started when first shown, after a draw, when the size in cells is known.
    remy: Option<Shell>,
    powershell: Option<Shell>,
    shown: Kind,
    layout: Option<Layout>,
    focused: bool,
    selecting: bool,
    last_click: Option<Click>,
    /// Part of a line left over from smooth scrolling.
    scroll_rest: f32,
}

impl Pane {
    pub fn new() -> Self {
        Self {
            remy: None,
            powershell: None,
            shown: Kind::Remy,
            layout: None,
            focused: false,
            selecting: false,
            last_click: None,
            scroll_rest: 0.0,
        }
    }

    fn shell(&self, kind: Kind) -> Option<&Shell> {
        match kind {
            Kind::Remy => self.remy.as_ref(),
            Kind::PowerShell => self.powershell.as_ref(),
        }
    }

    fn slot(&mut self, kind: Kind) -> &mut Option<Shell> {
        match kind {
            Kind::Remy => &mut self.remy,
            Kind::PowerShell => &mut self.powershell,
        }
    }

    /// The session that is shown and gets the input.
    fn session(&self) -> Option<&Session> {
        self.shell(self.shown).map(|shell| &shell.session)
    }

    pub fn shown(&self) -> Kind {
        self.shown
    }

    pub fn title(&self) -> &str {
        self.shell(self.shown)
            .map_or(self.shown.title(), |shell| &shell.title)
    }

    /// Without a title, the shell gets its default one. True if the pane's title changed.
    pub fn set_title(&mut self, kind: Kind, title: Option<String>) -> bool {
        // Windows first names the console after the program's path.
        let title = title
            .filter(|title| !title.eq_ignore_ascii_case(&kind.program()))
            .unwrap_or_else(|| kind.title().into());
        let shown = self.shown == kind;
        match self.slot(kind) {
            Some(shell) if shell.title != title => {
                shell.title = title;
                shown
            }
            _ => false,
        }
    }

    /// Shows the other shell, in the current folder of this one.
    /// If it isn't running yet, it starts after the next draw.
    pub fn switch_shell(&mut self) {
        let folder = self.folder();
        self.show(self.shown.other());
        if let (Some(folder), Some(shell)) = (folder, self.shell(self.shown)) {
            shell.go_to(&folder);
        }
    }

    fn show(&mut self, kind: Kind) {
        let focused = self.focused;
        self.set_focused(false);
        self.shown = kind;
        self.last_click = None;
        self.scroll_rest = 0.0;
        self.set_focused(focused);
    }

    /// The current folder of the shown shell, if known.
    fn folder(&self) -> Option<PathBuf> {
        Some(self.shell(self.shown)?.state()?.folder)
    }

    /// Shows the other shell if it runs. False if it doesn't.
    pub fn show_remaining(&mut self) -> bool {
        let other = self.shown.other();
        let running = self.shell(other).is_some();
        if running {
            self.show(other);
        }
        running
    }

    /// Removes a shell that ended. False if the pane should close with it.
    pub fn on_exit(&mut self, kind: Kind) -> bool {
        let ended = self.slot(kind).take();
        // Waits for the shell's console to close, which would freeze the window.
        std::thread::spawn(move || drop(ended));
        if kind != self.shown {
            return true;
        }
        // Leaving remy also leaves a PowerShell in the background, but not what runs in it.
        let powershell = self.powershell.as_ref().and_then(Shell::state);
        if kind == Kind::Remy && powershell.is_some_and(|state| state.idle) {
            return false;
        }
        self.show_remaining()
    }

    pub fn draw(
        &mut self,
        painter: &egui::Painter,
        area: Rect,
        settings: &Settings,
        chrome: &Chrome,
    ) {
        let layout = Layout::new(painter.ctx(), area, settings);
        self.layout = Some(layout);
        let focused = self.focused;
        if let Some(Shell { session, .. }) = self.slot(self.shown) {
            session.resize(layout.size);
            session.set_cursor(settings.cursor.shape);
            let painter = painter.with_clip_rect(area);
            let term = session.term.lock();
            view::draw(&painter, &layout, &term, chrome, focused);
        }
    }

    /// The size to start the shell with, if it should be started now.
    pub fn wants_shell(&self) -> Option<Size> {
        match (self.session(), &self.layout) {
            (None, Some(layout)) => Some(layout.size),
            _ => None,
        }
    }

    pub fn start_shell(
        &mut self,
        size: Size,
        on_event: impl Fn(Event) + Send + Sync + 'static,
    ) -> Result<(), Error> {
        let other = self.shell(self.shown.other()).and_then(Shell::state);
        let folder = other.map(|state| state.folder);
        let shell = Shell::start(self.shown, folder, size, on_event)?;
        *self.slot(self.shown) = Some(shell);
        Ok(())
    }

    /// Answers a question that a program in one of the shells asked.
    pub fn answer(&self, kind: Kind, event: Event, palette: &Palette) {
        let Some(Shell { session, .. }) = self.shell(kind) else {
            return;
        };
        match event {
            Event::PtyWrite(text) => session.write(text.into_bytes()),
            Event::ColorRequest(index, reply) => {
                let color = palette.lookup(index, session.term.lock().colors());
                session.write(reply(color).into_bytes());
            }
            Event::TextAreaSizeRequest(reply) => {
                session.write(reply(session.size().into()).into_bytes());
            }
            _ => {}
        }
    }

    pub fn set_focused(&mut self, focused: bool) {
        if self.focused == focused {
            return;
        }
        self.focused = focused;
        self.selecting &= focused;
        if let Some(session) = self.session() {
            let wants_focus = session.term.lock().mode().contains(TermMode::FOCUS_IN_OUT);
            if wants_focus {
                session.write(if focused {
                    &b"\x1b[I"[..]
                } else {
                    &b"\x1b[O"[..]
                });
            }
        }
    }

    pub fn on_key(&self, event: &KeyEvent, modifiers: ModifiersState) {
        let Some(session) = self.session() else {
            return;
        };
        let app_cursor = session.term.lock().mode().contains(TermMode::APP_CURSOR);
        let text = event.text.as_deref();
        if let Some(bytes) = keys::encode(&event.logical_key, text, modifiers, app_cursor) {
            session.type_input(bytes);
        }
    }

    pub fn type_text(&self, text: String) {
        if let Some(session) = self.session() {
            session.type_input(text.into_bytes());
        }
    }

    pub fn paste(&self, text: &str) {
        if let Some(session) = self.session() {
            session.paste(text);
        }
    }

    pub fn scroll(&self, scroll: Scroll) {
        if let Some(session) = self.session() {
            session.term.lock().scroll_display(scroll);
        }
    }

    pub fn on_wheel(&mut self, delta: MouseScrollDelta, pointer: Pos2, scale: f64) {
        let Some(layout) = &self.layout else { return };
        self.scroll_rest += match delta {
            MouseScrollDelta::LineDelta(_, lines) => lines * WHEEL_LINES,
            MouseScrollDelta::PixelDelta(pixels) => {
                layout.lines_in(pixels.to_logical::<f32>(scale).y)
            }
        };
        let lines = self.scroll_rest.trunc();
        self.scroll_rest -= lines;
        let lines = lines as i32;
        if lines == 0 {
            return;
        }
        let Some(session) = self.session() else {
            return;
        };
        let mode = *session.term.lock().mode();
        if mode.contains(TermMode::ALT_SCREEN | TermMode::ALTERNATE_SCROLL) {
            // Full-screen programs have no scrollback, so the wheel moves their cursor.
            let key = if lines > 0 {
                NamedKey::ArrowUp
            } else {
                NamedKey::ArrowDown
            };
            let app_cursor = mode.contains(TermMode::APP_CURSOR);
            let none = ModifiersState::empty();
            if let Some(bytes) = keys::encode(&Key::Named(key), None, none, app_cursor) {
                session.write(bytes.repeat(lines.unsigned_abs() as usize));
            }
            return;
        }
        self.scroll(Scroll::Delta(lines));
        self.on_pointer_moved(pointer);
    }

    fn cell_at(&self, pos: Pos2) -> Option<(Point, Side)> {
        let offset = self.session()?.term.lock().grid().display_offset();
        Some(self.layout?.cell_at(pos, offset))
    }

    pub fn start_selection(&mut self, pointer: Pos2) {
        let Some((cell, side)) = self.cell_at(pointer) else {
            return;
        };
        let count = match &self.last_click {
            Some(last) if last.cell == cell && last.time.elapsed() < DOUBLE_CLICK => {
                last.count % 3 + 1
            }
            _ => 1,
        };
        self.last_click = Some(Click {
            time: Instant::now(),
            cell,
            count,
        });
        let kind = match count {
            1 => SelectionType::Simple,
            2 => SelectionType::Semantic,
            _ => SelectionType::Lines,
        };
        if let Some(session) = self.session() {
            session.term.lock().selection = Some(Selection::new(kind, cell, side));
        }
        self.selecting = true;
    }

    /// Extends the selection if one is being made. False if not.
    pub fn on_pointer_moved(&self, pointer: Pos2) -> bool {
        if !self.selecting {
            return false;
        }
        let (Some(session), Some((cell, side))) = (self.session(), self.cell_at(pointer)) else {
            return false;
        };
        if let Some(selection) = &mut session.term.lock().selection {
            selection.update(cell, side);
        }
        true
    }

    pub fn end_selection(&mut self) {
        self.selecting = false;
    }

    /// The selected text, which is then no longer selected. None if nothing is selected.
    pub fn take_selection(&self) -> Option<String> {
        let mut term = self.session()?.term.lock();
        let text = term.selection_to_string().filter(|text| !text.is_empty())?;
        term.selection = None;
        Some(text)
    }
}

#[cfg(test)]
mod tests {
    use std::sync::mpsc::{Receiver, Sender, channel};

    use alacritty_terminal::grid::Dimensions;
    use alacritty_terminal::index::{Column, Line, Point};

    use crate::settings::Settings;
    use crate::shell::State;

    use super::*;

    type Events = (Sender<(Kind, Event)>, Receiver<(Kind, Event)>);

    fn start(pane: &mut Pane, events: &Events) {
        let size = Size {
            columns: 100,
            lines: 30,
            cell_width: 8,
            cell_height: 16,
        };
        let (sender, kind) = (events.0.clone(), pane.shown());
        let on_event = move |event| drop(sender.send((kind, event)));
        pane.start_shell(size, on_event).unwrap();
    }

    /// Answers the shells until the shown one is in this state.
    #[track_caller]
    fn wait_for(pane: &Pane, events: &Events, idle: bool, folder: &str) {
        let expected = Some(State {
            idle,
            folder: folder.into(),
        });
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            let state = pane.shell(pane.shown).unwrap().state();
            if state == expected {
                return;
            }
            assert!(Instant::now() < deadline, "{state:?} is not {expected:?}");
            if let Ok((kind, event)) = events.1.recv_timeout(Duration::from_millis(50)) {
                pane.answer(kind, event, &Settings::default().palette());
            }
        }
    }

    /// Answers the shells until the shown one has `expected` on its screen.
    #[track_caller]
    fn wait_for_text(pane: &Pane, events: &Events, expected: &str) {
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            let text = {
                let term = pane.session().unwrap().term.lock();
                let end = Point::new(term.bottommost_line(), term.last_column());
                term.bounds_to_string(Point::new(Line(0), Column(0)), end)
            };
            if text.contains(expected) {
                return;
            }
            assert!(Instant::now() < deadline, "no {expected:?} in:\n{text}");
            if let Ok((kind, event)) = events.1.recv_timeout(Duration::from_millis(50)) {
                pane.answer(kind, event, &Settings::default().palette());
            }
        }
    }

    /// Leaves the shown shell. False if the pane should close with it.
    #[track_caller]
    fn exit(pane: &mut Pane, events: &Events) -> bool {
        let shown = pane.shown();
        pane.type_text("exit\r".into());
        loop {
            let (kind, event) = events.1.recv_timeout(Duration::from_secs(10)).unwrap();
            if kind == shown && matches!(event, Event::Exit) {
                return pane.on_exit(kind);
            }
            pane.answer(kind, event, &Settings::default().palette());
        }
    }

    fn own_folder() -> String {
        std::env::current_dir().unwrap().display().to_string()
    }

    #[test]
    fn folder_follows_between_running_shells() {
        let events = channel();
        let mut pane = Pane::new();
        start(&mut pane, &events);
        wait_for(&pane, &events, true, &own_folder());
        pane.type_text("kept=/c/Windows; cd $kept\r".into());
        wait_for(&pane, &events, true, r"C:\Windows");
        pane.type_text("cd $ke".into());

        // PowerShell starts where remy is.
        pane.switch_shell();
        assert_eq!(pane.shown(), Kind::PowerShell);
        assert_eq!(pane.title(), "PowerShell");
        start(&mut pane, &events);
        wait_for(&pane, &events, true, r"C:\Windows");
        pane.type_text("$kept = 'C:\\Users'; cd $kept\r".into());
        wait_for(&pane, &events, true, r"C:\Users");
        pane.type_text("cd $ke".into());

        // remy still has its variable and the line that wasn't finished.
        pane.switch_shell();
        wait_for(&pane, &events, true, r"C:\Users");
        pane.type_text("pt/System32\r".into());
        wait_for(&pane, &events, true, r"C:\Windows\System32");

        // So does PowerShell.
        pane.switch_shell();
        wait_for(&pane, &events, true, r"C:\Windows\System32");
        pane.type_text("pt\r".into());
        wait_for(&pane, &events, true, r"C:\Users");

        // Switching again at once doesn't bring back an old folder.
        pane.switch_shell();
        pane.switch_shell();
        pane.switch_shell();
        wait_for(&pane, &events, true, r"C:\Users");

        // A running program doesn't get the key press, and its shell stays where it is.
        // Programs can miss a Ctrl+C while they start, so this waits until `cat` answers.
        pane.type_text("cat\r".into());
        wait_for(&pane, &events, false, r"C:\Users");
        pane.type_text("ready\r".into());
        wait_for_text(&pane, &events, "ready\nready");
        pane.switch_shell();
        pane.type_text("cd $kept\\Public\r".into());
        wait_for(&pane, &events, true, r"C:\Users\Public");
        pane.switch_shell();
        wait_for(&pane, &events, false, r"C:\Users");
        pane.type_text("\x03".into());
        wait_for(&pane, &events, true, r"C:\Users");
    }

    #[test]
    fn programs_do_not_get_the_message_folder() {
        let events = channel();
        let mut pane = Pane::new();
        start(&mut pane, &events);
        // `set` fails if there is no such variable.
        pane.type_text("cd /c/Windows; cmd /c 'set REMY_WINDOW_DIR' || cd System32\r".into());
        wait_for(&pane, &events, true, r"C:\Windows\System32");
        pane.switch_shell();
        start(&mut pane, &events);
        pane.type_text("cmd /c set REMY_WINDOW_DIR; if ($LASTEXITCODE) { cd drivers }\r".into());
        wait_for(&pane, &events, true, r"C:\Windows\System32\drivers");
    }

    #[test]
    fn exit_shows_the_other_shell_only_if_needed() {
        let events = channel();
        let mut pane = Pane::new();
        start(&mut pane, &events);
        pane.switch_shell();
        start(&mut pane, &events);
        wait_for(&pane, &events, true, &own_folder());

        // Leaving remy doesn't end what runs in PowerShell.
        pane.type_text("Start-Sleep 60\r".into());
        wait_for(&pane, &events, false, &own_folder());
        pane.switch_shell();
        assert!(exit(&mut pane, &events));
        assert_eq!(pane.shown(), Kind::PowerShell);
        pane.type_text("\x03".into());
        wait_for(&pane, &events, true, &own_folder());

        // Leaving PowerShell goes back to remy.
        pane.switch_shell();
        start(&mut pane, &events);
        pane.switch_shell();
        assert!(exit(&mut pane, &events));
        assert_eq!(pane.shown(), Kind::Remy);

        // Leaving remy closes the pane, even with an unused PowerShell.
        pane.switch_shell();
        start(&mut pane, &events);
        wait_for(&pane, &events, true, &own_folder());
        pane.switch_shell();
        assert!(!exit(&mut pane, &events));
    }
}
