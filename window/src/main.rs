//! remy-window: the terminal window for remy.

#![windows_subsystem = "windows"]

mod chrome;
mod colors;
mod command_palette;
mod keys;
mod pane;
mod screen;
mod session;
mod settings;
mod shell;
mod splits;
mod tab_bar;
mod title_bar;
mod update;
mod view;
mod wallpaper;
mod window;

use alacritty_terminal::event::Event as TermEvent;
use winit::application::ApplicationHandler;
use winit::event::WindowEvent;
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop, EventLoopProxy};
use winit::window::WindowId;

use settings::{Background, Change};
use shell::Kind;
use splits::PaneId;
use wallpaper::Picture;
use window::TabWindow;

type Error = Box<dyn std::error::Error>;

const TITLE: &str = "remy";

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
        window: None,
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
#[cfg(not(test))]
fn remy_path() -> String {
    std::env::current_exe()
        .ok()
        .map(|exe| exe.with_file_name("remy.exe"))
        .filter(|path| path.exists())
        .and_then(|path| path.into_os_string().into_string().ok())
        .unwrap_or_else(|| "remy.exe".into())
}

/// The remy.exe that Cargo built. Tests are in a folder somewhere below it.
#[cfg(test)]
fn remy_path() -> String {
    let test = std::env::current_exe().unwrap();
    let mut paths = test.ancestors().map(|folder| folder.join("remy.exe"));
    let remy = paths.find(|path| path.exists());
    let remy = remy.expect("remy.exe should be built first, with `cargo build --workspace`");
    remy.to_str().unwrap().into()
}

/// What other threads send to the window.
enum UserEvent {
    Term(PaneId, Kind, TermEvent),
    SettingsChanged,
    /// The picture for these settings, or why there is none.
    Wallpaper(Background, Result<Picture, String>),
    /// The names of the fonts to choose from.
    Fonts(Vec<String>),
    ChangeSettings(Change),
    /// The user pressed the close button that remy draws.
    Exit,
}

struct App {
    proxy: EventLoopProxy<UserEvent>,
    window: Option<TabWindow>,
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

impl ApplicationHandler<UserEvent> for App {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.window.is_some() {
            return;
        }
        let result = TabWindow::open(event_loop, self.proxy.clone());
        let result = result.map(|window| self.window = Some(window));
        self.stop_on_error(event_loop, result);
    }

    fn user_event(&mut self, event_loop: &ActiveEventLoop, event: UserEvent) {
        let Some(window) = &mut self.window else {
            return;
        };
        match event {
            UserEvent::Term(pane, kind, event) => window.on_term_event(pane, kind, event),
            UserEvent::SettingsChanged => window.load_settings(),
            UserEvent::Wallpaper(background, result) => window.on_wallpaper(&background, result),
            UserEvent::Fonts(fonts) => window.on_fonts(fonts),
            UserEvent::Exit => event_loop.exit(),
            UserEvent::ChangeSettings(change) => window.change_settings(&change),
        }
        if window.is_empty() {
            event_loop.exit();
        }
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, _: WindowId, event: WindowEvent) {
        let Some(window) = &mut self.window else {
            return;
        };
        let result = match event {
            WindowEvent::CloseRequested => return event_loop.exit(),
            WindowEvent::RedrawRequested => window.redraw(),
            event => {
                window.on_window_event(event);
                Ok(())
            }
        };
        if window.is_empty() {
            event_loop.exit();
        }
        self.stop_on_error(event_loop, result);
    }

    fn exiting(&mut self, _: &ActiveEventLoop) {
        self.window = None;
        shell::delete_all_messages();
    }
}
