//! The settings file, `~/.remy/window.toml`.

use std::collections::BTreeMap;
use std::io::{self, ErrorKind, Write};
use std::ops::RangeInclusive;
use std::os::windows::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::time::Duration;

use alacritty_terminal::vte::ansi::Rgb;
use serde::Deserialize;
use toml_edit::{DocumentMut, Item, Value};
use windows_sys::Win32::Foundation::{HANDLE, INVALID_HANDLE_VALUE, WAIT_OBJECT_0};
use windows_sys::Win32::Storage::FileSystem::{
    FILE_NOTIFY_CHANGE_FILE_NAME, FILE_NOTIFY_CHANGE_LAST_WRITE, FILE_NOTIFY_CHANGE_SIZE,
    FindFirstChangeNotificationW, FindNextChangeNotification,
};
use windows_sys::Win32::System::Threading::{INFINITE, WaitForSingleObject};

use crate::colors::{Name, Palette, Theme};

pub const DEFAULT_FONT: &str = "Cascadia Mono";
pub const DEFAULT_UI_FONT: &str = "Segoe UI";
pub const FONT_SIZE_RANGE: RangeInclusive<f32> = 6.0..=72.0;
/// For everything that goes from none to full.
pub const PART_RANGE: RangeInclusive<f32> = 0.0..=1.0;
pub const LINE_HEIGHT_RANGE: RangeInclusive<f32> = 0.8..=2.0;
pub const LETTER_SPACING_RANGE: RangeInclusive<f32> = -2.0..=10.0;
pub const PADDING_RANGE: RangeInclusive<f32> = 0.0..=80.0;
const WEIGHT_RANGE: RangeInclusive<f32> = 100.0..=900.0;
const ROUNDING_RANGE: RangeInclusive<f32> = 0.0..=30.0;
const TITLE_BAR_RANGE: RangeInclusive<f32> = 28.0..=80.0;
pub const GAP_RANGE: RangeInclusive<f32> = 0.0..=40.0;

/// Written on the first run. Every setting is commented out, so later defaults still apply.
const TEMPLATE: &str = include_str!("window.toml");

#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(default, deny_unknown_fields)]
pub struct Settings {
    pub theme: Theme,
    colors: BTreeMap<Name, Hex>,
    pub font: Font,
    pub cursor: Cursor,
    pub window: WindowLook,
    pub background: Background,
    pub glass: Glass,
    pub effects: Effects,
    pub update: Update,
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq)]
#[serde(default, deny_unknown_fields)]
pub struct Update {
    /// See update.rs.
    pub automatic: bool,
}

impl Default for Update {
    fn default() -> Self {
        Self { automatic: true }
    }
}

#[derive(Clone, Debug, Deserialize, PartialEq)]
#[serde(default, deny_unknown_fields)]
pub struct Font {
    pub family: String,
    pub size: f32,
    /// From 100, thin, to 900, black. As far as the font has them.
    pub weight: f32,
    pub bold_weight: f32,
    /// Of what the font asks for.
    pub line_height: f32,
    /// Added between characters, in points.
    pub letter_spacing: f32,
}

impl Default for Font {
    fn default() -> Self {
        Self {
            family: DEFAULT_FONT.into(),
            size: 15.0,
            weight: 400.0,
            bold_weight: 700.0,
            line_height: 1.0,
            letter_spacing: 0.0,
        }
    }
}

