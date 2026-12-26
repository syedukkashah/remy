//! The settings of `fetch`, in `~/.remy/fetch.toml`.

use std::io::{self, Write};
use std::path::{Path, PathBuf};

use serde::Deserialize;

use super::art::Color;
use super::draw::{Direction, Style};
use super::layout::Border;

pub const TEMPLATE: &str = include_str!("fetch.toml");

#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum OnStart {
    /// Only in the first shell of a window.
    #[default]
    First,
    Always,
    Never,
}

#[derive(Clone, Debug, Deserialize, PartialEq)]
#[serde(default, deny_unknown_fields)]
pub struct Config {
    pub on_start: OnStart,
    pub art: ArtSettings,
    /// Of the person to greet. Empty for the name of the Windows account.
    pub name: String,
    pub title: String,
    pub title_color: Paint,
    pub footer: String,
    pub footer_color: Paint,
    pub text_color: Paint,
    pub border: Border,
    pub border_color: Paint,
    /// Repeated in the colors of the theme. Empty for none.
    pub dots: String,
    pub bar: Bar,
    #[serde(rename = "box")]
    pub boxes: Vec<BoxSettings>,
}

impl Default for Config {
    fn default() -> Self {
        let named = |names: &[&str]| {
            names
                .iter()
                .map(|name| Item::Named((*name).into()))
                .collect()
        };
        let new_box = |title: &str, color, items: &[&str]| BoxSettings {
            title: title.into(),
            color: Paint::Theme(color),
            border: None,
            items: named(items),
        };
        Self {
            on_start: OnStart::default(),
            art: ArtSettings::default(),
            name: String::new(),
            title: "Welcome, {name}".into(),
            title_color: Paint::Theme(97),
            footer: "Anyone can cook.".into(),
            footer_color: Paint::Theme(93),
            text_color: Paint::Theme(39),
            border: Border::default(),
            border_color: Paint::Theme(90),
            dots: "●".into(),
            bar: Bar::default(),
            boxes: vec![
                new_box(
                    "Kitchen",
                    92,
                    &["cpu", "gpu", "ram", "swap", "drives", "battery"],
                ),
                new_box("Chef", 96, &["os", "host", "shell", "terminal", "display"]),
                new_box("Clock", 95, &["uptime", "date", "time"]),
            ],
        }
    }
}

#[derive(Clone, Debug, Deserialize, PartialEq)]
#[serde(default, deny_unknown_fields)]
pub struct ArtSettings {
    /// See `super::choose`.
    pub name: String,
    pub style: Style,
    pub width: usize,
    pub height: usize,
    pub characters: String,
    pub edges: bool,
    pub colors: Vec<Hex>,
    pub direction: Direction,
    /// For how many seconds it moves when a shell starts.
    pub animate: f32,
    /// How many frames it shows each second.
    pub speed: f32,
}

impl Default for ArtSettings {
    fn default() -> Self {
        Self {
            name: "random".into(),
            style: Style::default(),
            width: 46,
            height: 23,
            characters: " .:-=+*#%@".into(),
            edges: true,
            colors: Vec::new(),
            direction: Direction::default(),
            animate: 0.0,
            speed: 10.0,
        }
    }
}

#[derive(Clone, Debug, Deserialize, PartialEq)]
#[serde(default, deny_unknown_fields)]
pub struct Bar {
    pub width: usize,
    pub filled: char,
    pub empty: char,
    pub color: Paint,
    /// From 75%.
    pub high_color: Paint,
    /// From 90%.
    pub full_color: Paint,
}

impl Default for Bar {
    fn default() -> Self {
        Self {
            width: 12,
            filled: '■',
            empty: '·',
            color: Paint::Theme(92),
            high_color: Paint::Theme(93),
            full_color: Paint::Theme(91),
        }
    }
}

#[derive(Clone, Debug, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct BoxSettings {
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub color: Paint,
    /// Instead of the one for all boxes.
    pub border: Option<Border>,
    pub items: Vec<Item>,
}

#[derive(Clone, Debug, Deserialize, PartialEq)]
#[serde(untagged)]
pub enum Item {
    /// One of `info::ITEMS`.
    Named(String),
    /// The user's own. `run` is a command whose first line is shown.
    Custom {
        label: String,
        #[serde(default)]
        text: String,
        run: Option<String>,
    },
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq)]
#[serde(try_from = "String")]
pub struct Hex(pub [u8; 3]);

impl TryFrom<String> for Hex {
    type Error = String;

    fn try_from(text: String) -> Result<Self, String> {
        let error = || format!("{text:?} is not a color like \"#8cf5a2\"");
        let digits = text.strip_prefix('#').ok_or_else(error)?;
        if digits.len() != 6 || !digits.is_ascii() {
            return Err(error());
        }
        let value = u32::from_str_radix(digits, 16).map_err(|_| error())?;
        let [_, red, green, blue] = value.to_be_bytes();
        Ok(Self([red, green, blue]))
    }
}

impl Hex {
    pub fn to_color(self) -> Color {
        self.0.map(|value| f32::from(value) / 255.0)
    }
}

#[derive(Clone, Debug, Deserialize, PartialEq)]
#[serde(try_from = "String")]
pub enum Paint {
    /// The number of a color that the terminal's theme sets.
    Theme(u8),
    Exact([u8; 3]),
}

impl Default for Paint {
    fn default() -> Self {
        Self::Theme(39)
    }
}

impl TryFrom<String> for Paint {
    type Error = String;

