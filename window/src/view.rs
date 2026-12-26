//! Draws a terminal's cells, and maps positions in the window back to cells.

use std::path::PathBuf;
use std::sync::Arc;

use alacritty_terminal::event::EventListener;
use alacritty_terminal::grid::Dimensions;
use alacritty_terminal::index::{Column, Point, Side};
use alacritty_terminal::term::cell::Flags;
use alacritty_terminal::term::{Term, viewport_to_point};
use alacritty_terminal::vte::ansi::{CursorShape, NamedColor};
use egui::epaint::text::{FontInsert, FontPriority, InsertFontFamily, VariationCoords};
use egui::text::{LayoutJob, TextFormat};
use egui::{Color32, FontData, FontDefinitions, FontFamily, FontId, Pos2, Rect, Stroke, Vec2};

use crate::colors;
use crate::session::Size;

const FONT: FontId = FontId::new(15.0, FontFamily::Monospace);
const PADDING: f32 = 8.0;

/// Where the cells are, in egui points.
#[derive(Clone, Copy)]
pub struct Layout {
    pub size: Size,
    origin: Pos2,
    cell: Vec2,
    /// Added after each character so that text lines up with whole-pixel cells.
    letter_spacing: f32,
}

impl Layout {
    pub fn new(ctx: &egui::Context, area: Rect) -> Self {
        let scale = ctx.pixels_per_point();
        let (width, height) =
            ctx.fonts_mut(|fonts| (fonts.glyph_width(&FONT, 'M'), fonts.row_height(&FONT)));
        let pixels = Vec2::new((width * scale).round(), (height * scale).round()).max(Vec2::ONE);
        let cell = pixels / scale;
        let count = |space: f32, cell: f32| ((space - 2.0 * PADDING) / cell).max(1.0) as u16;
        Self {
            size: Size {
                // One column is too narrow for a wide character.
                columns: count(area.width(), cell.x).max(2),
                lines: count(area.height(), cell.y),
                cell_width: pixels.x as u16,
                cell_height: pixels.y as u16,
            },
            origin: ((area.min + Vec2::splat(PADDING)) * scale).round() / scale,
            cell,
            letter_spacing: cell.x - width,
        }
    }

    /// The cell nearest to a position, and which half of that cell it is in.
    pub fn cell_at(&self, pos: Pos2, display_offset: usize) -> (Point, Side) {
        let offset = (pos - self.origin) / self.cell;
        let column = offset.x.clamp(0.0, f32::from(self.size.columns) - 0.01);
        let line = offset.y.clamp(0.0, f32::from(self.size.lines) - 0.01);
        let side = if column.fract() < 0.5 {
            Side::Left
        } else {
            Side::Right
        };
        let point = Point::new(line as usize, Column(column as usize));
        (viewport_to_point(display_offset, point), side)
    }

    /// Whole lines in a distance, for scrolling.
    pub fn lines_in(&self, points: f32) -> f32 {
        points / self.cell.y
    }

    fn rect(&self, line: i32, column: usize, columns: usize) -> Rect {
        let min = self.origin + Vec2::new(column as f32, line as f32) * self.cell;
        Rect::from_min_size(min, Vec2::new(columns as f32, 1.0) * self.cell)
    }
}

/// Neighboring characters that are drawn in one go.
struct Run {
    line: i32,
    column: usize,
    next_column: usize,
    text: String,
    /// All box drawing and block characters. Otherwise, none are.
    text_is_lines: bool,
    fg: Color32,
    flags: Flags,
}

/// The flags that change how a character is drawn, apart from its colors.
const STYLE: Flags = Flags::BOLD
    .union(Flags::ITALIC)
    .union(Flags::ALL_UNDERLINES)
    .union(Flags::STRIKEOUT);

