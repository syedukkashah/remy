//! The window: its tabs, the panes in them, and which of them gets the input.

use std::collections::BTreeMap;
use std::fmt::Display;
use std::process::Command as Process;
use std::sync::Arc;

use alacritty_terminal::event::Event as TermEvent;
use alacritty_terminal::grid::Scroll;
use egui::{CursorIcon, Pos2, Rect, Sense, Stroke, StrokeKind, ViewportId};
use winit::dpi::LogicalSize;
use winit::event::{ElementState, Ime, KeyEvent, MouseButton, WindowEvent};
use winit::event_loop::{ActiveEventLoop, EventLoopProxy};
use winit::keyboard::{Key, ModifiersState, NamedKey};
use winit::platform::modifier_supplement::KeyEventExtModifierSupplement;
use winit::window::Window;

use crate::colors::Name;
use crate::command_palette::{self, CommandPalette, Outcome};
use crate::keys::{self, Command};
use crate::pane::Pane;
use crate::screen::Screen;
use crate::settings::{self, Settings};
use crate::shell::Kind;
use crate::splits::{self, Axis, PaneId, Placement, Splits};
use crate::tab_bar::{self, Action};
use crate::{Error, TITLE, UserEvent, view};

struct Tab {
    splits: Splits,
    /// The pane that gets the input while this tab is shown.
    active: PaneId,
}

pub struct TabWindow {
    // Dropped first, so the shells close before the window does.
    /// The panes of every tab.
    panes: BTreeMap<PaneId, Pane>,
    /// Empty once the last pane has closed.
    tabs: Vec<Tab>,
    current: usize,
    next_id: PaneId,
    /// Whether to scroll the tab bar to the current tab.
    reveal_tab: bool,
    /// The area below the tab bar.
    area: Rect,
    proxy: EventLoopProxy<UserEvent>,
    screen: Screen,
    egui: egui_winit::State,
    settings: Settings,
    /// Why the settings file can't be used. The last good settings stay.
    settings_error: Option<String>,
    /// Why the last shell didn't start.
    shell_error: Option<String>,
    window: Arc<Window>,
    /// Gets the keys instead of the panes while it is open.
    command_palette: Option<CommandPalette>,
    focused: bool,
    modifiers: ModifiersState,
    pointer: Pos2,
}

impl TabWindow {
    pub fn open(
        event_loop: &ActiveEventLoop,
        proxy: EventLoopProxy<UserEvent>,
    ) -> Result<Self, Error> {
        // Shown after the first redraw, so it doesn't flash white.
        let attributes = Window::default_attributes()
            .with_title(TITLE)
            .with_inner_size(LogicalSize::new(960.0, 600.0))
            .with_visible(false);
        let window = Arc::new(event_loop.create_window(attributes)?);
        window.set_ime_allowed(true);

        let ctx = egui::Context::default();
        // It would zoom only the tabs.
        ctx.options_mut(|options| options.zoom_with_keyboard = false);
        view::add_fallback_fonts(&ctx);
        let settings = Settings::default();
        view::install_fonts(&ctx, &settings.font.family)?;
        let screen = Screen::new(event_loop, window.clone())?;
        let egui = egui_winit::State::new(
            ctx,
            ViewportId::ROOT,
            &window,
            Some(window.scale_factor() as f32),
            None,
            Some(screen.max_texture_side()),
        );

        let mut this = Self {
            panes: BTreeMap::new(),
            tabs: Vec::new(),
            current: 0,
            next_id: 0,
            reveal_tab: false,
            area: Rect::ZERO,
            proxy,
            screen,
            egui,
            settings,
            settings_error: None,
            shell_error: None,
            window,
            command_palette: None,
            focused: true,
            modifiers: ModifiersState::empty(),
            pointer: Pos2::ZERO,
        };
        this.watch_settings();
        this.load_settings();
        this.new_tab();
        this.redraw()?;
        this.window.set_visible(true);
        Ok(this)
    }

    /// Whether the last pane has closed.
    pub fn is_empty(&self) -> bool {
        self.tabs.is_empty()
    }

    fn watch_settings(&self) {
        let path = settings::path();
        // Without a file or a watcher, the window still works with the settings it can read.
        let _ = settings::create(&path);
        if let Some(folder) = path.parent() {
            let proxy = self.proxy.clone();
            let _ = settings::watch(folder, move || {
                let _ = proxy.send_event(UserEvent::SettingsChanged);
            });
        }
    }

