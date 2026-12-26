//! Puts the information in boxes, next to the picture.

use serde::Deserialize;

use super::config::{BoxSettings, Config, Item, Paint};
use super::info::{self, Row};

const RESET: &str = "\x1b[0m";
const BOLD: &str = "\x1b[1m";

#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum Border {
    #[default]
    Round,
    Square,
    Double,
    Heavy,
    Ascii,
    /// Only the left side, with a branch to each row.
    Tree,
    /// Each row between brackets.
    Brackets,
    None,
}

impl Border {
    /// Top left, top right, bottom left, bottom right, across and down.
    fn signs(self) -> [&'static str; 6] {
        match self {
            Self::Round => ["╭", "╮", "╰", "╯", "─", "│"],
            Self::Square => ["┌", "┐", "└", "┘", "─", "│"],
            Self::Double => ["╔", "╗", "╚", "╝", "═", "║"],
            Self::Heavy => ["┏", "┓", "┗", "┛", "━", "┃"],
            Self::Ascii => ["+", "+", "+", "+", "-", "|"],
            Self::Tree => ["┌", "─", "└", "─", "─", "├─"],
            Self::Brackets | Self::None => [""; 6],
        }
    }
}

/// How many characters `text` takes up, without its colors.
pub fn width_of(text: &str) -> usize {
    let mut width = 0;
    let mut in_code = false;
    for sign in text.chars() {
        match sign {
            '\x1b' => in_code = true,
            _ if in_code => in_code = !sign.is_ascii_alphabetic(),
            _ => width += 1,
        }
    }
    width
}

/// Cuts or fills up `text` to `width` characters.
fn fit(text: &str, width: usize) -> String {
    let count = text.chars().count();
    if count <= width {
        return format!("{text}{}", " ".repeat(width - count));
    }
    let mut short: String = text.chars().take(width.saturating_sub(1)).collect();
    short.push('…');
    short
}

/// The greeting.
pub fn title(config: &Config) -> String {
    fill_in(&config.title, config)
}

/// Everything next to the picture, at most `max_width` wide.
pub fn info(config: &Config, max_width: usize) -> Vec<String> {
    let boxes: Vec<(&BoxSettings, Vec<Row>)> = config
        .boxes
        .iter()
        .map(|settings| {
            let rows = settings.items.iter().flat_map(|item| rows(item, config));
            (settings, rows.collect())
        })
        .filter(|(_, rows): &(_, Vec<Row>)| !rows.is_empty())
        .collect();
    let all_rows = || boxes.iter().flat_map(|(_, rows)| rows);
    let label_width = all_rows()
        .map(|row| row.label.chars().count())
        .max()
        .unwrap_or(0);
    // The frame, the spaces next to it, and the space after the label.
    let around = label_width + 7;
    let wanted = all_rows()
        .map(|row| row.text.chars().count() + row.part.map_or(0, |_| config.bar.width + 8))
        .max()
        .unwrap_or(0);
    let text_width = wanted.min(max_width.saturating_sub(around));

    let mut lines = Vec::new();
    // A name can be longer than the window is wide.
    let shorten = |text: String| fit(&text, text.chars().count().min(max_width));
    let title = shorten(title(config));
    if !title.is_empty() {
        lines.push(format!("{BOLD}{}{title}{RESET}", config.title_color.code()));
        lines.push(String::new());
    }
    for (settings, rows) in &boxes {
        draw_box(&mut lines, config, settings, rows, label_width, text_width);
        lines.push(String::new());
    }
    let footer = shorten(fill_in(&config.footer, config));
    if !footer.is_empty() {
        lines.push(format!("{}{footer}{RESET}", config.footer_color.code()));
    }
    if !config.dots.is_empty() {
        let dots: Vec<String> = [90, 97, 96, 95, 94, 93, 92, 91]
            .iter()
            .map(|code| format!("\x1b[{code}m{}", config.dots))
            .collect();
        lines.push(format!("{}{RESET}", dots.join(" ")));
    }
    while lines.last().is_some_and(String::is_empty) {
        lines.pop();
    }
    lines
}

