//! The command palette: a list of what the window can do, searched by typing.

use std::ops::RangeInclusive;

use egui::text::{LayoutJob, TextFormat, TextWrapping};
use egui::{
    Align, Align2, Color32, Context, Frame, Id, Key, Modal, Modifiers, Pos2, Response, RichText,
    ScrollArea, Sense, Shape, Stroke, TextEdit, Ui, Vec2,
};

use crate::chrome::Chrome;
use crate::colors::{Name, Theme};
use crate::keys::{self, Command};
use crate::settings::{
    Buttons, Change, CursorStyle, FONT_SIZE_RANGE, Fit, GAP_RANGE, LETTER_SPACING_RANGE,
    LINE_HEIGHT_RANGE, Material, PADDING_RANGE, PART_RANGE, Settings, Side, Style, Tabs, TitleBar,
};
use crate::splits::{Axis, Direction};
use crate::wallpaper;

const FONT_SIZE: f32 = 14.0;
const PADDING: f32 = 10.0;
const ROW_HEIGHT: f32 = 24.0;
const MAX_ROWS: f32 = 12.0;
const MAX_WIDTH: f32 = 560.0;
/// Just below the tabs.
const TOP: f32 = 40.0;

pub struct Entry {
    label: String,
    /// The shortcut of the command, or the value of the setting that it changes.
    detail: String,
    command: Command,
}

pub enum Outcome {
    Close,
    Run(Command),
}

#[derive(Default)]
pub struct CommandPalette {
    query: String,
    /// Counts only the entries that match the query.
    selected: usize,
}