    pub fn load_settings(&mut self) {
        let path = settings::path();
        let result = Settings::load(&path).and_then(|settings| {
            if settings.font.family != self.settings.font.family {
                view::install_fonts(self.egui.egui_ctx(), &settings.font.family)?;
            }
            Ok(settings)
        });
        self.settings_error = match result {
            Ok(settings) => {
                self.settings = settings;
                None
            }
            Err(error) => Some(format!("{}: {error}", path.display())),
        };
        self.window.request_redraw();
    }

    pub fn redraw(&mut self) -> Result<(), Error> {
        let pixels = self.window.inner_size();
        let Some(tab) = self.tabs.get(self.current) else {
            return Ok(());
        };
        if pixels.width == 0 || pixels.height == 0 {
            return Ok(()); // Minimized.
        }
        let input = self.egui.take_egui_input(&self.window);
        let ctx = self.egui.egui_ctx().clone();
        let palette = self.settings.palette();
        let titles: Vec<String> = self
            .tabs
            .iter()
            .map(|tab| self.panes[&tab.active].title().to_owned())
            .collect();
        let entries = self.command_palette.as_ref().map(|_| {
            let panes = tab.splits.place(self.area).panes.len();
            command_palette::entries(&self.settings, &titles, self.current, panes)
        });
        let mut action = None;
        let mut outcome = None;
        let mut dragged = None;
        let mut output = ctx.run_ui(input, |ui| {
            let new_action = tab_bar::show(ui, &titles, self.current, self.reveal_tab, &palette);
            action = action.take().or(new_action);

            self.area = ui.available_rect_before_wrap();
            let placement = tab.splits.place(self.area);
            let painter = ui.painter().with_clip_rect(self.area);
            for (id, area) in &placement.panes {
                if let Some(pane) = self.panes.get_mut(id) {
                    pane.draw(&painter, *area, &palette, self.settings.font.size);
                }
                if *id == tab.active && placement.panes.len() > 1 {
                    let stroke = Stroke::new(1.0, palette.get(Name::Foreground));
                    painter.rect_stroke(*area, 0.0, stroke, StrokeKind::Inside);
                }
            }
            for (index, divider) in placement.dividers.iter().enumerate() {
                painter.rect_filled(divider.line, 0.0, palette.get(Name::BrightBlack));
                let icon = match divider.axis {
                    Axis::Horizontal => CursorIcon::ResizeHorizontal,
                    Axis::Vertical => CursorIcon::ResizeVertical,
                };
                let id = ui.scope_id().with(("divider", index));
                let response = ui
                    .interact(divider.grab_area(), id, Sense::drag())
                    .on_hover_and_drag_cursor(icon);
                if response.dragged()
                    && let Some(pos) = response.interact_pointer_pos()
                {
                    dragged = Some((index, divider.ratio_at(pos)));
                }
            }
            if let Some(error) = self.settings_error.as_ref().or(self.shell_error.as_ref()) {
                view::draw_notice(&painter, error, &palette);
            }
            if let (Some(shown), Some(entries)) = (&mut self.command_palette, &entries) {
                let new_outcome = shown.show(ui.ctx(), entries, &palette);
                outcome = outcome.take().or(new_outcome);
            }
        });
        self.reveal_tab = false;
        self.egui
            .handle_platform_output(&self.window, output.platform_output);
        let primitives = ctx.tessellate(output.shapes, output.pixels_per_point);
        self.screen.paint(
            &primitives,
            &mut output.textures_delta,
            output.pixels_per_point,
            self.settings.effects,
            palette.get(Name::Background),
        )?;
        if output
            .viewport_output
            .values()
            .any(|viewport| viewport.repaint_delay.is_zero())
        {
            self.window.request_redraw();
        }
        self.start_shells()?;
        if let Some((divider, ratio)) = dragged {
            self.tabs[self.current].splits.set_ratio(divider, ratio);
            self.window.request_redraw();
        }
        match action {
            Some(Action::Select(index)) => self.show_tab(index),
            Some(Action::Close(index)) => self.close_tab(index),
            Some(Action::New) => self.new_tab(),
            None => {}
        }
        match outcome {
            Some(Outcome::Close) => self.toggle_command_palette(),
            Some(Outcome::Run(command)) => {
                // These are often repeated until the result looks right.
                if !matches!(command, Command::Change(_) | Command::Resize(_)) {
                    self.toggle_command_palette();
                }
                self.run(command);
            }
            None => {}
        }
        Ok(())
    }

