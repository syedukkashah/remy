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

use crate::chrome::Chrome;
use crate::colors::{Name, Palette};
use crate::session::Size;
use crate::settings::{DEFAULT_FONT, DEFAULT_UI_FONT, Settings, Style};

/// Where the cells are, in egui points.
#[derive(Clone, Copy)]
pub struct Layout {
    pub size: Size,
    origin: Pos2,
    cell: Vec2,
    /// Added after each character so that text lines up with whole-pixel cells.
    letter_spacing: f32,
    /// From the top of a cell to its text.
    text_top: f32,
    font_size: f32,
    weight: f32,
    bold_weight: f32,
}

impl Layout {
    pub fn new(ctx: &egui::Context, area: Rect, settings: &Settings) -> Self {
        let (font_settings, padding) = (&settings.font, settings.window.padding);
        let font_size = font_settings.size;
        let scale = ctx.pixels_per_point();
        let font = FontId::monospace(font_size);
        let (width, height) =
            ctx.fonts_mut(|fonts| (fonts.glyph_width(&font, 'M'), fonts.row_height(&font)));
        let wanted = Vec2::new(
            width + font_settings.letter_spacing,
            height * font_settings.line_height,
        );
        let pixels = (wanted * scale).round().max(Vec2::ONE);
        let cell = pixels / scale;
        let count = |space: f32, cell: f32| ((space - 2.0 * padding) / cell).max(1.0) as u16;
        Self {
            size: Size {
                // One column is too narrow for a wide character.
                columns: count(area.width(), cell.x).max(2),
                lines: count(area.height(), cell.y),
                cell_width: pixels.x as u16,
                cell_height: pixels.y as u16,
            },
            origin: ((area.min + Vec2::splat(padding)) * scale).round() / scale,
            cell,
            letter_spacing: cell.x - width,
            text_top: ((cell.y - height) / 2.0 * scale).round() / scale,
            font_size,
            weight: font_settings.weight,
            bold_weight: font_settings.bold_weight,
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
    chrome: &Chrome,
    focused: bool,
) {
    let palette = &chrome.palette;
    let content = term.renderable_content();
    let offset = content.display_offset as i32;
    let default_bg = palette.named(NamedColor::Background, content.colors);
    painter.rect_filled(
        painter.clip_rect(),
        chrome.rounding,
        default_bg.gamma_multiply(chrome.solid),
    );

    let cursor = content.cursor;
    let cursor_color = palette.named(NamedColor::Cursor, content.colors);
    let block_cursor = focused && cursor.shape == CursorShape::Block;

    // Text goes on top of every background, since glyphs can reach out of their cell.
    let mut runs: Vec<Run> = Vec::new();
    let mut fill: Option<(Rect, Color32)> = None;
    for cell in content.display_iter {
        let (line, column) = (cell.point.line.0 + offset, cell.point.column.0);
        let (mut fg, mut bg) = palette.cell(cell.fg, cell.bg, cell.flags, content.colors);
        if content
            .selection
            .is_some_and(|selection| selection.contains(cell.point))
        {
            bg = palette.get(Name::Selection);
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
        let text_min = area.min + Vec2::new(0.0, layout.text_top);
        if run.text_is_lines {
            // Fonts draw these taller than the cell, to join up in looser layouts.
            painter
                .with_clip_rect(area)
                .galley(text_min, galley, run.fg);
        } else {
            painter.galley(text_min, galley, run.fg);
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
    let (family, weight) = if flags.contains(Flags::BOLD) {
        (bold_family(), layout.bold_weight)
    } else {
        (FontFamily::Monospace, layout.weight)
    };
    TextFormat {
        font_id: FontId::new(layout.font_size, family),
        extra_letter_spacing: layout.letter_spacing,
        color,
        coords: VariationCoords::new([(b"wght", weight)]),
        italics: flags.contains(Flags::ITALIC),
        underline: line(flags.intersects(Flags::ALL_UNDERLINES)),
        strikethrough: line(flags.contains(Flags::STRIKEOUT)),
        ..Default::default()
    }
}

/// Shows a message along the bottom edge, over the terminal.
const NOTICE_PADDING: f32 = 8.0;

pub fn draw_notice(painter: &egui::Painter, text: &str, palette: &Palette) {
    let area = painter.clip_rect();
    let (fg, bg) = (palette.get(Name::Foreground), palette.get(Name::Background));
    let width = area.width() - 2.0 * NOTICE_PADDING;
    let galley = painter.layout(text.into(), FontId::monospace(13.0), fg, width);
    let top = area.max.y - galley.size().y - 2.0 * NOTICE_PADDING;
    painter.rect_filled(area.with_min_y(top), 0.0, bg);
    painter.hline(area.x_range(), top, Stroke::new(2.0, fg));
    painter.galley(
        Pos2::new(area.min.x + NOTICE_PADDING, top + NOTICE_PADDING),
        galley,
        fg,
    );
}

/// Fonts either hold every weight in one file or come with a separate bold file. This family
/// starts with the bold file, if there is one.
fn bold_family() -> FontFamily {
    FontFamily::Name("bold".into())
}

/// Uses the fonts in the settings, with other Windows fonts for the characters they lack.
/// egui's own fonts stay as the last resort.
pub fn install_fonts(ctx: &egui::Context, settings: &Settings) -> Result<(), String> {
    let mut fonts = FontDefinitions::default();
    let (font, window) = (&settings.font, &settings.window);
    let mut installed = None;
    // The default fonts need no search, which would read every installed font.
    let mut find = |fonts: &mut FontDefinitions, family: &str, weight: f32| {
        let installed = installed.get_or_insert_with(|| {
            let mut installed = fontdb::Database::new();
            installed.load_system_fonts();
            installed
        });
        let query = fontdb::Query {
            families: &[fontdb::Family::Name(family)],
            weight: fontdb::Weight(weight as u16),
            ..Default::default()
        };
        let mut found = installed
            .query(&query)
            .and_then(|id| {
                installed
                    .with_face_data(id, |data, _| data.to_vec())
                    .zip(installed.face(id))
            })
            .map(|(data, face)| (FontData::from_owned(data), face.index))
            .ok_or_else(|| format!("No font named \"{family}\" is installed."))?;
        found.0.index = found.1;
        let name = format!("{family} {weight}");
        fonts.font_data.insert(name.clone(), Arc::new(found.0));
        Ok::<_, String>(name)
    };
    let (mut regular, mut bold) = (Vec::new(), Vec::new());
    if font.family != DEFAULT_FONT {
        regular.push(find(&mut fonts, &font.family, font.weight)?);
        bold.push(find(&mut fonts, &font.family, font.bold_weight)?);
    }
    let mut ui_font = None;
    if window.style == Style::Modern && window.font != DEFAULT_UI_FONT {
        ui_font = Some(find(&mut fonts, &window.font, 400.0)?);
    }

    let mut add_file = |file: &str| {
        let data = std::fs::read(windows_font(file)).ok()?;
        let data = Arc::new(FontData::from_owned(data));
        fonts.font_data.insert(file.into(), data);
        Some(file.to_owned())
    };
    if window.style == Style::Modern && ui_font.is_none() {
        ui_font = add_file("segoeui.ttf");
    }
    let mut fallbacks: Vec<_> = ["CascadiaMono.ttf", "consola.ttf", "seguisym.ttf"]
        .into_iter()
        .filter_map(add_file)
        .collect();
    if let Some(ui_font) = ui_font {
        let chain = fonts.families.entry(FontFamily::Proportional).or_default();
        chain.insert(0, ui_font);
    }
    fallbacks.extend(
        fonts
            .families
            .remove(&FontFamily::Monospace)
            .unwrap_or_default(),
    );
    regular.extend_from_slice(&fallbacks);
    bold.extend(fallbacks);
    fonts.families.insert(FontFamily::Monospace, regular);
    fonts.families.insert(bold_family(), bold);
    ctx.set_fonts(fonts);
    Ok(())
}

/// The installed fonts whose characters are all equally wide, in order. Takes a while.
pub fn monospace_fonts() -> Vec<String> {
    let mut installed = fontdb::Database::new();
    installed.load_system_fonts();
    let mut names: Vec<_> = installed
        .faces()
        .filter(|face| face.monospaced)
        .filter_map(|face| face.families.first())
        .map(|(name, _)| name.clone())
        .collect();
    names.sort_unstable();
    names.dedup();
    names
}

/// Finds fonts for characters that no installed font in `install_fonts` has.
pub fn add_fallback_fonts(ctx: &egui::Context) {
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
                family: request.family.clone(),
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
            text_top: 0.0,
            font_size: 15.0,
            weight: 400.0,
            bold_weight: 700.0,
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
