//! One pane: a shell, where it is drawn, and what is selected in it.

use std::time::{Duration, Instant};

use alacritty_terminal::event::Event;
use alacritty_terminal::grid::Scroll;
use alacritty_terminal::index::{Point, Side};
use alacritty_terminal::selection::{Selection, SelectionType};
use alacritty_terminal::term::TermMode;
use egui::{Pos2, Rect};
use winit::event::{KeyEvent, MouseScrollDelta};
use winit::keyboard::{Key, ModifiersState, NamedKey};

use crate::colors::Palette;
use crate::session::{Session, Size};
use crate::view::{self, Layout};
use crate::{Error, TITLE, keys, remy_path};

const DOUBLE_CLICK: Duration = Duration::from_millis(500);
const WHEEL_LINES: f32 = 3.0;

struct Click {
    time: Instant,
    cell: Point,
    count: u8,
}

pub struct Pane {
    /// Started after the first draw, when the size in cells is known.
    session: Option<Session>,
    layout: Option<Layout>,
    pub title: String,
    focused: bool,
    selecting: bool,
    last_click: Option<Click>,
    /// Part of a line left over from smooth scrolling.
    scroll_rest: f32,
}

impl Pane {
    pub fn new() -> Self {
        Self {
            session: None,
            layout: None,
            title: TITLE.into(),
            focused: false,
            selecting: false,
            last_click: None,
            scroll_rest: 0.0,
        }
    }

    pub fn draw(&mut self, painter: &egui::Painter, area: Rect, palette: &Palette, font_size: f32) {
        let layout = Layout::new(painter.ctx(), area, font_size);
        self.layout = Some(layout);
        if let Some(session) = &mut self.session {
            session.resize(layout.size);
            let painter = painter.with_clip_rect(area);
            let term = session.term.lock();
            view::draw(&painter, &layout, &term, palette, self.focused);
        }
    }

    /// The size to start the shell with, if it should be started now.
    pub fn wants_shell(&self) -> Option<Size> {
        match (&self.session, &self.layout) {
            (None, Some(layout)) => Some(layout.size),
            _ => None,
        }
    }

    pub fn start_shell(
        &mut self,
        size: Size,
        on_event: impl Fn(Event) + Send + Sync + 'static,
    ) -> Result<(), Error> {
        let program = remy_path();
        let session = Session::spawn(&program, Vec::new(), size, on_event)
            .map_err(|error| format!("Can't start {program}: {error}"))?;
        self.session = Some(session);
        Ok(())
    }

    /// Answers a question that the program in the terminal asked.
    pub fn answer(&self, event: Event, palette: &Palette) {
        let Some(session) = &self.session else { return };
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
        if let Some(session) = &self.session {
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
        let Some(session) = &self.session else { return };
        let app_cursor = session.term.lock().mode().contains(TermMode::APP_CURSOR);
        let text = event.text.as_deref();
        if let Some(bytes) = keys::encode(&event.logical_key, text, modifiers, app_cursor) {
            session.type_input(bytes);
        }
    }

    pub fn type_text(&self, text: String) {
        if let Some(session) = &self.session {
            session.type_input(text.into_bytes());
        }
    }

    pub fn paste(&self, text: &str) {
        if let Some(session) = &self.session {
            session.paste(text);
        }
    }

    pub fn scroll(&self, scroll: Scroll) {
        if let Some(session) = &self.session {
            session.term.lock().scroll_display(scroll);
        }
    }

    pub fn on_wheel(&mut self, delta: MouseScrollDelta, pointer: Pos2, scale: f64) {
        let (Some(session), Some(layout)) = (&self.session, &self.layout) else {
            return;
        };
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
        let offset = self.session.as_ref()?.term.lock().grid().display_offset();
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
        if let Some(session) = &self.session {
            session.term.lock().selection = Some(Selection::new(kind, cell, side));
        }
        self.selecting = true;
    }

    /// Extends the selection if one is being made. False if not.
    pub fn on_pointer_moved(&self, pointer: Pos2) -> bool {
        if !self.selecting {
            return false;
        }
        let (Some(session), Some((cell, side))) = (&self.session, self.cell_at(pointer)) else {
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
        let mut term = self.session.as_ref()?.term.lock();
        let text = term.selection_to_string().filter(|text| !text.is_empty())?;
        term.selection = None;
        Some(text)
    }
}