/// An enum whose values are written in lowercase in the settings file.
macro_rules! choices {
    ($(#[$doc:meta])* $name:ident { $($(#[$attribute:meta])* $value:ident = $text:literal),+ $(,)? }) => {
        $(#[$doc])*
        #[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq)]
        pub enum $name {
            $($(#[$attribute])* #[serde(rename = $text)] $value),+
        }

        impl $name {
            pub const ALL: &[Self] = &[$(Self::$value),+];

            /// As in the settings file.
            pub fn name(self) -> &'static str {
                match self {
                    $(Self::$value => $text),+
                }
            }
        }
    };
}

choices!(CursorStyle {
    #[default]
    Block = "block",
    Beam = "beam",
    Underline = "underline",
});

#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq)]
#[serde(default, deny_unknown_fields)]
pub struct Cursor {
    /// Programs can change it.
    pub shape: CursorStyle,
}

choices!(
    /// How the tabs, the borders and the command palette look.
    Style {
        #[default]
        Retro = "retro",
        Modern = "modern",
    }
);

choices!(
    /// Where the tabs are.
    Tabs {
        #[default]
        Top = "top",
        Bottom = "bottom",
        Side = "side",
        Hidden = "hidden",
    }
);

choices!(
    /// What is at the very top of the window.
    TitleBar {
        /// The one of Windows.
        #[default]
        System = "system",
        /// One that remy draws, which also has the tabs if they are at the top.
        Merged = "merged",
        Hidden = "hidden",
    }
);

choices!(
    /// The buttons in a merged title bar.
    Buttons {
        #[default]
        Windows = "windows",
        /// Round and colorful.
        Dots = "dots",
        Hidden = "hidden",
    }
);

choices!(Side {
    Left = "left",
    #[default]
    Right = "right",
});

#[derive(Clone, Debug, Deserialize, PartialEq)]
#[serde(default, deny_unknown_fields)]
pub struct WindowLook {
    pub style: Style,
    pub tabs: Tabs,
    pub title_bar: TitleBar,
    /// The settings from here to `logo` are for the merged title bar only.
    pub title_bar_height: f32,
    /// How solid its color is.
    pub title_bar_opacity: f32,
    pub buttons: Buttons,
    pub buttons_side: Side,
    /// Shown when the tabs are elsewhere. `{title}` stands for the title of the tab.
    pub title: String,
    pub logo: bool,
    /// Around the text of each pane.
    pub padding: f32,
    /// For the modern style only, like the settings below.
    pub rounding: f32,
    /// Between panes.
    pub gap: f32,
    /// For the tabs and the command palette.
    pub font: String,
}

impl Default for WindowLook {
    fn default() -> Self {
        Self {
            style: Style::default(),
            tabs: Tabs::default(),
            title_bar: TitleBar::default(),
            title_bar_height: 40.0,
            title_bar_opacity: 0.0,
            buttons: Buttons::default(),
            buttons_side: Side::default(),
            title: "{title}".into(),
            logo: true,
            padding: 8.0,
            rounding: 8.0,
            gap: 8.0,
            font: DEFAULT_UI_FONT.into(),
        }
    }
}

choices!(
    /// How a picture fills the window.
    Fit {
        #[default]
        Cover = "cover",
        Contain = "contain",
        Stretch = "stretch",
        Center = "center",
        Tile = "tile",
    }
);

#[derive(Clone, Debug, Deserialize, PartialEq)]
#[serde(default, deny_unknown_fields)]
pub struct Background {
    /// See `wallpaper::load`. Empty for none.
    pub image: String,
    pub fit: Fit,
    /// How much of the picture shows over the background color.
    pub opacity: f32,
    pub blur: f32,
}

impl Default for Background {
    fn default() -> Self {
        Self {
            image: String::new(),
            fit: Fit::default(),
            opacity: 0.4,
            blur: 0.0,
        }
    }
}

choices!(
    /// What Windows shows behind a see-through window.
    Material {
        #[default]
        None = "none",
        /// A strong blur of whatever is behind the window.
        Acrylic = "acrylic",
        /// The desktop wallpaper, very soft.
        Mica = "mica",
        /// No blur.
        Clear = "clear",
    }
);

#[derive(Clone, Copy, Debug, Deserialize, PartialEq)]
#[serde(default, deny_unknown_fields)]
pub struct Glass {
    pub material: Material,
    /// How solid the background is. Text is always solid.
    pub opacity: f32,
    /// Whether the command palette blurs what is under it, in the modern style.
    pub frost: bool,
}

impl Default for Glass {
    fn default() -> Self {
        Self {
            material: Material::default(),
            opacity: 0.6,
            frost: true,
        }
    }
}

/// How strong each effect is, from 0 to 1.
#[derive(Clone, Copy, Debug, Deserialize, PartialEq)]
#[serde(default, deny_unknown_fields)]
pub struct Effects {
    pub glow: f32,
    pub scanlines: f32,
    pub curvature: f32,
}

impl Default for Effects {
    fn default() -> Self {
        Self {
            glow: 0.5,
            scanlines: 0.3,
            curvature: 0.0,
        }
    }
}

/// New values for some settings, from the command palette.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Change(Vec<(&'static str, &'static str, NewValue)>);

#[derive(Clone, Debug, PartialEq)]
enum NewValue {
    Number(f32),
    Text(String),
}

#[derive(Clone, Copy, Debug, Deserialize, PartialEq)]
#[serde(try_from = "String")]
struct Hex(Rgb);

impl TryFrom<String> for Hex {
    type Error = String;

    fn try_from(text: String) -> Result<Self, String> {
        text.parse()
            .map(Self)
            .map_err(|()| format!("\"{text}\" is not a color like \"#33ff66\""))
    }
}

impl Settings {
    /// Reads the settings file. Without one, the defaults apply.
    pub fn load(path: &Path) -> Result<Self, String> {
        match std::fs::read_to_string(path) {
            Ok(text) => Self::parse(&text),
            Err(error) if error.kind() == ErrorKind::NotFound => Ok(Self::default()),
            Err(error) => Err(error.to_string()),
        }
    }

    fn parse(text: &str) -> Result<Self, String> {
        let settings: Self = toml::from_str(text).map_err(|error| error.to_string())?;
        let (font, window) = (&settings.font, &settings.window);
        let (background, effects) = (&settings.background, &settings.effects);
        for (name, value, range) in [
            ("font size", font.size, FONT_SIZE_RANGE),
            ("font weight", font.weight, WEIGHT_RANGE),
            ("font bold_weight", font.bold_weight, WEIGHT_RANGE),
            ("font line_height", font.line_height, LINE_HEIGHT_RANGE),
            (
                "font letter_spacing",
                font.letter_spacing,
                LETTER_SPACING_RANGE,
            ),
            ("window padding", window.padding, PADDING_RANGE),
            ("window rounding", window.rounding, ROUNDING_RANGE),
            ("window gap", window.gap, GAP_RANGE),
            (
                "window title_bar_height",
                window.title_bar_height,
                TITLE_BAR_RANGE,
            ),
            (
                "window title_bar_opacity",
                window.title_bar_opacity,
                PART_RANGE,
            ),
            ("background opacity", background.opacity, PART_RANGE),
            ("background blur", background.blur, PART_RANGE),
            ("glass opacity", settings.glass.opacity, PART_RANGE),
            ("glow", effects.glow, PART_RANGE),
            ("scanlines", effects.scanlines, PART_RANGE),
            ("curvature", effects.curvature, PART_RANGE),
        ] {
            if !range.contains(&value) {
                let (min, max) = range.into_inner();
                return Err(format!("{name} must be from {min} to {max}, not {value}"));
            }
        }
        Ok(settings)
    }

    pub fn has_title_bar_color(&self) -> bool {
        self.colors.contains_key(&Name::TitleBar)
    }

    pub fn palette(&self) -> Palette {
        let mut palette = self.theme.palette();
        for (name, color) in &self.colors {
            palette.set(*name, color.0);
            // The cursor matches the text, unless it is set too, which comes later in the map.
            if *name == Name::Foreground {
                palette.set(Name::Cursor, color.0);
            }
            if *name == Name::Background {
                palette.set(Name::TitleBar, color.0);
            }
        }
        palette
    }
}

pub fn path() -> PathBuf {
    let home = std::env::home_dir().unwrap_or_default();
    home.join(".remy").join("window.toml")
}

/// Creates the settings file if there is none, so there is something to edit.
pub fn create(path: &Path) -> io::Result<()> {
    if let Some(folder) = path.parent() {
        std::fs::create_dir_all(folder)?;
    }
    match std::fs::File::create_new(path) {
        Ok(mut file) => file.write_all(TEMPLATE.as_bytes()),
        Err(error) if error.kind() == ErrorKind::AlreadyExists => Ok(()),
        Err(error) => Err(error),
    }
}

/// Changes one setting in the file, and leaves the rest of it as it is.
pub fn change(path: &Path, change: &Change) -> Result<(), String> {
    let write = || {
        create(path)?;
        let text = change.apply(&std::fs::read_to_string(path)?)?;
        // Not written in place, which would lose the settings if the disk is full.
        let new = path.with_extension("toml.new");
        std::fs::write(&new, text)?;
        std::fs::rename(&new, path)?;
        Ok(())
    };
    write().map_err(|error: crate::Error| error.to_string())
}

impl Change {
    /// `table` is empty for the settings at the top of the file.
    pub fn number(table: &'static str, key: &'static str, value: f32) -> Self {
        Self(vec![(table, key, NewValue::Number(value))])
    }

    pub fn text(table: &'static str, key: &'static str, value: impl Into<String>) -> Self {
        Self(vec![(table, key, NewValue::Text(value.into()))])
    }

    pub fn and(mut self, other: Self) -> Self {
        self.0.extend(other.0);
        self
    }

    fn apply(&self, text: &str) -> Result<String, String> {
        // With a mistake in the file, there is no telling what it should become.
        Settings::parse(text)?;
        let mut text = text.to_owned();
        for (table, key, value) in &self.0 {
            let value = match value {
                // Through text, because 0.6 as an f32 is 0.6000000238418579 as an f64.
                NewValue::Number(number) => {
                    Value::from(number.to_string().parse::<f64>().unwrap_or_default())
                }
                NewValue::Text(text) => Value::from(text),
            };
            text = set(&text, table, key, value)?;
        }
        Settings::parse(&text)?;
        Ok(text)
    }
}

/// Changes one setting in the text of the settings file.
fn set(text: &str, table: &str, key: &str, mut value: Value) -> Result<String, String> {
    let is_set = |document: &DocumentMut| {
        if table.is_empty() {
            return document.contains_key(key);
        }
        document
            .get(table)
            .is_some_and(|table| table.get(key).is_some())
    };
    let parse = |text: &str| text.parse::<DocumentMut>();
    let mut document = parse(text).map_err(|error| error.to_string())?;
    // The template has a commented-out line for each setting, which is the best place for it.
    if !is_set(&document) {
        for (start, _) in text.match_indices(&format!("\n#{key} = ")) {
            let mut text = text.to_owned();
            text.remove(start + 1);
            // Other tables can have a setting with the same name.
            if let Ok(uncommented) = parse(&text)
                && is_set(&uncommented)
            {
                document = uncommented;
                break;
            }
        }
    }
    let item = if table.is_empty() {
        &mut document[key]
    } else {
        &mut document.entry(table).or_insert(toml_edit::table())[key]
    };
    if let Some(old) = item.as_value() {
        *value.decor_mut() = old.decor().clone(); // A comment after it, for example.
    }
    *item = Item::Value(value);
    Ok(document.to_string())
}

/// Calls `on_change` from another thread, for the rest of the program, whenever a file in
/// `folder` changes. Watching the folder also catches editors that save by replacing the file.
pub fn watch(folder: &Path, on_change: impl Fn() + Send + 'static) -> io::Result<()> {
    let folder: Vec<u16> = folder.as_os_str().encode_wide().chain([0]).collect();
    let changes =
        FILE_NOTIFY_CHANGE_FILE_NAME | FILE_NOTIFY_CHANGE_LAST_WRITE | FILE_NOTIFY_CHANGE_SIZE;
    // SAFETY: the path ends in a zero and outlives the call.
    let handle = unsafe { FindFirstChangeNotificationW(folder.as_ptr(), 0, changes) };
    if handle == INVALID_HANDLE_VALUE {
        return Err(io::Error::last_os_error());
    }
    let handle = handle as usize; // A raw pointer can't move to another thread.
    std::thread::spawn(move || {
        let handle = handle as HANDLE;
        // Each wait is set up again before the file is read, so no change is missed.
        // SAFETY: the handle is never closed, and only this thread uses it.
        while unsafe {
            WaitForSingleObject(handle, INFINITE) == WAIT_OBJECT_0
                && FindNextChangeNotification(handle) != 0
        } {
            // Editors empty the file before they write it.
            std::thread::sleep(Duration::from_millis(50));
            on_change();
        }
    });
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::sync::mpsc;

    use super::*;

    #[test]
    fn template_lists_the_defaults() {
        assert_eq!(Settings::parse(TEMPLATE), Ok(Settings::default()));
        // Setting lines have no space after the #, unlike the comments.
        let uncommented: String = TEMPLATE
            .lines()
            .map(|line| match line.strip_prefix('#') {
                Some(setting) if !setting.starts_with(' ') => format!("{setting}\n"),
                _ => format!("{line}\n"),
            })
            .collect();
        let mut settings = Settings::parse(&uncommented).unwrap();
        assert_eq!(settings.colors.len(), 22);
        for (name, color) in std::mem::take(&mut settings.colors) {
            let mut palette = Theme::default().palette();
            let before = palette.get(name);
            palette.set(name, color.0);
            assert_eq!(palette.get(name), before, "{name:?}");
        }
        assert_eq!(settings, Settings::default());
    }

    #[test]
    fn colors_replace_the_theme() {
        let text = "\u{feff}theme = \"amber\"\r\n[colors]\r\nbright_red = \"#010203\"";
        let palette = Settings::parse(text).unwrap().palette();
        let amber = Theme::Amber.palette();
        assert_eq!(
            palette.get(Name::BrightRed),
            egui::Color32::from_rgb(1, 2, 3)
        );
        assert_eq!(palette.get(Name::Red), amber.get(Name::Red));

        let palette = |text| Settings::parse(text).unwrap().palette();
        let one = palette("colors.foreground = \"#010203\"");
        assert_eq!(one.get(Name::Cursor), one.get(Name::Foreground));
        let both = palette("colors = { cursor = \"#040506\", foreground = \"#010203\" }");
        assert_eq!(both.get(Name::Cursor), egui::Color32::from_rgb(4, 5, 6));
    }

    #[test]
    fn mistakes_are_explained() {
        for (text, message) in [
            ("[effects]\nglow = 2", "glow must be from 0 to 1, not 2"),
            ("[effects]\nglow = nan", "glow must be from 0 to 1"),
            ("[font]\nsize = 0", "font size must be from 6 to 72"),
            ("[colors]\nred = \"red\"", "\"red\" is not a color like"),
            ("[colors]\nrde = \"#ff0000\"", "unknown variant `rde`"),
            ("\nthem = \"amber\"", "line 2"),
        ] {
            let error = Settings::parse(text).unwrap_err();
            assert!(error.contains(message), "{error}");
        }
    }

    #[test]
    fn changes_keep_the_rest_of_the_file() {
        for theme in Theme::ALL {
            let text = Change::text("", "theme", theme.name())
                .apply(TEMPLATE)
                .unwrap();
            let line = format!("\ntheme = \"{}\"", theme.name());
            assert_eq!(text, TEMPLATE.replace("\n#theme = \"green\"", &line));
            assert_eq!(Settings::parse(&text).unwrap().theme, theme);
        }
        let changes = [
            Change::number("font", "size", 16.0),
            Change::number("effects", "glow", 0.6),
            Change::number("effects", "scanlines", 0.0),
            Change::number("effects", "curvature", 1.0),
        ];
        // An empty file, the template, and other ways to write the same settings.
        for text in [
            "",
            TEMPLATE,
            "font.size = 9\neffects = { glow = 0.1 }",
            "[colors]\n#size = 15\n#glow = 0.5\n",
        ] {
            let mut text = text.to_owned();
            for change in &changes {
                text = change.apply(&text).unwrap();
            }
            let settings = Settings::parse(&text).unwrap();
            let effects = Effects {
                glow: 0.6,
                scanlines: 0.0,
                curvature: 1.0,
            };
            assert_eq!((settings.font.size, settings.effects), (16.0, effects));
        }

        let text = "[effects] # mine\nglow = 0.1 # low\n\n# end\n";
        let changed = Change::number("effects", "glow", 0.6).apply(text).unwrap();
        assert_eq!(changed, text.replace("0.1", "0.6"));
        assert!(
            Change::number("effects", "glow", 0.6)
                .apply("theme = \"red\"")
                .is_err()
        );
    }

    #[test]
    fn a_change_can_set_several_tables() {
        let change = Change::number("glass", "opacity", 0.3)
            .and(Change::text("background", "image", r"C:\a\b.png"))
            .and(Change::text("window", "style", "modern"));
        for text in ["", TEMPLATE] {
            let settings = Settings::parse(&change.apply(text).unwrap()).unwrap();
            // Both tables have an `opacity`.
            assert_eq!(settings.glass.opacity, 0.3);
            assert_eq!(settings.background.opacity, Background::default().opacity);
            assert_eq!(settings.background.image, r"C:\a\b.png");
            assert_eq!(settings.window.style, Style::Modern);
        }
        assert!(Change::text("window", "style", "odd").apply("").is_err());
    }

    #[test]
    fn creates_and_watches_the_file() {
        let folder = std::env::temp_dir().join(format!("remy-settings-{}", std::process::id()));
        let path = folder.join("window.toml");
        create(&path).unwrap();
        assert_eq!(Settings::load(&path), Ok(Settings::default()));

        let (tx, rx) = mpsc::channel();
        watch(&folder, move || tx.send(()).unwrap_or_default()).unwrap();
        std::fs::write(&path, "theme = \"ice\"").unwrap();
        rx.recv_timeout(Duration::from_secs(10)).unwrap();
        create(&path).unwrap(); // Leaves the file alone.
        assert_eq!(Settings::load(&path).unwrap().theme, Theme::Ice);

        std::fs::remove_dir_all(&folder).unwrap();
    }
}