    /// Starts the shells that are shown for the first time.
    /// Fails only if the window would be left without any shell.
    fn start_shells(&mut self) -> Result<(), Error> {
        let waiting: Vec<_> = self
            .panes
            .iter()
            .filter_map(|(id, pane)| Some((*id, pane.wants_shell()?)))
            .collect();
        for (id, size) in waiting {
            let Some(pane) = self.panes.get_mut(&id) else {
                continue;
            };
            let (proxy, kind) = (self.proxy.clone(), pane.shown());
            // Sending fails only while the window is closing.
            let on_event = move |event| drop(proxy.send_event(UserEvent::Term(id, kind, event)));
            match pane.start_shell(size, on_event) {
                Ok(()) => self.shell_error = None,
                Err(error) if pane.show_remaining() => {
                    self.shell_error = Some(error.to_string());
                    self.update_active();
                }
                Err(error) if self.panes.len() == 1 => return Err(error),
                Err(error) => {
                    self.shell_error = Some(error.to_string());
                    self.close_pane(id);
                }
            }
            self.window.request_redraw();
        }
        Ok(())
    }

    pub fn on_term_event(&mut self, id: PaneId, kind: Kind, event: TermEvent) {
        // Events of a closed pane can still arrive.
        let Some(pane) = self.panes.get_mut(&id) else {
            return;
        };
        match event {
            TermEvent::Exit => {
                if pane.on_exit(kind) {
                    self.update_active();
                } else {
                    self.close_pane(id);
                }
            }
            TermEvent::Wakeup => {
                let tab = self.tabs.get(self.current);
                if pane.shown() == kind && tab.is_some_and(|tab| tab.splits.contains(id)) {
                    self.window.request_redraw();
                }
            }
            TermEvent::Title(title) => self.set_title(id, kind, Some(title)),
            TermEvent::ResetTitle => self.set_title(id, kind, None),
            TermEvent::ClipboardStore(_, text) => self.egui.set_clipboard_text(text),
            event => pane.answer(kind, event, &self.settings.palette()),
        }
    }

    pub fn on_window_event(&mut self, mut event: WindowEvent) {
        if let WindowEvent::CursorMoved { position, .. } = &mut event {
            *position = self
                .screen
                .unbend(*position, self.settings.effects.curvature);
        }
        // Keys go either to the shell or, through egui, to the command palette.
        if self.command_palette.is_some()
            || !matches!(
                event,
                WindowEvent::KeyboardInput { .. } | WindowEvent::Ime(_)
            )
        {
            let response = self.egui.on_window_event(&self.window, &event);
            // Moving within a pane changes nothing in the tab bar or the dividers.
            let moved_in_pane = match &event {
                WindowEvent::CursorMoved { position, .. } => {
                    let from = self.pointer;
                    self.pointer = self.to_points(position.x, position.y);
                    let placement = self.placement();
                    self.command_palette.is_none()
                        && placement.pane_at(from).is_some()
                        && placement.pane_at(self.pointer).is_some()
                        && !self.egui.egui_ctx().egui_is_using_pointer()
                }
                _ => false,
            };
            if response.repaint && !moved_in_pane {
                self.window.request_redraw();
            }
        }
        match event {
            WindowEvent::Resized(size) if size.width > 0 && size.height > 0 => {
                self.screen.resize(size);
                self.window.request_redraw();
            }
            WindowEvent::ScaleFactorChanged { .. } | WindowEvent::Occluded(false) => {
                self.window.request_redraw();
            }
            WindowEvent::Focused(focused) => {
                self.focused = focused;
                self.update_active();
            }
            WindowEvent::ModifiersChanged(modifiers) => self.modifiers = modifiers.state(),
            WindowEvent::KeyboardInput {
                event,
                is_synthetic: false,
                ..
            } if event.state == ElementState::Pressed => {
                self.on_key(&event);
            }
            WindowEvent::Ime(Ime::Commit(text)) if self.command_palette.is_none() => {
                if let Some(pane) = self.active_pane() {
                    pane.type_text(text);
                }
            }
            WindowEvent::CursorMoved { .. } => {
                let pointer = self.pointer;
                if self
                    .active_pane()
                    .is_some_and(|pane| pane.on_pointer_moved(pointer))
                {
                    self.window.request_redraw();
                }
            }
            WindowEvent::MouseInput { state, button, .. } => self.on_click(button, state),
            WindowEvent::MouseWheel { delta, .. } if self.command_palette.is_none() => {
                let (pointer, scale) = (self.pointer, self.window.scale_factor());
                if let Some(id) = self.placement().pane_at(pointer)
                    && let Some(pane) = self.panes.get_mut(&id)
                {
                    pane.on_wheel(delta, pointer, scale);
                    self.window.request_redraw();
                }
            }
            _ => {}
        }
    }

