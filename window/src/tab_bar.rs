//! The row of tabs at the top of the window.

use egui::scroll_area::ScrollBarVisibility;
use egui::text::{LayoutJob, TextFormat, TextWrapping};
use egui::{Align, Align2, FontId, Frame, Panel, Rect, ScrollArea, Sense, Ui, Vec2};

use crate::colors::{Name, Palette};

const HEIGHT: f32 = 28.0;
const FONT_SIZE: f32 = 13.0;
const PADDING: f32 = 10.0;
const BUTTON_WIDTH: f32 = 24.0;
const MAX_TEXT_WIDTH: f32 = 200.0;

pub enum Action {
    Select(usize),
    Close(usize),
    New,
}

/// `reveal` scrolls to the current tab, for when there are too many to fit.
pub fn show(
    ui: &mut Ui,
    titles: &[String],
    current: usize,
    reveal: bool,
    palette: &Palette,
) -> Option<Action> {
    let mut action = None;
    let frame = Frame::NONE.fill(palette.get(Name::Background));
    let panel = Panel::top("tabs").frame(frame).show_separator_line(false);
    panel.exact_size(HEIGHT).show(ui, |ui| {
        ui.style_mut().always_scroll_the_only_direction = true;
        let scroll = ScrollArea::horizontal();
        let scroll = scroll.scroll_bar_visibility(ScrollBarVisibility::AlwaysHidden);
        scroll.show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing = Vec2::ZERO;
                for (index, title) in titles.iter().enumerate() {
                    let text = format!("{} {title}", index + 1);
                    let is_current = index == current;
                    let (rect, new_action) = tab(ui, text, is_current, palette);
                    if is_current && reveal {
                        ui.scroll_to_rect(rect, None);
                    }
                    action = action
                        .take()
                        .or(new_action.map(|new_action| new_action(index)));
                }
                let size = Vec2::new(BUTTON_WIDTH + PADDING, HEIGHT);
                let (rect, response) = ui.allocate_exact_size(size, Sense::click());
                button(ui, rect, "+", response.hovered(), palette, Name::Foreground);
                if response.clicked() {
                    action = Some(Action::New);
                }
            });
        });
        let line = ui.max_rect();
        let stroke = (1.0, palette.get(Name::BrightBlack));
        ui.painter().hline(line.x_range(), line.max.y - 0.5, stroke);
    });
    action
}

type NewAction = fn(usize) -> Action;

fn tab(
    ui: &mut Ui,
    text: String,
    is_current: bool,
    palette: &Palette,
) -> (Rect, Option<NewAction>) {
    // The current tab is in reverse video.
    let fg = if is_current {
        Name::Background
    } else {
        Name::Foreground
    };
    let font = FontId::monospace(FONT_SIZE);
    let mut job = LayoutJob::single_section(text, TextFormat::simple(font, palette.get(fg)));
    job.wrap = TextWrapping::truncate_at_width(MAX_TEXT_WIDTH);
    let galley = ui.painter().layout_job(job);

    let size = Vec2::new(PADDING + galley.size().x + BUTTON_WIDTH, HEIGHT);
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    let close_area = rect.with_min_x(rect.max.x - BUTTON_WIDTH);
    let close = ui.interact(close_area, response.id.with("close"), Sense::click());

    if is_current {
        let bg = palette.get(Name::Foreground);
        ui.painter().rect_filled(rect, 0.0, bg);
    } else if response.hovered() {
        let bg = palette.get(Name::Selection);
        ui.painter().rect_filled(rect, 0.0, bg);
    }
    let left = rect.left_center() + Vec2::new(PADDING, 0.0);
    let text_area = Align2([Align::Min, Align::Center]).anchor_size(left, galley.size());
    ui.painter().galley(text_area.min, galley, palette.get(fg));
    button(ui, close_area, "×", close.hovered(), palette, fg);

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
fn button(ui: &Ui, area: Rect, sign: &str, hovered: bool, palette: &Palette, color: Name) {
    let font = FontId::monospace(if hovered { 19.0 } else { 14.0 });
    let color = palette.get(color);
    ui.painter()
        .text(area.center(), Align2::CENTER_CENTER, sign, font, color);
}
