//! remy-window: the terminal window for remy.

#![windows_subsystem = "windows"]

mod colors;
mod keys;
mod session;
mod view;

use std::num::NonZeroU32;
use std::sync::Arc;
use std::time::{Duration, Instant};

use alacritty_terminal::event::Event as TermEvent;
use alacritty_terminal::grid::Scroll;
use alacritty_terminal::index::{Point, Side};
use alacritty_terminal::selection::{Selection, SelectionType};
use alacritty_terminal::term::TermMode;
use egui::{Pos2, ViewportId};
use egui_wgpu::wgpu::PowerPreference;
use egui_wgpu::winit::Painter;
use egui_wgpu::{RendererOptions, WgpuConfiguration, WgpuSetup, WgpuSetupCreateNew};
use winit::application::ApplicationHandler;
use winit::dpi::LogicalSize;
use winit::event::{ElementState, Ime, KeyEvent, MouseButton, MouseScrollDelta, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop, EventLoopProxy};
use winit::keyboard::{Key, ModifiersState, NamedKey};
use winit::window::{Window, WindowId};

use session::{Session, Size};
use view::Layout;

type Error = Box<dyn std::error::Error>;

const TITLE: &str = "remy";
const DOUBLE_CLICK: Duration = Duration::from_millis(500);
const WHEEL_LINES: f32 = 3.0;

fn main() {
    if let Err(error) = run() {
        show_error(&error.to_string());
        std::process::exit(1);
    }
}

fn run() -> Result<(), Error> {
    let event_loop = EventLoop::with_user_event().build()?;
    event_loop.set_control_flow(ControlFlow::Wait);
    let mut app = App {
        proxy: event_loop.create_proxy(),
        pane: None,
        error: None,
    };
    event_loop.run_app(&mut app)?;
    app.error.map_or(Ok(()), Err)
}

/// There is no console to print to.
fn show_error(message: &str) {
    use windows_sys::Win32::UI::WindowsAndMessaging::{MB_ICONERROR, MB_OK, MessageBoxW};
    let wide = |text: &str| text.encode_utf16().chain([0]).collect::<Vec<u16>>();
    let (message, title) = (wide(message), wide(TITLE));
    // SAFETY: both strings end in a zero and outlive the call. No owner window is needed.
    unsafe {
        MessageBoxW(
            std::ptr::null_mut(),
            message.as_ptr(),
            title.as_ptr(),
            MB_OK | MB_ICONERROR,
        );
    }
}

/// remy.exe next to this program, or else the one on PATH.
fn remy_path() -> String {
    std::env::current_exe()
        .ok()
        .map(|exe| exe.with_file_name("remy.exe"))
        .filter(|path| path.exists())
        .and_then(|path| path.into_os_string().into_string().ok())
        .unwrap_or_else(|| "remy.exe".into())
}

struct App {
    proxy: EventLoopProxy<TermEvent>,
    pane: Option<Pane>,
    error: Option<Error>,
}

impl App {
    fn stop_on_error(&mut self, event_loop: &ActiveEventLoop, result: Result<(), Error>) {
        if let Err(error) = result {
            self.error = Some(error);
            event_loop.exit();
        }
    }
}

impl ApplicationHandler<TermEvent> for App {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.pane.is_some() {
            return;
        }
        let result = Pane::open(event_loop, self.proxy.clone()).map(|pane| self.pane = Some(pane));
        self.stop_on_error(event_loop, result);
    }

    fn user_event(&mut self, event_loop: &ActiveEventLoop, event: TermEvent) {
        if let TermEvent::Exit = event {
            event_loop.exit();
        } else if let Some(pane) = &mut self.pane {
            pane.on_term_event(event);
        }
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, _: WindowId, event: WindowEvent) {
        let Some(pane) = &mut self.pane else { return };
        match event {
            WindowEvent::CloseRequested => event_loop.exit(),
            WindowEvent::RedrawRequested => {
                let result = pane.redraw();
                self.stop_on_error(event_loop, result);
            }
            event => pane.on_window_event(event),
        }
    }

    fn exiting(&mut self, _: &ActiveEventLoop) {
        self.pane = None;
    }
}

struct Click {
    time: Instant,
    cell: Point,
    count: u8,
}

/// The window and the one shell in it.
struct Pane {
    // Dropped first, so the shell closes before the window does.
    /// Started on the first redraw, when the size in cells is known.
    session: Option<Session>,
    proxy: EventLoopProxy<TermEvent>,
    painter: Painter,
    egui: egui_winit::State,
    window: Arc<Window>,
    layout: Option<Layout>,
    focused: bool,
    modifiers: ModifiersState,
    pointer: Pos2,
    selecting: bool,
    last_click: Option<Click>,
    /// Part of a line left over from smooth scrolling.
    scroll_rest: f32,
}