    fn try_from(text: String) -> Result<Self, String> {
        const NAMES: [&str; 8] = [
            "black", "red", "green", "yellow", "blue", "magenta", "cyan", "white",
        ];
        if text == "text" {
            return Ok(Self::default());
        }
        let (name, first) = match text.strip_prefix("bright_") {
            Some(name) => (name, 90),
            None => (text.as_str(), 30),
        };
        if let Some(index) = NAMES.iter().position(|known| *known == name) {
            return Ok(Self::Theme(first + index as u8));
        }
        Hex::try_from(text.clone())
            .map(|Hex(color)| Self::Exact(color))
            .map_err(|_| {
                format!(
                    "{text:?} is not a color. Use one like \"#8cf5a2\", \"text\", \"cyan\" or \
                     \"bright_cyan\""
                )
            })
    }
}

pub fn path() -> PathBuf {
    let home = std::env::home_dir().unwrap_or_default();
    home.join(".remy").join("fetch.toml")
}

/// The defaults if there is no file.
pub fn load(path: &Path) -> Result<Config, String> {
    let explain = |error: String| format!("{}: {error}", path.display());
    let text = match std::fs::read_to_string(path) {
        Ok(text) => text,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Config::default()),
        Err(error) => return Err(explain(error.to_string())),
    };
    toml::from_str(text.trim_start_matches('\u{feff}')).map_err(|error| explain(error.to_string()))
}

/// Creates the settings file if there is none, so there is something to edit.
pub fn create(path: &Path) -> io::Result<()> {
    if let Some(folder) = path.parent() {
        std::fs::create_dir_all(folder)?;
    }
    match std::fs::File::create_new(path) {
        Ok(mut file) => file.write_all(TEMPLATE.as_bytes()),
        Err(error) if error.kind() == io::ErrorKind::AlreadyExists => Ok(()),
        Err(error) => Err(error),
    }
}

/// Changes the name in the settings file, and leaves the rest of it as it is.
pub fn save_name(path: &Path, name: &str) -> Result<Config, String> {
    let config = load(path)?;
    let write = || {
        create(path)?;
        let text = std::fs::read_to_string(path)?;
        let text = with_name(text.trim_start_matches('\u{feff}'), name);
        // Not written in place, which would lose the settings if the disk is full.
        let new = path.with_extension("toml.new");
        std::fs::write(&new, &text)?;
        // Only the name may have changed.
        let wanted = Config {
            name: name.into(),
            ..config
        };
        if load(&new).as_ref() != Ok(&wanted) {
            std::fs::remove_file(&new)?;
            return Err(io::Error::other("couldn't change it, use `fetch --config`"));
        }
        std::fs::rename(&new, path)?;
        Ok(wanted)
    };
    write().map_err(|error| format!("{}: {error}", path.display()))
}

/// The text of the settings file with another name in it.
fn with_name(text: &str, name: &str) -> String {
    let name = name.replace('\\', r"\\").replace('"', "\\\"");
    let setting = format!("name = \"{name}\"\n");
    // The settings after the first table belong to that table.
    let mut place = None;
    let mut start = 0;
    for line in text.split_inclusive('\n') {
        if line.trim_start().starts_with('[') {
            break;
        }
        let is_name = |line: &str| {
            line.strip_prefix("name")
                .is_some_and(|rest| rest.trim_start().starts_with('='))
        };
        if is_name(line.trim_start()) {
            place = Some(start..start + line.len());
            break;
        }
        // The template's line, unless there is a real one further on.
        if line.strip_prefix('#').is_some_and(is_name) {
            place.get_or_insert(start..start + line.len());
        }
        start += line.len();
    }
    let mut text = text.to_owned();
    text.replace_range(place.unwrap_or(0..0), &setting);
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn template_lists_the_defaults() {
        assert_eq!(toml::from_str(TEMPLATE), Ok(Config::default()));
        // Every line that looks like a setting, without its mark.
        let all: String = TEMPLATE
            .lines()
            .map(|line| match line.strip_prefix('#') {
                Some(rest) if !rest.starts_with(' ') => rest,
                _ => line,
            })
            .flat_map(|line| [line, "\n"])
            .collect();
        assert_eq!(toml::from_str(&all), Ok(Config::default()));
    }

    #[test]
    fn changes_only_the_name() {
        let odd = r#"Ann "the \ chef" O'Neil"#;
        for text in [
            TEMPLATE,
            "",
            "dots = ''",
            "#name = \"\"\ntitle = 'Hi'\nname = 'Old'\n[art]\nname = 'dune'\n",
            "[art]\nname = 'dune'",
        ] {
            let mut wanted: Config = toml::from_str(text).unwrap();
            let mut text = text.to_owned();
            for name in [odd, "Zoë", ""] {
                text = with_name(&text, name);
                wanted.name = name.into();
                assert_eq!(toml::from_str(&text).as_ref(), Ok(&wanted), "{text}");
            }
        }
        assert_eq!(
            with_name(TEMPLATE, "Chef").lines().count(),
            TEMPLATE.lines().count()
        );
    }

    #[test]
    fn explains_mistakes() {
        let read = |text: &str| toml::from_str::<Config>(text);
        assert!(read("title_color = 'bright_cyan'").is_ok());
        assert!(read("title_color = 'pink'").is_err());
        assert!(read("art = { colors = ['#12345'] }").is_err());
        assert!(read("nonsense = 1").is_err());
    }
}
