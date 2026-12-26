//! The title bar that remy draws, so that glass and pictures reach the top of the window.

use egui::{
    Align2, Color32, ColorImage, Context, CursorIcon, Frame, Id, Panel, Pos2, Rect, Sense, Stroke,
    TextureHandle, TextureOptions, Ui, UiBuilder, Vec2,
};
use winit::window::ResizeDirection;

use crate::colors::Name;
use crate::settings::{Buttons, Side, WindowLook};
use crate::tab_bar::{self, Action, TabBar};

/// How solid each pixel of the logo is. See make-icons.py.
const LOGO: &[u8; LOGO_SIDE * LOGO_SIDE] = include_bytes!("../../assets/logo-64.bin");
const LOGO_SIDE: usize = 64;
const LOGO_SIZE: f32 = 22.0;
const BUTTON_WIDTH: f32 = 46.0;
const DOT_SPACING: f32 = 22.0;
const DOT_RADIUS: f32 = 6.5;
/// Always left free next to the tabs, to move the window with.
const FREE_WIDTH: f32 = 48.0;
/// How far from the edge the pointer can resize the window.
const EDGE: f32 = 6.0;

/// `tabs` are None if they are elsewhere.
pub fn show(
    ui: &mut Ui,
    look: &WindowLook,
    tab_bar: &TabBar,
    has_tabs: bool,
    is_maximized: bool,
) -> Option<Action> {
    let chrome = tab_bar.chrome;
    let panel = Panel::top("title bar")
        .frame(Frame::NONE)
        .show_separator_line(false)
        .resizable(false)
        .exact_size(look.title_bar_height);
    let shown = panel.show(ui, |ui| {
        let area = ui.max_rect();
        let color = chrome.palette.get(Name::TitleBar);
        let painter = ui.painter().clone();
        painter.rect_filled(area, 0.0, color.gamma_multiply(look.title_bar_opacity));
        if !chrome.modern {
            let stroke = (1.0, chrome.palette.get(Name::BrightBlack));
            painter.hline(area.x_range(), area.max.y - 0.5, stroke);
        }
        let mut action = tab_bar::move_window(ui, area);

        let (mut left, mut right) = (area.min.x, area.max.x);
        let width = match look.buttons {
            Buttons::Windows => 3.0 * BUTTON_WIDTH,
            Buttons::Dots => 3.0 * DOT_SPACING + 12.0,
            Buttons::Hidden => 0.0,
        };
        let buttons = match look.buttons_side {
            Side::Left => {
                left += width;
                area.with_max_x(left)
            }
            Side::Right => {
                right -= width;
                area.with_min_x(right)
            }
        };
        action = window_buttons(ui, buttons, look, tab_bar, is_maximized).or(action);

        left += 10.0;
        if look.logo {
            let center = Pos2::new(left + LOGO_SIZE / 2.0, area.center().y);
            let place = Rect::from_center_size(center, Vec2::splat(LOGO_SIZE));
            let uv = Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0));
            let tint = if chrome.modern {
                Name::Accent
            } else {
                Name::Foreground
            };
            painter.image(logo(ui.ctx()).id(), place, uv, chrome.palette.get(tint));
            left += LOGO_SIZE + 10.0;
        }
        if has_tabs {
            let top = area.center().y - tab_bar::HEIGHT / 2.0;
            let place = Rect::from_min_max(
                Pos2::new(left, top),
                Pos2::new((right - FREE_WIDTH).max(left), top + tab_bar::HEIGHT),
            );
            let tabs = ui.scope_builder(UiBuilder::new().max_rect(place), |ui| {
                tab_bar.tabs(ui, false)
            });
            action = tabs.inner.or(action);
        } else {
            let title = &tab_bar.titles[tab_bar.current];
            painter
                .with_clip_rect(Rect::from_x_y_ranges(left..=right, area.y_range()))
                .text(
                    area.center(),
                    Align2::CENTER_CENTER,
                    look.title.replace("{title}", title),
                    chrome.font(13.0),
                    chrome.quiet(),
                );
        }
        action
    });
    shown.inner
}

fn logo(ctx: &Context) -> TextureHandle {
    let id = Id::unique("logo");
    if let Some(texture) = ctx.data(|data| data.get_temp(id)) {
        return texture;
    }
    let pixels = LOGO.iter().map(|alpha| Color32::from_white_alpha(*alpha));
    let image = ColorImage::new([LOGO_SIDE; 2], pixels.collect());
    let texture = ctx.load_texture("logo", image, TextureOptions::LINEAR);
    ctx.data_mut(|data| data.insert_temp(id, texture.clone()));
    texture
}