    fn to_points(&self, x: f64, y: f64) -> Pos2 {
        let scale = self.window.scale_factor();
        Pos2::new((x / scale) as f32, (y / scale) as f32)
    }

    fn on_click(&mut self, button: MouseButton, state: ElementState) {
        if state == ElementState::Released {
            if button == MouseButton::Left
                && let Some(pane) = self.active_pane()
            {
                pane.end_selection();
            }
            return;
        }
        if self.command_palette.is_some() {
            return;
        }
        let Some(id) = self.placement().pane_at(self.pointer) else {
            return;
        };
        self.activate(id);
        match button {
            MouseButton::Left => {
                let pointer = self.pointer;
                if let Some(pane) = self.active_pane() {
                    pane.start_selection(pointer);
                }
            }
            MouseButton::Right => {
                if !self.copy() {
                    self.paste();
                }
            }
            _ => {}
        }
    }

    fn on_key(&mut self, event: &KeyEvent) {
        // With Ctrl+Alt, Windows gives no character for most keys.
        let key = event.key_without_modifiers();
        let command = keys::command(&key, self.modifiers);
        if self.command_palette.is_some() {
            if command == Some(Command::Palette) {
                self.toggle_command_palette();
            }
            return;
        }
        if let Some(command) = command
            && self.run(command)
        {
            return;
        }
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
                    if let Some(pane) = self.active_pane() {
                        pane.scroll(scroll);
                    }
                    return self.window.request_redraw();
                }
            }
            _ => {}
        }
        let modifiers = self.modifiers;
        if let Some(pane) = self.active_pane() {
            pane.on_key(event, modifiers);
            self.window.request_redraw();
        }
    }

    /// False if the command does nothing here, so the shell can have its key.
    fn run(&mut self, command: Command) -> bool {
        let Some(tab) = self.tabs.get_mut(self.current) else {
            return false;
        };
        let active = tab.active;
        match command {
            Command::NewTab => self.new_tab(),
            Command::ClosePane => self.close_pane(active),
            Command::NextTab => self.show_tab((self.current + 1) % self.tabs.len()),
            Command::PreviousTab => {
                self.show_tab((self.current + self.tabs.len() - 1) % self.tabs.len());
            }
            Command::SelectTab(index) => self.show_tab(index),
            Command::Split(axis) => self.split(axis),
            Command::Focus(direction) => {
                let neighbor = self.placement().neighbor(active, direction);
                let Some(neighbor) = neighbor else {
                    return false;
                };
                self.activate(neighbor);
            }
            Command::Resize(direction) => {
                if !tab.splits.nudge(active, direction) {
                    return false;
                }
                self.window.request_redraw();
            }
            Command::SwitchShell => {
                if let Some(pane) = self.active_pane() {
                    pane.switch_shell();
                }
                self.reveal_tab = true;
                self.update_active();
            }
            Command::Palette => self.toggle_command_palette(),
            Command::Change(change) => match settings::change(&settings::path(), change) {
                Ok(()) => self.load_settings(),
                Err(error) => self.show_settings_error(&error),
            },
            Command::OpenSettings => {
                let path = settings::path();
                // Windows has no default program for .toml files.
                let opened = settings::create(&path)
                    .and_then(|()| Process::new("notepad.exe").arg(&path).spawn());
                if let Err(error) = opened {
                    self.show_settings_error(&error);
                }
            }
        }
        true
    }

    fn show_settings_error(&mut self, error: &dyn Display) {
        self.settings_error = Some(format!("{}: {error}", settings::path().display()));
        self.window.request_redraw();
    }

    fn toggle_command_palette(&mut self) {
        if self.command_palette.take().is_none() {
            self.command_palette = Some(CommandPalette::default());
        } else {
            // Or egui would turn it off in the window, where the panes need it too.
            self.egui.set_allow_ime(false);
        }
        self.update_active();
    }

    /// Where the panes of the current tab are.
    fn placement(&self) -> Placement {
        self.tabs
            .get(self.current)
            .map(|tab| tab.splits.place(self.area))
            .unwrap_or_default()
    }

    fn active_pane(&mut self) -> Option<&mut Pane> {
        self.panes.get_mut(&self.tabs.get(self.current)?.active)
    }

    /// Tells the panes and the title bar which pane is active now.
    fn update_active(&mut self) {
        let active = self.tabs.get(self.current).map(|tab| tab.active);
        let has_input = self.focused && self.command_palette.is_none();
        for (id, pane) in &mut self.panes {
            pane.set_focused(has_input && Some(*id) == active);
        }
        if let Some(pane) = active.and_then(|id| self.panes.get(&id)) {
            self.window.set_title(pane.title());
        }
        self.window.request_redraw();
    }

    fn set_title(&mut self, id: PaneId, kind: Kind, title: Option<String>) {
        if let Some(pane) = self.panes.get_mut(&id)
            && pane.set_title(kind, title)
        {
            // The tab may have grown out of view.
            self.reveal_tab |= self.tabs.get(self.current).is_some_and(|t| t.active == id);
            self.update_active();
        }
    }

    fn activate(&mut self, id: PaneId) {
        if let Some(tab) = self.tabs.get_mut(self.current)
            && tab.active != id
        {
            tab.active = id;
            self.update_active();
        }
    }

    fn show_tab(&mut self, index: usize) {
        if index < self.tabs.len() {
            self.current = index;
            self.reveal_tab = true;
            self.update_active();
        }
    }

    fn new_pane(&mut self) -> PaneId {
        let id = self.next_id;
        self.next_id += 1;
        self.panes.insert(id, Pane::new());
        id
    }

    fn new_tab(&mut self) {
        let id = self.new_pane();
        self.tabs.push(Tab {
            splits: Splits::Pane(id),
            active: id,
        });
        self.show_tab(self.tabs.len() - 1);
    }

    fn split(&mut self, axis: Axis) {
        let Some(active) = self.tabs.get(self.current).map(|tab| tab.active) else {
            return;
        };
        let placement = self.placement();
        let area = placement.panes.iter().find(|(id, _)| *id == active);
        if !area.is_some_and(|(_, area)| splits::can_split(area.size(), axis)) {
            return;
        }
        let new = self.new_pane();
        self.tabs[self.current].splits.split(active, axis, new);
        self.activate(new);
    }

    /// Closes a pane, and its tab if it was the only one there.
    fn close_pane(&mut self, id: PaneId) {
        let Some(index) = self.tabs.iter().position(|tab| tab.splits.contains(id)) else {
            return;
        };
        let mut tab = self.tabs.remove(index);
        let before = tab.splits.place(self.area);
        if let Some(splits) = tab.splits.without(id) {
            if tab.active == id {
                tab.active = before.any_neighbor(id).unwrap_or(splits.first());
            }
            tab.splits = splits;
            self.tabs.insert(index, tab);
        } else {
            if index < self.current || self.current == self.tabs.len() {
                self.current = self.current.saturating_sub(1);
            }
            self.reveal_tab = true;
        }
        self.drop_pane(id);
        self.update_active();
    }

    fn close_tab(&mut self, index: usize) {
        let Some(tab) = self.tabs.get(index) else {
            return;
        };
        for (id, _) in tab.splits.place(self.area).panes {
            self.close_pane(id);
        }
    }

    fn drop_pane(&mut self, id: PaneId) {
        if let Some(pane) = self.panes.remove(&id) {
            // Waits for the shell to end, which would freeze the other panes.
            std::thread::spawn(move || drop(pane));
        }
    }

    /// Copies the selection and clears it. False if nothing is selected.
    fn copy(&mut self) -> bool {
        let Some(text) = self.active_pane().and_then(|pane| pane.take_selection()) else {
            return false;
        };
        self.egui.set_clipboard_text(text);
        self.window.request_redraw();
        true
    }

    fn paste(&mut self) {
        if let Some(text) = self.egui.clipboard_text()
            && let Some(pane) = self.active_pane()
        {
            pane.paste(&text);
            self.window.request_redraw();
        }
    }
}