fn draw_box(
    lines: &mut Vec<String>,
    config: &Config,
    settings: &BoxSettings,
    rows: &[Row],
    label_width: usize,
    text_width: usize,
) {
    let border = settings.border.unwrap_or(config.border);
    let [top_left, top_right, bottom_left, bottom_right, across, down] = border.signs();
    let color = settings.color.code();
    let frame = config.border_color.code();
    let title = &settings.title;
    // Between the corners.
    let inner = label_width + text_width + 5;
    let has_frame = !across.is_empty();
    if has_frame {
        let title = if title.is_empty() {
            String::new()
        } else {
            format!(" {title} ")
        };
        let title = fit(&title, title.chars().count().min(inner));
        let left = (inner - title.chars().count()) / 2;
        let right = inner - left - title.chars().count();
        lines.push(format!(
            "{frame}{top_left}{}{color}{title}{frame}{}{top_right}{RESET}",
            across.repeat(left),
            across.repeat(right),
        ));
    } else if !title.is_empty() {
        lines.push(format!("{BOLD}{color}{title}{RESET}"));
    }
    for row in rows {
        let bar = row
            .part
            .map(|part| {
                // The bar gets shorter to fit next to the text, with a space and the percentage.
                let room = text_width.saturating_sub(row.text.chars().count() + 6);
                let width = config.bar.width.min(room);
                draw_bar(config, part, width, row.label == "BATTERY")
            })
            .unwrap_or_default();
        let room = text_width.saturating_sub(width_of(&bar));
        // Without the room for both, the bar goes.
        let (bar, room) = if room < row.text.chars().count() {
            (String::new(), text_width)
        } else {
            (bar, room)
        };
        let label = fit(&row.label, label_width);
        let text = format!(
            "{BOLD}{color}{label}{RESET}  {}{}{RESET}{bar}",
            config.text_color.code(),
            fit(&row.text, room),
        );
        lines.push(match border {
            Border::Tree => format!("{frame}{down}{RESET} {text}"),
            Border::Brackets => format!("{frame}[{RESET}  {text} {frame}]{RESET}"),
            Border::None => text,
            _ => format!("{frame}{down}{RESET}  {text} {frame}{down}{RESET}"),
        });
    }
    if has_frame {
        lines.push(format!(
            "{frame}{bottom_left}{}{bottom_right}{RESET}",
            across.repeat(inner)
        ));
    }
}

/// Ends in how full it is. `is_supply` is for what is good to have a lot of.
fn draw_bar(config: &Config, part: f32, width: usize, is_supply: bool) -> String {
    let bar = &config.bar;
    let part = part.clamp(0.0, 1.0);
    let filled = (part * width as f32).round() as usize;
    let used = if is_supply { 1.0 - part } else { part };
    let color = match used {
        part if part >= 0.9 => &bar.full_color,
        part if part >= 0.75 => &bar.high_color,
        _ => &bar.color,
    };
    let percent = format!("{:>4.0}%", part * 100.0);
    if width == 0 {
        return percent;
    }
    format!(
        " {}{}{}{}{RESET}{percent}",
        color.code(),
        bar.filled.to_string().repeat(filled),
        config.border_color.code(),
        bar.empty.to_string().repeat(width - filled),
    )
}

fn rows(item: &Item, config: &Config) -> Vec<Row> {
    match item {
        Item::Named(name) if name == "name" && !config.name.is_empty() => vec![Row {
            label: "NAME".into(),
            text: config.name.clone(),
            part: None,
        }],
        Item::Named(name) => info::rows(name),
        Item::Custom { label, text, run } => {
            let text = match run {
                Some(command) => first_line(command),
                None => fill_in(text, config),
            };
            vec![Row {
                label: label.clone(),
                text,
                part: None,
            }]
        }
    }
}

/// The first line that a command prints, run by this shell.
fn first_line(command: &str) -> String {
    let run = || {
        let output = std::process::Command::new(std::env::current_exe()?)
            .args(["-c", command])
            .stdin(std::process::Stdio::null())
            .output()?;
        let text = String::from_utf8_lossy(&output.stdout).into_owned();
        Ok::<_, std::io::Error>(text.lines().next().unwrap_or_default().trim().to_owned())
    };
    run().unwrap_or_else(|error| error.to_string())
}