fn window_buttons(
    ui: &Ui,
    area: Rect,
    look: &WindowLook,
    tab_bar: &TabBar,
    is_maximized: bool,
) -> Option<Action> {
    let dots = match look.buttons {
        Buttons::Hidden => return None,
        Buttons::Windows => false,
        Buttons::Dots => true,
    };
    let mut kinds = [Action::Minimize, Action::Maximize, Action::Exit];
    // Closing is always next to the edge.
    if look.buttons_side == Side::Left {
        kinds.reverse();
    }
    let palette = &tab_bar.chrome.palette;
    let painter = ui.painter();
    let width = if dots { DOT_SPACING } else { BUTTON_WIDTH };
    let start = area.center().x - 1.5 * width;
    let mut action = None;
    for (index, kind) in kinds.into_iter().enumerate() {
        let min = Pos2::new(start + index as f32 * width, area.min.y);
        let place = Rect::from_min_size(min, Vec2::new(width, area.height()));
        let id = ui.scope_id().with(("window button", index));
        let response = ui.interact(place, id, Sense::click());
        let is_hovered = response.hovered();
        let center = place.center();
        if dots {
            let color = match kind {
                Action::Minimize => Name::Yellow,
                Action::Maximize => Name::Green,
                _ => Name::Red,
            };
            painter.circle_filled(center, DOT_RADIUS, palette.get(color));
        } else if is_hovered {
            let color = match kind {
                Action::Exit => Color32::from_rgb(196, 43, 28),
                _ => palette.tint(0.12),
            };
            painter.rect_filled(place, 0.0, color);
        }
        // Dots show their signs only when needed.
        if !dots || is_hovered {
            let (reach, color) = if dots {
                (2.5, Color32::from_black_alpha(170))
            } else if is_hovered && matches!(kind, Action::Exit) {
                (5.0, Color32::WHITE)
            } else {
                (5.0, palette.get(Name::Foreground))
            };
            let stroke = Stroke::new(1.0, color);
            let sign = Rect::from_center_size(center, Vec2::splat(2.0 * reach));
            match kind {
                Action::Minimize => {
                    painter.hline(sign.x_range(), center.y, stroke);
                }
                Action::Maximize if is_maximized => {
                    let front = sign
                        .with_min_y(sign.min.y + 2.0)
                        .with_max_x(sign.max.x - 2.0);
                    painter.rect_stroke(front, 1.0, stroke, egui::StrokeKind::Middle);
                    painter.hline(sign.min.x + 2.0..=sign.max.x, sign.min.y, stroke);
                    painter.vline(sign.max.x, sign.min.y..=sign.max.y - 2.0, stroke);
                }
                Action::Maximize => {
                    painter.rect_stroke(sign, 1.0, stroke, egui::StrokeKind::Middle);
                }
                _ => {
                    painter.line_segment([sign.left_top(), sign.right_bottom()], stroke);
                    painter.line_segment([sign.right_top(), sign.left_bottom()], stroke);
                }
            }
        }
        if response.clicked() {
            action = Some(kind);
        }
    }
    action
}

/// Which way dragging from `pointer` resizes a window without a system title bar.
pub fn edge_at(pointer: Pos2, size: Vec2) -> Option<ResizeDirection> {
    use ResizeDirection::*;
    let near = |position: f32, length: f32| match position {
        position if position < EDGE => -1,
        position if position >= length - EDGE => 1,
        _ => 0,
    };
    Some(match (near(pointer.x, size.x), near(pointer.y, size.y)) {
        (0, 0) => return None,
        (0, -1) => North,
        (0, _) => South,
        (-1, 0) => West,
        (_, 0) => East,
        (-1, -1) => NorthWest,
        (_, -1) => NorthEast,
        (-1, _) => SouthWest,
        _ => SouthEast,
    })
}

pub fn edge_cursor(edge: ResizeDirection) -> CursorIcon {
    use ResizeDirection::*;
    match edge {
        North | South => CursorIcon::ResizeVertical,
        East | West => CursorIcon::ResizeHorizontal,
        NorthWest | SouthEast => CursorIcon::ResizeNwSe,
        NorthEast | SouthWest => CursorIcon::ResizeNeSw,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_the_edges() {
        let at = |x, y| edge_at(Pos2::new(x, y), Vec2::new(300.0, 200.0));
        assert_eq!(at(150.0, 100.0), None);
        assert_eq!(at(150.0, 0.0), Some(ResizeDirection::North));
        assert_eq!(at(1.0, 100.0), Some(ResizeDirection::West));
        assert_eq!(at(299.0, 199.0), Some(ResizeDirection::SouthEast));
        assert_eq!(at(0.0, 199.0), Some(ResizeDirection::SouthWest));
    }
}