impl Pane {
    fn open(event_loop: &ActiveEventLoop, proxy: EventLoopProxy<TermEvent>) -> Result<Self, Error> {
        // Shown after the first redraw, so it doesn't flash white.
        let attributes = Window::default_attributes()
            .with_title(TITLE)
            .with_inner_size(LogicalSize::new(960.0, 600.0))
            .with_visible(false);
        let window = Arc::new(event_loop.create_window(attributes)?);
        window.set_ime_allowed(true);

        let ctx = egui::Context::default();
        view::install_fonts(&ctx);
        let setup = WgpuSetupCreateNew {
            // Saves power. Also, on laptops with two GPUs this one usually drives the screen, and
            // Windows can squash frames by a few pixels when it copies them from the other one.
            power_preference: PowerPreference::LowPower,
            ..WgpuSetupCreateNew::from_display_handle(event_loop.owned_display_handle())
        };
        let config = WgpuConfiguration {
            wgpu_setup: WgpuSetup::CreateNew(setup),
            ..Default::default()
        };
        let options = RendererOptions::default();
        let mut painter = pollster::block_on(Painter::new(ctx.clone(), config, false, options));
        pollster::block_on(painter.set_window(ViewportId::ROOT, Some(window.clone())))?;
        let egui = egui_winit::State::new(
            ctx,
            ViewportId::ROOT,
            &window,
            Some(window.scale_factor() as f32),
            None,
            painter.max_texture_side(),
        );

        let mut pane = Self {
            session: None,
            proxy,
            painter,
            egui,
            window,
            layout: None,
            focused: true,
            modifiers: ModifiersState::empty(),
            pointer: Pos2::ZERO,
            selecting: false,
            last_click: None,
            scroll_rest: 0.0,
        };
        pane.redraw()?;
        pane.window.set_visible(true);
        Ok(pane)
    }

    fn redraw(&mut self) -> Result<(), Error> {
        let pixels = self.window.inner_size();
        if pixels.width == 0 || pixels.height == 0 {
            return Ok(()); // Minimized.
        }
        let input = self.egui.take_egui_input(&self.window);
        let ctx = self.egui.egui_ctx().clone();
        let mut output = ctx.run_ui(input, |ui| {
            let layout = Layout::new(ui.ctx(), ui.ctx().content_rect());
            self.layout = Some(layout);
            if let Some(session) = &mut self.session {
                session.resize(layout.size);
                let painter = ui.ctx().layer_painter(egui::LayerId::background());
                view::draw(&painter, &layout, &session.term.lock(), self.focused);
            }
        });
        let primitives = ctx.tessellate(output.shapes, output.pixels_per_point);
        self.painter.paint_and_update_textures(
            ViewportId::ROOT,
            output.pixels_per_point,
            [0.0, 0.0, 0.0, 1.0],
            &primitives,
            &mut output.textures_delta,
            Vec::new(),
            &self.window,
        );
        if output
            .viewport_output
            .values()
            .any(|viewport| viewport.repaint_delay.is_zero())
        {
            self.window.request_redraw();
        }
        if let (None, Some(layout)) = (&self.session, self.layout) {
            self.session = Some(self.start_shell(layout.size)?);
        }
        Ok(())
    }

    fn start_shell(&self, size: Size) -> Result<Session, Error> {
        let proxy = self.proxy.clone();
        let program = remy_path();
        // Sending fails only while the window is closing.
        let on_event = move |event| drop(proxy.send_event(event));
        Session::spawn(&program, Vec::new(), size, on_event)
            .map_err(|error| format!("Can't start {program}: {error}").into())
    }

    fn on_term_event(&mut self, event: TermEvent) {
        let Some(session) = &self.session else { return };
        match event {
            TermEvent::Wakeup => self.window.request_redraw(),
            TermEvent::PtyWrite(text) => session.write(text.into_bytes()),
            // Windows first names the console after the program's path.
            TermEvent::Title(title) if title == remy_path() => self.window.set_title(TITLE),
            TermEvent::Title(title) => self.window.set_title(&title),
            TermEvent::ResetTitle => self.window.set_title(TITLE),
            TermEvent::ClipboardStore(_, text) => self.egui.set_clipboard_text(text),
            TermEvent::ColorRequest(index, reply) => {
                let color = colors::lookup(index, session.term.lock().colors());
                session.write(reply(color).into_bytes());
            }
            TermEvent::TextAreaSizeRequest(reply) => {
                session.write(reply(session.size().into()).into_bytes());
            }
            _ => {}
        }
    }