/// `{greeting}` and every item can stand in the user's texts.
fn fill_in(text: &str, config: &Config) -> String {
    let mut text = text.to_owned();
    if text.contains("{greeting}") {
        let greeting = match info::hour() {
            5..12 => "Good morning",
            12..18 => "Good afternoon",
            _ => "Good evening",
        };
        text = text.replace("{greeting}", greeting);
    }
    for item in info::ITEMS {
        let place = format!("{{{item}}}");
        if text.contains(&place) {
            let rows = rows(&Item::Named(item.into()), config);
            let value = rows.into_iter().next().map(|row| row.text);
            text = text.replace(&place, &value.unwrap_or_default());
        }
    }
    text
}

/// The picture on the left and the information on the right, both in the middle.
pub fn beside(art: &[String], info: &[String], gap: usize) -> Vec<String> {
    let art_width = art.first().map_or(0, |line| width_of(line));
    let height = art.len().max(info.len());
    let get = |lines: &[String], index: usize| {
        let above = (height - lines.len()) / 2;
        index
            .checked_sub(above)
            .and_then(|index| lines.get(index).cloned())
    };
    (0..height)
        .map(|index| {
            let left = get(art, index).unwrap_or_else(|| " ".repeat(art_width));
            let right = get(info, index).unwrap_or_default();
            format!("{left}{}{right}", " ".repeat(gap))
        })
        .collect()
}

impl Paint {
    /// The code that switches to this color.
    pub fn code(&self) -> String {
        match self {
            Self::Theme(code) => format!("\x1b[{code}m"),
            Self::Exact([red, green, blue]) => format!("\x1b[38;2;{red};{green};{blue}m"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn boxes_are_straight() {
        for border in ["round", "square", "double", "heavy", "ascii", "brackets"] {
            let text = format!(
                "border = '{border}'\ntitle = ''\nfooter = ''\ndots = ''\n[[box]]\ntitle = 'A'\n\
                 items = ['ram', {{ label = 'LONGER', text = 'some text' }}]"
            );
            let config: Config = toml::from_str(&text).unwrap();
            for max_width in [24, 40, 100] {
                let lines = info(&config, max_width);
                let widths: Vec<_> = lines.iter().map(|line| width_of(line)).collect();
                let rows = if border == "brackets" {
                    &widths[1..]
                } else {
                    &widths
                };
                assert!(rows.windows(2).all(|pair| pair[0] == pair[1]), "{lines:#?}");
                assert!(rows[0] <= max_width, "{border} {max_width}: {widths:?}");
            }
        }
    }

    #[test]
    fn long_names_fit() {
        let name = "a very long name ".repeat(5);
        let text = format!("title = 'Welcome, {name}'\nfooter = '{name}'\ndots = ''\nbox = []");
        let lines = info(&toml::from_str(&text).unwrap(), 30);
        assert_eq!(lines[0].matches('…').count(), 1);
        assert!(lines.iter().all(|line| width_of(line) <= 30), "{lines:#?}");
    }

    #[test]
    fn bars_shrink_to_fit() {
        let config = Config::default();
        let row = Row {
            label: "RAM".into(),
            text: "8.00 GiB / 16.00 GiB".into(),
            part: Some(0.5),
        };
        let signs = |text_width| {
            let mut lines = Vec::new();
            let rows = std::slice::from_ref(&row);
            draw_box(&mut lines, &config, &config.boxes[0], rows, 3, text_width);
            assert!(
                lines
                    .windows(2)
                    .all(|pair| width_of(&pair[0]) == width_of(&pair[1]))
            );
            lines.concat().matches(['■', '·']).count()
        };
        // The text has 20 characters, and the space and the percentage have 6.
        assert_eq!([20, 26, 31, 38, 60].map(signs), [0, 0, 5, 12, 12]);
    }

    #[test]
    fn puts_lines_side_by_side() {
        let lines = |text: &str| text.split('|').map(String::from).collect::<Vec<_>>();
        assert_eq!(
            beside(&lines("ab|cd|ef"), &lines("x"), 1),
            ["ab ", "cd x", "ef "]
        );
        assert_eq!(width_of("\x1b[38;2;1;2;3mab\x1b[0m"), 2);
    }
}