pub fn draw<T: EventListener>(
    painter: &egui::Painter,
    layout: &Layout,
    term: &Term<T>,
    focused: bool,
) {
    let content = term.renderable_content();
    let offset = content.display_offset as i32;
    let default_bg = colors::named(NamedColor::Background, content.colors);
    painter.rect_filled(painter.clip_rect(), 0.0, default_bg);

    let cursor = content.cursor;
    let cursor_color = colors::named(NamedColor::Cursor, content.colors);
    let block_cursor = focused && cursor.shape == CursorShape::Block;

    // Text goes on top of every background, since glyphs can reach out of their cell.
    let mut runs: Vec<Run> = Vec::new();
    let mut fill: Option<(Rect, Color32)> = None;
    for cell in content.display_iter {
        let (line, column) = (cell.point.line.0 + offset, cell.point.column.0);
        let (mut fg, mut bg) = colors::cell(cell.fg, cell.bg, cell.flags, content.colors);
        if content
            .selection
            .is_some_and(|selection| selection.contains(cell.point))
        {
            bg = colors::SELECTION;
        }
        let spacer = cell.flags.intersects(Flags::WIDE_CHAR_SPACER);
        let mut at = cell.point;
        if spacer {
            at.column -= 1;
        }
        if block_cursor && at == cursor.point {
            (fg, bg) = (default_bg, cursor_color);
        }

        let rect = layout.rect(line, column, 1);
        match &mut fill {
            Some((area, color)) if *color == bg && area.min.y == rect.min.y => {
                area.max.x = rect.max.x;
            }
            _ => {
                if let Some((area, color)) = fill.replace((rect, bg))
                    && color != default_bg
                {
                    painter.rect_filled(area, 0.0, color);
                }
            }
        }

        if spacer || cell.flags.contains(Flags::LEADING_WIDE_CHAR_SPACER) {
            continue;
        }
        let flags = cell.flags & STYLE;
        // A tab leaves its character in the cell.
        let c = if cell.c.is_control() { ' ' } else { cell.c };
        if c == ' ' && flags.is_empty() {
            continue;
        }
        let lines = matches!(c, '\u{2500}'..='\u{259f}');
        // Other characters may come from a font with other widths, so each gets its own run.
        if (c.is_ascii() || lines)
            && let Some(run) = runs.last_mut()
            && (run.line, run.next_column, run.fg, run.flags) == (line, column, fg, flags)
            && run.text_is_lines == lines
            && (lines || run.text.is_ascii())
        {
            run.text.push(c);
            run.next_column += 1;
            continue;
        }
        let text = std::iter::once(c).chain(cell.zerowidth().into_iter().flatten().copied());
        runs.push(Run {
            line,
            column,
            next_column: column + 1,
            text: text.collect(),
            text_is_lines: lines,
            fg,
            flags,
        });
    }
    if let Some((area, color)) = fill
        && color != default_bg
    {
        painter.rect_filled(area, 0.0, color);
    }

    for run in runs {
        let area = layout.rect(run.line, run.column, run.next_column - run.column);
        let job = LayoutJob::single_section(run.text, text_format(layout, run.fg, run.flags));
        let galley = painter.layout_job(job);
        if run.text_is_lines {
            // Fonts draw these taller than the cell, to join up in looser layouts.
            painter
                .with_clip_rect(area)
                .galley(area.min, galley, run.fg);
        } else {
            painter.galley(area.min, galley, run.fg);
        }
    }

    let line = cursor.point.line.0 + offset;
    if block_cursor || line >= term.screen_lines() as i32 {
        return;
    }
    let wide = term.grid()[cursor.point].flags.contains(Flags::WIDE_CHAR);
    let rect = layout.rect(line, cursor.point.column.0, if wide { 2 } else { 1 });
    let thickness = 2.0;
    match cursor.shape {
        CursorShape::Hidden => {}
        CursorShape::Beam if focused => {
            let bar = Rect::from_min_size(rect.min, Vec2::new(thickness, rect.height()));
            painter.rect_filled(bar, 0.0, cursor_color);
        }
        CursorShape::Underline if focused => {
            let bar = rect.with_min_y(rect.max.y - thickness);
            painter.rect_filled(bar, 0.0, cursor_color);
        }
        _ => {
            let stroke = Stroke::new(1.0, cursor_color);
            painter.rect_stroke(rect, 0.0, stroke, egui::StrokeKind::Inside);
        }
    }
}

