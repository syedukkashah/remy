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
pub const FONT_SIZE_RANGE: RangeInclusive<f32> = 6.0..=72.0;
pub const EFFECT_RANGE: RangeInclusive<f32> = 0.0..=1.0;

/// Written on the first run. Every setting is commented out, so later defaults still apply.
const TEMPLATE: &str = include_str!("window.toml");

#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(default, deny_unknown_fields)]
pub struct Settings {
    pub theme: Theme,
    colors: BTreeMap<Name, Hex>,
    pub font: Font,
    pub effects: Effects,
}

#[derive(Clone, Debug, Deserialize, PartialEq)]
#[serde(default, deny_unknown_fields)]
pub struct Font {
    pub family: String,
    pub size: f32,
}

impl Default for Font {
    fn default() -> Self {
        Self {
            family: DEFAULT_FONT.into(),
            size: 15.0,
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

/// A new value for a setting, from the command palette.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Change {
    Theme(Theme),
    FontSize(f32),
    Glow(f32),
    Scanlines(f32),
    Curvature(f32),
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
        let effects = &settings.effects;
        for (name, value, range) in [
            ("font size", settings.font.size, FONT_SIZE_RANGE),
            ("glow", effects.glow, EFFECT_RANGE),
            ("scanlines", effects.scanlines, EFFECT_RANGE),
            ("curvature", effects.curvature, EFFECT_RANGE),
        ] {
            if !range.contains(&value) {
                let (min, max) = range.into_inner();
                return Err(format!("{name} must be from {min} to {max}, not {value}"));
            }
        }
        Ok(settings)
    }

    pub fn palette(&self) -> Palette {
        let mut palette = self.theme.palette();
        for (name, color) in &self.colors {
            palette.set(*name, color.0);
            // The cursor matches the text, unless it is set too, which comes later in the map.
            if *name == Name::Foreground {
                palette.set(Name::Cursor, color.0);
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
pub fn change(path: &Path, change: Change) -> Result<(), String> {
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
    fn apply(self, text: &str) -> Result<String, String> {
        // With a mistake in the file, there is no telling what it should become.
        Settings::parse(text)?;
        // Through text, because 0.6 as an f32 is 0.6000000238418579 as an f64.
        let number = |value: f32| Value::from(value.to_string().parse::<f64>().unwrap_or_default());
        let (table, key, mut value) = match self {
            Self::Theme(theme) => (None, "theme", Value::from(theme.name())),
            Self::FontSize(size) => (Some("font"), "size", number(size)),
            Self::Glow(glow) => (Some("effects"), "glow", number(glow)),
            Self::Scanlines(scanlines) => (Some("effects"), "scanlines", number(scanlines)),
            Self::Curvature(curvature) => (Some("effects"), "curvature", number(curvature)),
        };
        let is_set = |document: &DocumentMut| match table {
            Some(table) => document
                .get(table)
                .is_some_and(|table| table.get(key).is_some()),
            None => document.contains_key(key),
        };
        let parse = |text: &str| text.parse::<DocumentMut>();
        let mut document = parse(text).map_err(|error| error.to_string())?;
        // The template has a commented-out line for each setting, which is the best place for it.
        if !is_set(&document)
            && let Some(line) = text.find(&format!("\n#{key} = "))
        {
            let mut text = text.to_owned();
            text.remove(line + 1);
            // Unless it has moved to some other table.
            if let Ok(uncommented) = parse(&text)
                && is_set(&uncommented)
            {
                document = uncommented;
            }
        }
        let item = match table {
            Some(table) => &mut document.entry(table).or_insert(toml_edit::table())[key],
            None => &mut document[key],
        };
        if let Some(old) = item.as_value() {
            *value.decor_mut() = old.decor().clone(); // A comment after it, for example.
        }
        *item = Item::Value(value);
        Ok(document.to_string())
    }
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
        assert_eq!(settings.colors.len(), 20);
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
            let text = Change::Theme(theme).apply(TEMPLATE).unwrap();
            let line = format!("\ntheme = \"{}\"", theme.name());
            assert_eq!(text, TEMPLATE.replace("\n#theme = \"green\"", &line));
            assert_eq!(Settings::parse(&text).unwrap().theme, theme);
        }
        let changes = [
            Change::FontSize(16.0),
            Change::Glow(0.6),
            Change::Scanlines(0.0),
            Change::Curvature(1.0),
        ];
        // An empty file, the template, and other ways to write the same settings.
        for text in [
            "",
            TEMPLATE,
            "font.size = 9\neffects = { glow = 0.1 }",
            "[colors]\n#size = 15\n#glow = 0.5\n",
        ] {
            let mut text = text.to_owned();
            for change in changes {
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
        let changed = Change::Glow(0.6).apply(text).unwrap();
        assert_eq!(changed, text.replace("0.1", "0.6"));
        assert!(Change::Glow(0.6).apply("theme = \"red\"").is_err());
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
