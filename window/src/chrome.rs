//! How everything around the text looks: the tabs, the panes' borders and the command palette.

use egui::{Color32, FontFamily, FontId, Painter, Rect, Shape, Stroke, StrokeKind, TextureId};

use crate::colors::{Name, Palette};
use crate::settings::{Material, Settings, Style};

pub struct Chrome {
    pub palette: Palette,
    pub modern: bool,
    /// Whether something other than the background color is behind the text.
    pub see_through: bool,
    /// How solid the background of the panes is.
    pub solid: f32,
    pub rounding: f32,
    /// Between panes, and around them.
    pub gap: f32,
    frost: Option<TextureId>,
}

impl Chrome {
    /// `frost` is from `Screen::frost`.
    pub fn new(settings: &Settings, frost: Option<TextureId>) -> Self {
        let modern = settings.window.style == Style::Modern;
        let has_picture = !settings.background.image.is_empty();
        let has_glass = settings.glass.material != Material::None;
        let only_modern = |value| if modern { value } else { 0.0 };
        Self {
            palette: settings.palette(),
            modern,
            see_through: has_picture || has_glass,
            solid: if has_picture {
                1.0 - settings.background.opacity
            } else if has_glass {
                settings.glass.opacity
            } else {
                1.0
            },
            rounding: only_modern(settings.window.rounding),
            gap: only_modern(settings.window.gap),
            frost: frost.filter(|_| modern && settings.glass.frost),
        }
    }

    pub fn font(&self, size: f32) -> FontId {
        let family = if self.modern {
            FontFamily::Proportional
        } else {
            FontFamily::Monospace
        };
        FontId::new(size, family)
    }

    /// For text that matters less.
    pub fn quiet(&self) -> Color32 {
        if self.modern {
            self.palette.tint(0.6)
        } else {
            self.palette.get(Name::BrightBlack)
        }
    }

    /// Something small that floats over the background, such as a tab.
    pub fn draw_chip(&self, painter: &Painter, area: Rect, is_active: bool, is_hovered: bool) {
        if self.see_through {
            let base = self.palette.get(Name::Background).gamma_multiply(0.7);
            painter.rect_filled(area, self.rounding, base);
        }
        let tint = match (is_active, is_hovered) {
            (true, _) => 0.13,
            (false, true) => 0.07,
            (false, false) => return,
        };
        painter.rect_filled(area, self.rounding, self.palette.tint(tint));
    }

    pub fn draw_pane_border(&self, painter: &Painter, area: Rect, is_active: bool, alone: bool) {
        let stroke = if !self.modern {
            if alone || !is_active {
                return;
            }
            Stroke::new(1.0, self.palette.get(Name::Foreground))
        } else if is_active && !alone {
            Stroke::new(1.5, self.palette.get(Name::Accent))
        } else if alone && !self.see_through {
            return;
        } else {
            Stroke::new(1.0, self.palette.tint(0.14))
        };
        painter.rect_stroke(area, self.rounding, stroke, StrokeKind::Inside);
    }

    /// The background of the command palette.
    pub fn popup(&self, area: Rect, window: Rect) -> Shape {
        let background = self.palette.get(Name::Background);
        if !self.modern {
            let stroke = Stroke::new(1.0, self.palette.get(Name::Foreground));
            return Shape::Vec(vec![
                Shape::rect_filled(area, 0.0, background),
                Shape::rect_stroke(area, 0.0, stroke, StrokeKind::Inside),
            ]);
        }
        let mut shapes = Vec::new();
        let mut fill = background;
        if let Some(frost) = self.frost {
            let uv = Rect::from_min_max(
                ((area.min - window.min) / window.size()).to_pos2(),
                ((area.max - window.min) / window.size()).to_pos2(),
            );
            let glass = egui::epaint::RectShape::filled(area, self.rounding, Color32::WHITE);
            shapes.push(glass.with_texture(frost, uv).into());
            fill = background.gamma_multiply(0.66);
        }
        let stroke = Stroke::new(1.0, self.palette.tint(0.18));
        shapes.extend([
            Shape::rect_filled(area, self.rounding, fill),
            Shape::rect_filled(area, self.rounding, self.palette.tint(0.04)),
            Shape::rect_stroke(area, self.rounding, stroke, StrokeKind::Inside),
        ]);
        Shape::Vec(shapes)
    }
}