/// What can be done now. `titles` are those of the tabs, and `panes` counts the current tab's.
/// `fonts` are the ones to choose from.
pub fn entries(
    settings: &Settings,
    titles: &[String],
    current_tab: usize,
    panes: usize,
    fonts: &[String],
) -> Vec<Entry> {
    let mut commands = vec![
        (
            "Switch between remy and PowerShell".into(),
            Command::SwitchShell,
        ),
        ("New tab".into(), Command::NewTab),
        (
            "Split side by side".into(),
            Command::Split(Axis::Horizontal),
        ),
        (
            "Split top and bottom".into(),
            Command::Split(Axis::Vertical),
        ),
        ("Close pane".into(), Command::ClosePane),
    ];
    if titles.len() > 1 {
        commands.push(("Next tab".into(), Command::NextTab));
        commands.push(("Previous tab".into(), Command::PreviousTab));
    }
    for (index, title) in titles.iter().enumerate() {
        if index != current_tab {
            let label = format!("Go to tab {}: {title}", index + 1);
            commands.push((label, Command::SelectTab(index)));
        }
    }
    if panes > 1 {
        let directions = [
            ("left", Direction::Left),
            ("right", Direction::Right),
            ("up", Direction::Up),
            ("down", Direction::Down),
        ];
        for (name, direction) in directions {
            commands.push((format!("Go to pane: {name}"), Command::Focus(direction)));
        }
        for (name, direction) in directions {
            commands.push((format!("Resize pane: {name}"), Command::Resize(direction)));
        }
    }
    let mut entries: Vec<_> = commands
        .into_iter()
        .map(|(label, command)| Entry {
            label,
            detail: keys::shortcut(&command).unwrap_or_default(),
            command,
        })
        .collect();

    add_looks(&mut entries);
    let mut choose = |label: String, change: Change, is_current: bool| {
        entries.push(Entry {
            label,
            detail: if is_current { "on" } else { "" }.into(),
            command: Command::Change(change),
        });
    };
    for theme in Theme::ALL {
        let change = Change::text("", "theme", theme.name());
        let label = format!("Theme: {}", theme.name());
        choose(label, change, theme == settings.theme);
    }
    let window = &settings.window;
    for style in Style::ALL {
        let change = Change::text("window", "style", style.name());
        let label = format!("Style: {}", style.name());
        choose(label, change, *style == window.style);
    }
    for tabs in Tabs::ALL {
        let change = Change::text("window", "tabs", tabs.name());
        let label = format!("Tabs: {}", tabs.name());
        choose(label, change, *tabs == window.tabs);
    }
    for title_bar in TitleBar::ALL {
        let change = Change::text("window", "title_bar", title_bar.name());
        let label = format!("Title bar: {}", title_bar.name());
        choose(label, change, *title_bar == window.title_bar);
    }
    if window.title_bar == TitleBar::Merged {
        for buttons in Buttons::ALL {
            let change = Change::text("window", "buttons", buttons.name());
            let label = format!("Window buttons: {}", buttons.name());
            choose(label, change, *buttons == window.buttons);
        }
        for side in Side::ALL {
            let change = Change::text("window", "buttons_side", side.name());
            let label = format!("Window buttons on the {}", side.name());
            choose(label, change, *side == window.buttons_side);
        }
    }
    for shape in CursorStyle::ALL {
        let change = Change::text("cursor", "shape", shape.name());
        let label = format!("Cursor: {}", shape.name());
        choose(label, change, *shape == settings.cursor.shape);
    }
    for material in Material::ALL {
        let change = Change::text("glass", "material", material.name());
        let label = format!("Glass: {}", material.name());
        choose(label, change, *material == settings.glass.material);
    }
    let background = &settings.background;
    let own_pictures = wallpaper::list();
    for (label, image) in [("none", ""), ("desktop", wallpaper::DESKTOP)]
        .into_iter()
        .chain(own_pictures.iter().map(|name| (&**name, &**name)))
    {
        let change = Change::text("background", "image", image);
        let label = format!("Wallpaper: {label}");
        choose(label, change, image == background.image);
    }
    if !background.image.is_empty() {
        for fit in Fit::ALL {
            let change = Change::text("background", "fit", fit.name());
            let label = format!("Wallpaper fit: {}", fit.name());
            choose(label, change, *fit == background.fit);
        }
    }
    for font in fonts {
        let change = Change::text("font", "family", font);
        choose(
            format!("Font: {font}"),
            change,
            *font == settings.font.family,
        );
    }
    entries.push(Entry {
        label: "Wallpaper: choose a picture...".into(),
        detail: String::new(),
        command: Command::ChooseWallpaper,
    });

    let percent = |value: f32| format!("{:.0}%", value * 100.0);
    let plain = |value: f32| value.to_string();
    let effects = settings.effects;
    let font = &settings.font;
    type Step = (
        [&'static str; 2],
        (&'static str, &'static str),
        f32,
        f32,
        RangeInclusive<f32>,
        fn(f32) -> String,
    );
    let steps: [Step; 12] = [
        (
            ["More glow", "Less glow"],
            ("effects", "glow"),
            effects.glow,
            0.1,
            PART_RANGE,
            percent,
        ),
        (
            ["More scanlines", "Less scanlines"],
            ("effects", "scanlines"),
            effects.scanlines,
            0.1,
            PART_RANGE,
            percent,
        ),
        (
            ["More curvature", "Less curvature"],
            ("effects", "curvature"),
            effects.curvature,
            0.1,
            PART_RANGE,
            percent,
        ),
        (
            ["Wallpaper: show more", "Wallpaper: show less"],
            ("background", "opacity"),
            background.opacity,
            0.1,
            PART_RANGE,
            percent,
        ),
        (
            ["Wallpaper: more blur", "Wallpaper: less blur"],
            ("background", "blur"),
            background.blur,
            0.1,
            PART_RANGE,
            percent,
        ),
        (
            ["Glass: more solid", "Glass: more see-through"],
            ("glass", "opacity"),
            settings.glass.opacity,
            0.1,
            PART_RANGE,
            percent,
        ),
        (
            ["Larger text", "Smaller text"],
            ("font", "size"),
            font.size,
            1.0,
            FONT_SIZE_RANGE,
            plain,
        ),
        (
            ["More line height", "Less line height"],
            ("font", "line_height"),
            font.line_height,
            0.1,
            LINE_HEIGHT_RANGE,
            percent,
        ),
        (
            ["More letter spacing", "Less letter spacing"],
            ("font", "letter_spacing"),
            font.letter_spacing,
            0.5,
            LETTER_SPACING_RANGE,
            plain,
        ),
        (
            ["Title bar: more solid", "Title bar: more see-through"],
            ("window", "title_bar_opacity"),
            window.title_bar_opacity,
            0.1,
            PART_RANGE,
            percent,
        ),
        (
            ["More padding", "Less padding"],
            ("window", "padding"),
            window.padding,
            4.0,
            PADDING_RANGE,
            plain,
        ),
        (
            ["More space between panes", "Less space between panes"],
            ("window", "gap"),
            window.gap,
            2.0,
            GAP_RANGE,
            plain,
        ),
    ];
    for (labels, (table, key), value, step, range, show) in steps {
        for (label, direction) in labels.into_iter().zip([1.0, -1.0]) {
            // Rounded, so the steps don't add up to values like 0.70000005.
            let new = ((value + direction * step) * 100.0).round() / 100.0;
            let new = new.clamp(*range.start(), *range.end());
            entries.push(Entry {
                label: label.into(),
                detail: show(value),
                command: Command::Change(Change::number(table, key, new)),
            });
        }
    }
    entries.push(Entry {
        label: "Open the settings file".into(),
        detail: String::new(),
        command: Command::OpenSettings,
    });
    entries
}

/// Several settings at once, for a different look in one go.
fn add_looks(entries: &mut Vec<Entry>) {
    let look = |style: &str, theme: Theme, material: Material, image: &str| {
        let title_bar = if style == "retro" {
            TitleBar::System
        } else {
            TitleBar::Merged
        };
        Change::text("window", "style", style)
            .and(Change::text("window", "title_bar", title_bar.name()))
            .and(Change::text("", "theme", theme.name()))
            .and(Change::text("glass", "material", material.name()))
            .and(Change::text("background", "image", image))
    };
    let effects = |glow, scanlines| {
        Change::number("effects", "glow", glow)
            .and(Change::number("effects", "scanlines", scanlines))
            .and(Change::number("effects", "curvature", 0.0))
    };
    let picture = |opacity, blur| {
        Change::number("background", "opacity", opacity).and(Change::number(
            "background",
            "blur",
            blur,
        ))
    };
    let desktop = wallpaper::DESKTOP;
    let looks = [
        (
            "Look: modern",
            look("modern", Theme::Midnight, Material::None, "").and(effects(0.0, 0.0)),
        ),
        (
            "Look: glass",
            look("modern", Theme::Midnight, Material::Acrylic, "")
                .and(Change::number("glass", "opacity", 0.6))
                .and(effects(0.0, 0.0)),
        ),
        (
            "Look: floating",
            look("modern", Theme::Ember, Material::None, desktop)
                .and(picture(0.2, 0.0))
                .and(Change::number("window", "gap", 12.0))
                .and(effects(0.0, 0.0)),
        ),
        (
            "Look: neon",
            look("modern", Theme::Moss, Material::None, desktop)
                .and(picture(0.35, 0.6))
                .and(effects(0.6, 0.0)),
        ),
        (
            "Look: retro",
            look("retro", Theme::Green, Material::None, "").and(effects(0.5, 0.3)),
        ),
    ];
    entries.extend(looks.map(|(label, change)| Entry {
        label: label.into(),
        detail: String::new(),
        command: Command::Change(change),
    }));
}

/// Whether the label has every word of the query, in any order.
fn matches(label: &str, query: &str) -> bool {
    let label = label.to_lowercase();
    let query = query.to_lowercase();
    query.split_whitespace().all(|word| label.contains(word))
}

impl CommandPalette {
    pub fn show(&mut self, ctx: &Context, entries: &[Entry], chrome: &Chrome) -> Option<Outcome> {
        let id = Id::unique("command palette");
        let area = Modal::default_area(id)
            .anchor(Align2::CENTER_TOP, Vec2::new(0.0, TOP))
            .fade_in(false);
        let frame = Frame::NONE.inner_margin(PADDING);
        let modal = Modal::new(id)
            .area(area)
            .frame(frame)
            .backdrop_color(Color32::TRANSPARENT)
            .show(ctx, |ui| {
                // Under the contents, but its size comes from them.
                let popup = ui.painter().add(Shape::Noop);
                let command = self.contents(ui, entries, chrome);
                let area = ui.min_rect().expand(PADDING);
                let shape = chrome.popup(area, ui.ctx().content_rect());
                ui.painter().set(popup, shape);
                command
            });
        if modal.should_close() {
            return Some(Outcome::Close);
        }
        modal.inner.map(Outcome::Run)
    }

    fn contents(&mut self, ui: &mut Ui, entries: &[Entry], chrome: &Chrome) -> Option<Command> {
        let window = ui.ctx().content_rect().size();
        ui.set_width((window.x - 4.0 * PADDING).clamp(0.0, MAX_WIDTH));
        ui.spacing_mut().item_spacing = Vec2::ZERO;

        // Taken before the text field, where these keys would move the cursor.
        let (up, down) = ui.input_mut(|input| {
            (
                input.count_and_consume_key(Modifiers::NONE, Key::ArrowUp),
                input.count_and_consume_key(Modifiers::NONE, Key::ArrowDown),
            )
        });
        let edited = self.search_field(ui, chrome).changed();
        if edited {
            self.selected = 0;
        }
        ui.add_space(PADDING);

        let found: Vec<_> = entries
            .iter()
            .filter(|entry| matches(&entry.label, &self.query))
            .collect();
        if found.is_empty() {
            let text = RichText::new("No command matches")
                .font(chrome.font(FONT_SIZE))
                .color(chrome.quiet());
            ui.label(text);
            return None;
        }
        let last = found.len() - 1;
        self.selected = self.selected.min(last);
        for _ in 0..up {
            self.selected = self.selected.checked_sub(1).unwrap_or(last);
        }
        self.selected = (self.selected + down) % found.len();
        // Only then, or it would undo scrolling with the mouse.
        let reveal = edited || up + down > 0;

        // Read after the text field, so it applies to what was typed just before it.
        let enter = ui.input_mut(|input| input.consume_key(Modifiers::NONE, Key::Enter));
        let mut command = enter.then(|| found[self.selected].command.clone());

        let used = TOP + 5.0 * PADDING + FONT_SIZE;
        let height = (window.y - used).clamp(row_height(chrome), MAX_ROWS * row_height(chrome));
        // Without a minimum, the list would stay as short as it was for an earlier query.
        let scroll = ScrollArea::vertical()
            .max_height(height)
            .min_scrolled_height(height);
        scroll.auto_shrink([false, true]).show(ui, |ui| {
            for (index, entry) in found.iter().enumerate() {
                let is_selected = index == self.selected;
                let response = row(ui, entry, is_selected, chrome);
                if is_selected && reveal {
                    ui.scroll_to_rect(response.rect, None);
                }
                if response.clicked() {
                    self.selected = index;
                    command = Some(entry.command.clone());
                }
            }
        });
        command
    }

    fn search_field(&mut self, ui: &mut Ui, chrome: &Chrome) -> Response {
        let palette = &chrome.palette;
        let fg = palette.get(Name::Foreground);
        let visuals = ui.visuals_mut();
        visuals.text_cursor.stroke = Stroke::new(2.0, fg);
        // The window only redraws when something happens.
        visuals.text_cursor.blink = false;
        visuals.selection.bg_fill = palette.get(Name::Selection);
        visuals.selection.stroke.color = fg;
        let font = chrome.font(FONT_SIZE);
        let hint = RichText::new("Type a command")
            .font(font.clone())
            .color(chrome.quiet());
        let field = TextEdit::singleline(&mut self.query)
            .font(font)
            .text_color(fg)
            .hint_text(hint)
            .frame(Frame::NONE.inner_margin(Vec2::new(PADDING, 0.0)))
            .desired_width(f32::INFINITY)
            .lock_focus(true)
            .return_key(None);
        let response = ui.add(field);
        response.request_focus();
        response
    }
}

fn row_height(chrome: &Chrome) -> f32 {
    if chrome.modern { 30.0 } else { ROW_HEIGHT }
}

fn row(ui: &mut Ui, entry: &Entry, is_selected: bool, chrome: &Chrome) -> Response {
    let palette = &chrome.palette;
    let size = Vec2::new(ui.available_width(), row_height(chrome));
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    let color = |name| palette.get(name);
    let (fg, detail_fg, bg) = match (chrome.modern, is_selected) {
        (true, true) => {
            let bg = color(Name::Accent).gamma_multiply(0.24);
            (color(Name::Foreground), chrome.quiet(), Some(bg))
        }
        (true, false) => {
            let bg = response.hovered().then(|| palette.tint(0.07));
            (color(Name::Foreground), chrome.quiet(), bg)
        }
        // Reverse video, like the current tab.
        (false, true) => {
            let fg = color(Name::Background);
            (fg, fg, Some(color(Name::Foreground)))
        }
        (false, false) => {
            let bg = response.hovered().then(|| color(Name::Selection));
            (color(Name::Foreground), color(Name::White), bg)
        }
    };
    let painter = ui.painter();
    if let Some(bg) = bg {
        painter.rect_filled(rect, chrome.rounding * 0.7, bg);
    }
    let font = chrome.font(FONT_SIZE);
    let detail_area = painter.text(
        rect.right_center() - Vec2::new(PADDING, 0.0),
        Align2::RIGHT_CENTER,
        &entry.detail,
        font.clone(),
        detail_fg,
    );
    let format = TextFormat::simple(font, fg);
    let mut job = LayoutJob::single_section(entry.label.clone(), format);
    let left = rect.min.x + PADDING;
    job.wrap = TextWrapping::truncate_at_width((detail_area.min.x - PADDING - left).max(0.0));
    let galley = painter.layout_job(job);
    let area = Align2([Align::Min, Align::Center])
        .anchor_size(Pos2::new(left, rect.center().y), galley.size());
    painter.galley(area.min, galley, fg);
    response
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{Event, RawInput, Rect};

    fn all() -> Vec<Entry> {
        entries(
            &Settings::default(),
            &["one".into(), "two".into()],
            0,
            2,
            &[],
        )
    }

    fn key(key: Key) -> Event {
        Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Modifiers::NONE,
        }
    }

    fn frame(ctx: &Context, shown: &mut CommandPalette, events: Vec<Event>) -> Option<Outcome> {
        let input = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(800.0, 500.0))),
            events,
            ..Default::default()
        };
        let mut outcome = None;
        let mut output = ctx.run_ui(input, |ui| {
            let new = shown.show(ui.ctx(), &all(), &Chrome::new(&Settings::default(), None));
            outcome = outcome.take().or(new);
        });
        output.textures_delta.clear(); // Nothing is painted here.
        outcome
    }

    fn command(outcome: Option<Outcome>) -> Option<Command> {
        match outcome {
            Some(Outcome::Run(command)) => Some(command),
            _ => None,
        }
    }

    #[test]
    fn finds_words_in_any_order() {
        assert!(matches("Go to tab 2: src", "SRC tab"));
        assert!(matches("New tab", " "));
        assert!(!matches("New tab", "new pane"));
    }

    #[test]
    fn runs_what_was_typed() {
        let ctx = Context::default();
        let mut shown = CommandPalette::default();
        assert!(frame(&ctx, &mut shown, vec![]).is_none());
        // Fast typing can put all of it in one frame.
        let events = vec![
            Event::Text("theme".into()),
            key(Key::ArrowDown),
            key(Key::Enter),
        ];
        let amber = Command::Change(Change::text("", "theme", "amber"));
        assert_eq!(command(frame(&ctx, &mut shown, events)), Some(amber));
        assert_eq!(shown.query, "theme");

        // Up from the first entry goes to the last.
        let events = vec![key(Key::ArrowUp), key(Key::ArrowUp), key(Key::Enter)];
        let last = Command::Change(Change::text("", "theme", "ember"));
        assert_eq!(command(frame(&ctx, &mut shown, events)), Some(last));

        let events = vec![Event::Text("zzz".into()), key(Key::Enter)];
        assert!(frame(&ctx, &mut shown, events).is_none());
        let outcome = frame(&ctx, &mut shown, vec![key(Key::Escape)]);
        assert!(matches!(outcome, Some(Outcome::Close)));
    }

    #[test]
    fn clicks_run_or_close() {
        let ctx = Context::default();
        let mut shown = CommandPalette::default();
        let mut click = |x, y| {
            let pos = Pos2::new(x, y);
            let button = |pressed| Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: Modifiers::NONE,
            };
            // Shown first, because egui finds what is under the pointer in the last frame.
            for events in [vec![], vec![Event::PointerMoved(pos)], vec![button(true)]] {
                assert!(frame(&ctx, &mut shown, events).is_none());
            }
            frame(&ctx, &mut shown, vec![button(false)])
        };
        let second_row = TOP + 3.0 * PADDING + FONT_SIZE + 1.5 * ROW_HEIGHT;
        assert_eq!(command(click(400.0, second_row)), Some(Command::NewTab));
        assert!(matches!(click(20.0, 450.0), Some(Outcome::Close)));
    }

    #[test]
    fn steps_stay_in_range() {
        let mut settings = Settings::default();
        settings.effects.glow = 0.7;
        settings.effects.curvature = 0.0;
        settings.font.size = 72.0;
        let entries = entries(&settings, &["one".into()], 0, 1, &[]);
        let change = |label| {
            let entry = entries.iter().find(|entry| entry.label == label);
            entry.unwrap().command.clone()
        };
        assert_eq!(
            change("More glow"),
            Command::Change(Change::number("effects", "glow", 0.8))
        );
        let flat = Command::Change(Change::number("effects", "curvature", 0.0));
        assert_eq!(change("Less curvature"), flat);
        let size = Command::Change(Change::number("font", "size", 72.0));
        assert_eq!(change("Larger text"), size);
    }
}
