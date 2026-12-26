//! The command palette: a list of what the window can do, searched by typing.

use egui::text::{LayoutJob, TextFormat, TextWrapping};
use egui::{
    Align, Align2, Color32, Context, FontId, Frame, Id, Key, Modal, Modifiers, Pos2, Response,
    RichText, ScrollArea, Sense, Stroke, TextEdit, Ui, Vec2,
};

use crate::colors::{Name, Palette, Theme};
use crate::keys::{self, Command};
use crate::settings::{Change, EFFECT_RANGE, FONT_SIZE_RANGE, Settings};
use crate::splits::{Axis, Direction};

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
pub fn entries(
    settings: &Settings,
    titles: &[String],
    current_tab: usize,
    panes: usize,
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
            detail: keys::shortcut(command).unwrap_or_default(),
            command,
        })
        .collect();

    for theme in Theme::ALL {
        let is_current = theme == settings.theme;
        entries.push(Entry {
            label: format!("Theme: {}", theme.name()),
            detail: if is_current { "on" } else { "" }.into(),
            command: Command::Change(Change::Theme(theme)),
        });
    }
    let effects = settings.effects;
    type NewChange = fn(f32) -> Change;
    let effect_changes: [(_, _, NewChange); 3] = [
        ("glow", effects.glow, Change::Glow),
        ("scanlines", effects.scanlines, Change::Scanlines),
        ("curvature", effects.curvature, Change::Curvature),
    ];
    for (name, value, change) in effect_changes {
        for (word, step) in [("More", 1.0), ("Less", -1.0)] {
            // Rounded, so the steps don't add up to values like 0.70000005.
            let new = ((value * 10.0).round() + step) / 10.0;
            let new = new.clamp(*EFFECT_RANGE.start(), *EFFECT_RANGE.end());
            entries.push(Entry {
                label: format!("{word} {name}"),
                detail: format!("{:.0}%", value * 100.0),
                command: Command::Change(change(new)),
            });
        }
    }
    let size = settings.font.size;
    for (word, step) in [("Larger", 1.0), ("Smaller", -1.0)] {
        let new = (size + step).clamp(*FONT_SIZE_RANGE.start(), *FONT_SIZE_RANGE.end());
        entries.push(Entry {
            label: format!("{word} text"),
            detail: size.to_string(),
            command: Command::Change(Change::FontSize(new)),
        });
    }
    entries.push(Entry {
        label: "Open the settings file".into(),
        detail: String::new(),
        command: Command::OpenSettings,
    });
    entries
}

/// Whether the label has every word of the query, in any order.
fn matches(label: &str, query: &str) -> bool {
    let label = label.to_lowercase();
    let query = query.to_lowercase();
    query.split_whitespace().all(|word| label.contains(word))
}

impl CommandPalette {
    pub fn show(&mut self, ctx: &Context, entries: &[Entry], palette: &Palette) -> Option<Outcome> {
        let id = Id::unique("command palette");
        let area = Modal::default_area(id)
            .anchor(Align2::CENTER_TOP, Vec2::new(0.0, TOP))
            .fade_in(false);
        let frame = Frame::NONE
            .fill(palette.get(Name::Background))
            .stroke(Stroke::new(1.0, palette.get(Name::Foreground)))
            .inner_margin(PADDING);
        let modal = Modal::new(id)
            .area(area)
            .frame(frame)
            .backdrop_color(Color32::TRANSPARENT)
            .show(ctx, |ui| self.contents(ui, entries, palette));
        if modal.should_close() {
            return Some(Outcome::Close);
        }
        modal.inner.map(Outcome::Run)
    }

