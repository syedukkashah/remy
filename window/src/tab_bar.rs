//! The tabs, in a row along the top or the bottom of the window, or in a list at its side.

use egui::scroll_area::ScrollBarVisibility;
use egui::text::{LayoutJob, TextFormat, TextWrapping};
use egui::{Align, Align2, Color32, Frame, Panel, Rect, ScrollArea, Sense, Ui, Vec2};

use crate::chrome::Chrome;
use crate::colors::Name;
use crate::settings::Tabs;

/// Of a row of tabs.
pub const HEIGHT: f32 = 28.0;
const FONT_SIZE: f32 = 13.0;
const PADDING: f32 = 10.0;
const BUTTON_WIDTH: f32 = 24.0;
const MAX_TEXT_WIDTH: f32 = 200.0;
const SIDE_WIDTH: f32 = 190.0;

pub enum Action {
    Select(usize),
    Close(usize),
    New,
    /// The rest are about the window.
    Drag,
    Menu,
    Minimize,
    Maximize,
    Exit,
}

pub struct TabBar<'a> {
    pub titles: &'a [String],
    pub current: usize,
    /// Scrolls to the current tab, for when there are too many to fit.
    pub reveal: bool,
    pub chrome: &'a Chrome,
}

impl TabBar<'_> {
    /// Shows the tabs in a panel of their own. `moves_window` is for windows without a title bar.
    pub fn show(&self, ui: &mut Ui, place: Tabs, moves_window: bool) -> Option<Action> {
        let chrome = self.chrome;
        let margin = if chrome.modern { 6.0 } else { 0.0 };
        let (panel, size) = match place {
            Tabs::Hidden => return None,
            Tabs::Top => (Panel::top("tabs"), HEIGHT),
            Tabs::Bottom => (Panel::bottom("tabs"), HEIGHT),
            Tabs::Side => (Panel::left("side tabs"), SIDE_WIDTH),
        };
        let panel = panel
            .frame(Frame::NONE.inner_margin(margin))
            .show_separator_line(false)
            .resizable(false)
            .exact_size(size + 2.0 * margin);
        let shown = panel.show(ui, |ui| {
            let moved = moves_window.then(|| move_window(ui, ui.max_rect()));
            let action = self.tabs(ui, place == Tabs::Side);
            if !chrome.modern {
                let area = ui.max_rect();
                let stroke = (1.0, chrome.palette.get(Name::BrightBlack));
                let painter = ui.painter();
                match place {
                    Tabs::Side => painter.vline(area.max.x - 0.5, area.y_range(), stroke),
                    Tabs::Bottom => painter.hline(area.x_range(), area.min.y + 0.5, stroke),
                    _ => painter.hline(area.x_range(), area.max.y - 0.5, stroke),
                };
            }
            action.or(moved.flatten())
        });
        shown.inner
    }

    /// Only the tabs, in a row or in a list.
    pub fn tabs(&self, ui: &mut Ui, is_list: bool) -> Option<Action> {
        let chrome = self.chrome;
        let mut action = None;
        ui.style_mut().always_scroll_the_only_direction = true;
        let scroll = if is_list {
            ScrollArea::vertical()
        } else {
            ScrollArea::horizontal()
        };
        let scroll = scroll.scroll_bar_visibility(ScrollBarVisibility::AlwaysHidden);
        let contents = |ui: &mut Ui| {
            ui.spacing_mut().item_spacing = Vec2::splat(if chrome.modern { 4.0 } else { 0.0 });
            let width = is_list.then_some(SIDE_WIDTH);
            for (index, title) in self.titles.iter().enumerate() {
                let text = format!("{} {title}", index + 1);
                let is_current = index == self.current;
                let (rect, new_action) = tab(ui, text, is_current, width, chrome);
                if is_current && self.reveal {
                    ui.scroll_to_rect(rect, None);
                }
                action = action
                    .take()
                    .or(new_action.map(|new_action| new_action(index)));
            }
            let size = Vec2::new(BUTTON_WIDTH + PADDING, HEIGHT);
            let (rect, response) = ui.allocate_exact_size(size, Sense::click());
            if chrome.modern {
                chrome.draw_chip(ui.painter(), rect, false, response.hovered());
            }
            let color = chrome.palette.get(Name::Foreground);
            button(ui, rect, "+", response.hovered(), chrome, color);
            if response.clicked() {
                action = Some(Action::New);
            }
        };
        scroll.show(ui, |ui| {
            if is_list {
                ui.vertical(contents);
            } else {
                ui.horizontal(contents);
            }
        });
        action
    }
}

/// Makes `area` work like a title bar, except where something is added on top of it later.
pub fn move_window(ui: &Ui, area: Rect) -> Option<Action> {
    let id = ui.scope_id().with("move window");
    let response = ui.interact(area, id, Sense::click_and_drag());
    if response.double_clicked() {
        Some(Action::Maximize)
    } else if response.secondary_clicked() {
        Some(Action::Menu)
    } else {
        response.drag_started().then_some(Action::Drag)
    }
}

type NewAction = fn(usize) -> Action;

/// As wide as its text, unless there is a `width`.
fn tab(
    ui: &mut Ui,
    text: String,
    is_current: bool,
    width: Option<f32>,
    chrome: &Chrome,
) -> (Rect, Option<NewAction>) {
    let palette = &chrome.palette;
    // In the retro style, the current tab is in reverse video.
    let fg = match (chrome.modern, is_current) {
        (false, true) => palette.get(Name::Background),
        (true, false) => chrome.quiet(),
        _ => palette.get(Name::Foreground),
    };
    let format = TextFormat::simple(chrome.font(FONT_SIZE), fg);
    let mut job = LayoutJob::single_section(text, format);
    let max_width = width.map_or(MAX_TEXT_WIDTH, |width| width - PADDING - BUTTON_WIDTH);
    job.wrap = TextWrapping::truncate_at_width(max_width);
    let galley = ui.painter().layout_job(job);

    let width = width.unwrap_or(PADDING + galley.size().x + BUTTON_WIDTH);
    let (rect, response) = ui.allocate_exact_size(Vec2::new(width, HEIGHT), Sense::click());
    let close_area = rect.with_min_x(rect.max.x - BUTTON_WIDTH);
    let close = ui.interact(close_area, response.id.with("close"), Sense::click());

    let painter = ui.painter();
    let is_hovered = response.hovered() || close.hovered();
    if chrome.modern {
        chrome.draw_chip(painter, rect, is_current, is_hovered);
    } else if is_current {
        painter.rect_filled(rect, 0.0, palette.get(Name::Foreground));
    } else if is_hovered {
        painter.rect_filled(rect, 0.0, palette.get(Name::Selection));
    }
    let left = rect.left_center() + Vec2::new(PADDING, 0.0);
    let text_area = Align2([Align::Min, Align::Center]).anchor_size(left, galley.size());
    painter.galley(text_area.min, galley, fg);
    if !chrome.modern || is_current || is_hovered {
        button(ui, close_area, "×", close.hovered(), chrome, fg);
    }

    let action: Option<NewAction> = if close.clicked() || response.middle_clicked() {
        Some(Action::Close)
    } else if response.clicked() {
        Some(Action::Select)
    } else {
        None
    };
    (rect, action)
}

/// A sign that grows while the pointer is on it.
fn button(ui: &Ui, area: Rect, sign: &str, hovered: bool, chrome: &Chrome, color: Color32) {
    let font = chrome.font(if hovered { 19.0 } else { 14.0 });
    ui.painter()
        .text(area.center(), Align2::CENTER_CENTER, sign, font, color);
}
