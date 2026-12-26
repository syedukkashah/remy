//! The settings file, `~/.remy/window.toml`.

use std::collections::BTreeMap;
use std::io::{self, ErrorKind, Write};
use std::os::windows::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::time::Duration;

use alacritty_terminal::vte::ansi::Rgb;
use serde::Deserialize;
use windows_sys::Win32::Foundation::{HANDLE, INVALID_HANDLE_VALUE, WAIT_OBJECT_0};
use windows_sys::Win32::Storage::FileSystem::{
    FILE_NOTIFY_CHANGE_FILE_NAME, FILE_NOTIFY_CHANGE_LAST_WRITE, FILE_NOTIFY_CHANGE_SIZE,
    FindFirstChangeNotificationW, FindNextChangeNotification,
};
use windows_sys::Win32::System::Threading::{INFINITE, WaitForSingleObject};

use crate::colors::{Name, Palette, Theme};

pub const DEFAULT_FONT: &str = "Cascadia Mono";

/// Written on the first run. Every setting is commented out, so later defaults still apply.
const TEMPLATE: &str = include_str!("window.toml");

#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(default, deny_unknown_fields)]
pub struct Settings {
    theme: Theme,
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
        for (name, value, min, max) in [
            ("font size", settings.font.size, 6.0, 72.0),
            ("glow", effects.glow, 0.0, 1.0),
            ("scanlines", effects.scanlines, 0.0, 1.0),
            ("curvature", effects.curvature, 0.0, 1.0),
        ] {
            if !(min..=max).contains(&value) {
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