    fn contents(&mut self, ui: &mut Ui, entries: &[Entry], palette: &Palette) -> Option<Command> {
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
        let edited = self.search_field(ui, palette).changed();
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
                .font(FontId::monospace(FONT_SIZE))
                .color(palette.get(Name::BrightBlack));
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
        let mut command = enter.then(|| found[self.selected].command);

        let used = TOP + 5.0 * PADDING + FONT_SIZE;
        let height = (window.y - used).clamp(ROW_HEIGHT, MAX_ROWS * ROW_HEIGHT);
        // Without a minimum, the list would stay as short as it was for an earlier query.
        let scroll = ScrollArea::vertical()
            .max_height(height)
            .min_scrolled_height(height);
        scroll.auto_shrink([false, true]).show(ui, |ui| {
            for (index, entry) in found.iter().enumerate() {
                let is_selected = index == self.selected;
                let response = row(ui, entry, is_selected, palette);
                if is_selected && reveal {
                    ui.scroll_to_rect(response.rect, None);
                }
                if response.clicked() {
                    self.selected = index;
                    command = Some(entry.command);
                }
            }
        });
        command
    }

    fn search_field(&mut self, ui: &mut Ui, palette: &Palette) -> Response {
        let fg = palette.get(Name::Foreground);
        let visuals = ui.visuals_mut();
        visuals.text_cursor.stroke = Stroke::new(2.0, fg);
        // The window only redraws when something happens.
        visuals.text_cursor.blink = false;
        visuals.selection.bg_fill = palette.get(Name::Selection);
        visuals.selection.stroke.color = fg;
        let font = FontId::monospace(FONT_SIZE);
        let hint = RichText::new("Type a command")
            .font(font.clone())
            .color(palette.get(Name::BrightBlack));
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

fn row(ui: &mut Ui, entry: &Entry, is_selected: bool, palette: &Palette) -> Response {
    let size = Vec2::new(ui.available_width(), ROW_HEIGHT);
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    // The selected row is in reverse video, like the current tab.
    let (fg, detail_fg, bg) = if is_selected {
        let fg = Name::Background;
        (fg, fg, Some(Name::Foreground))
    } else {
        let bg = response.hovered().then_some(Name::Selection);
        (Name::Foreground, Name::White, bg)
    };
    let painter = ui.painter();
    if let Some(bg) = bg {
        painter.rect_filled(rect, 0.0, palette.get(bg));
    }
    let font = FontId::monospace(FONT_SIZE);
    let detail_area = painter.text(
        rect.right_center() - Vec2::new(PADDING, 0.0),
        Align2::RIGHT_CENTER,
        &entry.detail,
        font.clone(),
        palette.get(detail_fg),
    );
    let format = TextFormat::simple(font, palette.get(fg));
    let mut job = LayoutJob::single_section(entry.label.clone(), format);
    let left = rect.min.x + PADDING;
    job.wrap = TextWrapping::truncate_at_width((detail_area.min.x - PADDING - left).max(0.0));
    let galley = painter.layout_job(job);
    let area = Align2([Align::Min, Align::Center])
        .anchor_size(Pos2::new(left, rect.center().y), galley.size());
    painter.galley(area.min, galley, palette.get(fg));
    response
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{Event, RawInput, Rect};

    fn all() -> Vec<Entry> {
        entries(&Settings::default(), &["one".into(), "two".into()], 0, 2)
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
            let new = shown.show(ui.ctx(), &all(), &Theme::default().palette());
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
        let amber = Command::Change(Change::Theme(Theme::Amber));
        assert_eq!(command(frame(&ctx, &mut shown, events)), Some(amber));
        assert_eq!(shown.query, "theme");

        // Up from the first entry goes to the last.
        let events = vec![key(Key::ArrowUp), key(Key::ArrowUp), key(Key::Enter)];
        let plain = Command::Change(Change::Theme(Theme::Plain));
        assert_eq!(command(frame(&ctx, &mut shown, events)), Some(plain));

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
        let entries = entries(&settings, &["one".into()], 0, 1);
        let change = |label| {
            let entry = entries.iter().find(|entry| entry.label == label);
            entry.unwrap().command
        };
        assert_eq!(change("More glow"), Command::Change(Change::Glow(0.8)));
        let flat = Command::Change(Change::Curvature(0.0));
        assert_eq!(change("Less curvature"), flat);
        let size = Command::Change(Change::FontSize(72.0));
        assert_eq!(change("Larger text"), size);
    }
}