    fn on_window_event(&mut self, event: WindowEvent) {
        // Keys go to the shell alone: egui would treat some as its own shortcuts.
        if !matches!(
            event,
            WindowEvent::KeyboardInput { .. } | WindowEvent::Ime(_)
        ) {
            let _ = self.egui.on_window_event(&self.window, &event);
        }
        match event {
            WindowEvent::Resized(size) => {
                if let (Some(width), Some(height)) =
                    (NonZeroU32::new(size.width), NonZeroU32::new(size.height))
                {
                    self.painter
                        .on_window_resized(ViewportId::ROOT, width, height);
                    self.window.request_redraw();
                }
            }
            WindowEvent::ScaleFactorChanged { .. } | WindowEvent::Occluded(false) => {
                self.window.request_redraw();
            }
            WindowEvent::Focused(focused) => self.on_focus(focused),
            WindowEvent::ModifiersChanged(modifiers) => self.modifiers = modifiers.state(),
            WindowEvent::KeyboardInput {
                event,
                is_synthetic: false,
                ..
            } if event.state == ElementState::Pressed => {
                self.on_key(&event);
            }
            WindowEvent::Ime(Ime::Commit(text)) => {
                if let Some(session) = &self.session {
                    session.type_input(text.into_bytes());
                }
            }
            WindowEvent::CursorMoved { position, .. } => {
                let position = position.to_logical::<f32>(self.window.scale_factor());
                self.pointer = Pos2::new(position.x, position.y);
                if self.selecting {
                    self.extend_selection();
                }
            }
            WindowEvent::MouseInput { state, button, .. } => match (button, state) {
                (MouseButton::Left, ElementState::Pressed) => self.start_selection(),
                (MouseButton::Left, ElementState::Released) => self.selecting = false,
                (MouseButton::Right, ElementState::Pressed) => {
                    if !self.copy() {
                        self.paste();
                    }
                }
                _ => {}
            },
            WindowEvent::MouseWheel { delta, .. } => self.on_wheel(delta),
            _ => {}
        }
    }

    fn on_focus(&mut self, focused: bool) {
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
        self.window.request_redraw();
    }

    fn on_key(&mut self, event: &KeyEvent) {
        let (ctrl, shift) = (self.modifiers.control_key(), self.modifiers.shift_key());
        let alt = self.modifiers.alt_key();
        match &event.logical_key {
            Key::Character(c) if ctrl && !alt && c.eq_ignore_ascii_case("c") => {
                // Without a selection, Ctrl+C interrupts, and Ctrl+Shift+C does nothing.
                if self.copy() || shift {
                    return;
                }
            }
            Key::Character(c) if ctrl && !alt && c.eq_ignore_ascii_case("v") => {
                return self.paste();
            }
            Key::Named(NamedKey::Insert) if shift && !ctrl && !alt => return self.paste(),
            Key::Named(key) if shift && !ctrl && !alt => {
                let scroll = match key {
                    NamedKey::PageUp => Some(Scroll::PageUp),
                    NamedKey::PageDown => Some(Scroll::PageDown),
                    NamedKey::Home => Some(Scroll::Top),
                    NamedKey::End => Some(Scroll::Bottom),
                    _ => None,
                };
                if let Some(scroll) = scroll {
                    return self.scroll(scroll);
                }
            }
            _ => {}
        }
        let Some(session) = &self.session else { return };
        let app_cursor = session.term.lock().mode().contains(TermMode::APP_CURSOR);
        let text = event.text.as_deref();
        if let Some(bytes) = keys::encode(&event.logical_key, text, self.modifiers, app_cursor) {
            session.type_input(bytes);
            self.window.request_redraw();
        }
    }

    fn scroll(&self, scroll: Scroll) {
        if let Some(session) = &self.session {
            session.term.lock().scroll_display(scroll);
            self.window.request_redraw();
        }
    }

    fn on_wheel(&mut self, delta: MouseScrollDelta) {
        let (Some(session), Some(layout)) = (&self.session, &self.layout) else {
            return;
        };
        self.scroll_rest += match delta {
            MouseScrollDelta::LineDelta(_, lines) => lines * WHEEL_LINES,
            MouseScrollDelta::PixelDelta(pixels) => {
                layout.lines_in(pixels.to_logical::<f32>(self.window.scale_factor()).y)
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
        if self.selecting {
            self.extend_selection();
        }
    }

    fn pointer_cell(&self) -> Option<(Point, Side)> {
        let offset = self.session.as_ref()?.term.lock().grid().display_offset();
        Some(self.layout?.cell_at(self.pointer, offset))
    }

    fn start_selection(&mut self) {
        let Some((cell, side)) = self.pointer_cell() else {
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
        self.window.request_redraw();
    }

    fn extend_selection(&self) {
        let (Some(session), Some((cell, side))) = (&self.session, self.pointer_cell()) else {
            return;
        };
        if let Some(selection) = &mut session.term.lock().selection {
            selection.update(cell, side);
        }
        self.window.request_redraw();
    }

    /// Copies the selection and clears it. False if nothing is selected.
    fn copy(&mut self) -> bool {
        let Some(session) = &self.session else {
            return false;
        };
        let mut term = session.term.lock();
        let Some(text) = term.selection_to_string().filter(|text| !text.is_empty()) else {
            return false;
        };
        term.selection = None;
        drop(term);
        self.egui.set_clipboard_text(text);
        self.window.request_redraw();
        true
    }

    fn paste(&mut self) {
        if let (Some(session), Some(text)) = (&self.session, self.egui.clipboard_text()) {
            session.paste(&text);
            self.window.request_redraw();
        }
    }
}