fn text_format(layout: &Layout, color: Color32, flags: Flags) -> TextFormat {
    let line = |on: bool| {
        if on {
            Stroke::new(1.0, color)
        } else {
            Stroke::NONE
        }
    };
    let weight = if flags.contains(Flags::BOLD) {
        700.0
    } else {
        400.0
    };
    TextFormat {
        font_id: FONT,
        extra_letter_spacing: layout.letter_spacing,
        color,
        coords: VariationCoords::new([(b"wght", weight)]),
        italics: flags.contains(Flags::ITALIC),
        underline: line(flags.intersects(Flags::ALL_UNDERLINES)),
        strikethrough: line(flags.contains(Flags::STRIKEOUT)),
        ..Default::default()
    }
}

/// Uses Cascadia Mono, with other Windows fonts for the characters it lacks.
/// egui's own fonts stay as the last resort.
pub fn install_fonts(ctx: &egui::Context) {
    let mut fonts = FontDefinitions::default();
    let chain = fonts.families.entry(FontFamily::Monospace).or_default();
    let mut found = 0;
    for file in ["CascadiaMono.ttf", "consola.ttf", "seguisym.ttf"] {
        if let Ok(data) = std::fs::read(windows_font(file)) {
            fonts
                .font_data
                .insert(file.into(), Arc::new(FontData::from_owned(data)));
            chain.insert(found, file.into());
            found += 1;
        }
    }
    ctx.set_fonts(fonts);

    // These are large, so they are read only when a character needs them.
    ctx.add_font_provider(Arc::new(
        |request: &egui::epaint::text::FallbackRequest<'_>| {
            let file = match request.cluster.chars().next()? {
                '\u{1100}'..='\u{11ff}' | '\u{3130}'..='\u{318f}' | '\u{ac00}'..='\u{d7af}' => {
                    "malgun.ttf"
                }
                '\u{2e80}'..='\u{9fff}' | '\u{f900}'..='\u{faff}' | '\u{ff00}'..='\u{ffef}' => {
                    "msyh.ttc"
                }
                _ => return None,
            };
            let data = std::fs::read(windows_font(file)).ok()?;
            let family = InsertFontFamily {
                family: FontFamily::Monospace,
                priority: FontPriority::Lowest,
            };
            Some(FontInsert::new(
                file,
                FontData::from_owned(data),
                vec![family],
            ))
        },
    ));
}

fn windows_font(file: &str) -> PathBuf {
    let windows = std::env::var_os("WINDIR").unwrap_or_else(|| r"C:\Windows".into());
    PathBuf::from(windows).join("Fonts").join(file)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_cells() {
        let layout = Layout {
            size: Size {
                columns: 80,
                lines: 24,
                cell_width: 10,
                cell_height: 20,
            },
            origin: Pos2::new(8.0, 8.0),
            cell: Vec2::new(10.0, 20.0),
            letter_spacing: 0.0,
        };
        let at = |x, y, offset| {
            let (point, side) = layout.cell_at(Pos2::new(x, y), offset);
            (point.line.0, point.column.0, side)
        };
        assert_eq!(at(8.0, 8.0, 0), (0, 0, Side::Left));
        assert_eq!(at(26.0, 30.0, 0), (1, 1, Side::Right));
        assert_eq!(at(26.0, 30.0, 5), (-4, 1, Side::Right));
        assert_eq!(at(-50.0, 9999.0, 0), (23, 0, Side::Left));
        assert_eq!(at(9999.0, 0.0, 0), (0, 79, Side::Right));
    }
}
