//! Turns key presses into commands for the window, or the bytes a terminal program expects.

use winit::keyboard::{Key, ModifiersState, NamedKey};

use crate::settings::Change;
use crate::splits::{Axis, Direction};

/// What a shortcut or an entry of the command palette does.
#[derive(Clone, Debug, PartialEq)]
pub enum Command {
    NewTab,
    /// Also closes the tab if the pane is the only one in it.
    ClosePane,
    NextTab,
    PreviousTab,
    /// Counts from 0.
    SelectTab(usize),
    Split(Axis),
    Focus(Direction),
    Resize(Direction),
    /// Between remy and PowerShell.
    SwitchShell,
    /// Opens the command palette, or closes it.
    Palette,
    Change(Change),
    /// Asks for a picture for the background.
    ChooseWallpaper,
    OpenSettings,
}

/// The shortcuts are those of Windows Terminal, except for Alt+P.
pub fn command(key: &Key, mods: ModifiersState) -> Option<Command> {
    let direction = match key {
        Key::Named(NamedKey::ArrowLeft) => Some(Direction::Left),
        Key::Named(NamedKey::ArrowRight) => Some(Direction::Right),
        Key::Named(NamedKey::ArrowUp) => Some(Direction::Up),
        Key::Named(NamedKey::ArrowDown) => Some(Direction::Down),
        _ => None,
    };
    let (ctrl, alt, shift) = (mods.control_key(), mods.alt_key(), mods.shift_key());
    match (ctrl, alt, shift, key) {
        (true, false, false, Key::Named(NamedKey::Tab)) => Some(Command::NextTab),
        (true, false, true, Key::Named(NamedKey::Tab)) => Some(Command::PreviousTab),
        (true, false, true, Key::Character(c)) => match c.to_ascii_lowercase().as_str() {
            "p" => Some(Command::Palette),
            "t" => Some(Command::NewTab),
            "w" => Some(Command::ClosePane),
            _ => None,
        },
        (true, true, false, Key::Character(c)) => match c.parse() {
            Ok(number @ 1..=9) => Some(Command::SelectTab(number - 1)),
            _ => None,
        },
        (false, true, true, Key::Character(c)) => match c.as_str() {
            "+" | "=" => Some(Command::Split(Axis::Horizontal)),
            "-" | "_" => Some(Command::Split(Axis::Vertical)),
            _ => None,
        },
        (false, true, true, _) => direction.map(Command::Resize),
        (false, true, false, Key::Character(c)) if c.eq_ignore_ascii_case("p") => {
            Some(Command::SwitchShell)
        }
        (false, true, false, _) => direction.map(Command::Focus),
        _ => None,
    }
}

/// The shortcut of a command, to show to the user.
pub fn shortcut(command: &Command) -> Option<String> {
    let arrow = |direction: &Direction| match direction {
        Direction::Left => "Left",
        Direction::Right => "Right",
        Direction::Up => "Up",
        Direction::Down => "Down",
    };
    let keys = match command {
        Command::NewTab => "Ctrl+Shift+T",
        Command::ClosePane => "Ctrl+Shift+W",
        Command::NextTab => "Ctrl+Tab",
        Command::PreviousTab => "Ctrl+Shift+Tab",
        Command::SelectTab(index @ 0..=8) => return Some(format!("Ctrl+Alt+{}", index + 1)),
        Command::Split(Axis::Horizontal) => "Alt+Shift++",
        Command::Split(Axis::Vertical) => "Alt+Shift+-",
        Command::Focus(direction) => return Some(format!("Alt+{}", arrow(direction))),
        Command::Resize(direction) => return Some(format!("Alt+Shift+{}", arrow(direction))),
        Command::SwitchShell => "Alt+P",
        Command::Palette => "Ctrl+Shift+P",
        Command::SelectTab(_)
        | Command::Change(_)
        | Command::ChooseWallpaper
        | Command::OpenSettings => return None,
    };
    Some(keys.into())
}

/// `text` is what the key types. `app_cursor` is the terminal's cursor key mode.
pub fn encode(
    key: &Key,
    text: Option<&str>,
    mods: ModifiersState,
    app_cursor: bool,
) -> Option<Vec<u8>> {
    let (ctrl, alt) = (mods.control_key(), mods.alt_key());
    let bytes = match key {
        Key::Named(named) => match named {
            NamedKey::Enter => b"\r".to_vec(),
            NamedKey::Escape => b"\x1b".to_vec(),
            NamedKey::Backspace if ctrl => vec![0x08],
            NamedKey::Backspace => vec![0x7f],
            NamedKey::Tab if mods.shift_key() => b"\x1b[Z".to_vec(),
            NamedKey::Tab => b"\t".to_vec(),
            NamedKey::Space if ctrl => vec![0],
            NamedKey::Space => b" ".to_vec(),
            // Function keys carry Alt in their own sequence.
            _ => return function_key(*named, mods, app_cursor),
        },
        Key::Character(typed) if ctrl => control_byte(typed)
            .map(|byte| vec![byte])
            .unwrap_or_else(|| typed.as_bytes().to_vec()),
        _ => text?.as_bytes().to_vec(),
    };
    Some(if alt {
        [b"\x1b", &bytes[..]].concat()
    } else {
        bytes
    })
}

fn control_byte(typed: &str) -> Option<u8> {
    let &[byte] = typed.as_bytes() else {
        return None;
    };
    match byte {
        b'a'..=b'z' | b'A'..=b'Z' | b'[' | b'\\' | b']' | b'^' | b'_' | b'@' => Some(byte & 0x1f),
        b'2' => Some(0),
        b'6' => Some(0x1e),
        b'-' | b'/' => Some(0x1f),
        b'?' => Some(0x7f),
        _ => None,
    }
}

fn function_key(key: NamedKey, mods: ModifiersState, app_cursor: bool) -> Option<Vec<u8>> {
    // Alt+F4 closes the window.
    if key == NamedKey::F4 && mods.alt_key() {
        return None;
    }
    let modifier = 1
        + u8::from(mods.shift_key())
        + 2 * u8::from(mods.alt_key())
        + 4 * u8::from(mods.control_key());
    let letter = |letter: char, ss3: bool| match modifier {
        1 if ss3 => format!("\x1bO{letter}"),
        1 => format!("\x1b[{letter}"),
        _ => format!("\x1b[1;{modifier}{letter}"),
    };
    let number = |number: u8| match modifier {
        1 => format!("\x1b[{number}~"),
        _ => format!("\x1b[{number};{modifier}~"),
    };
    let sequence = match key {
        NamedKey::ArrowUp => letter('A', app_cursor),
        NamedKey::ArrowDown => letter('B', app_cursor),
        NamedKey::ArrowRight => letter('C', app_cursor),
        NamedKey::ArrowLeft => letter('D', app_cursor),
        NamedKey::Home => letter('H', app_cursor),
        NamedKey::End => letter('F', app_cursor),
        NamedKey::F1 => letter('P', true),
        NamedKey::F2 => letter('Q', true),
        NamedKey::F3 => letter('R', true),
        NamedKey::F4 => letter('S', true),
        NamedKey::Insert => number(2),
        NamedKey::Delete => number(3),
        NamedKey::PageUp => number(5),
        NamedKey::PageDown => number(6),
        NamedKey::F5 => number(15),
        NamedKey::F6 => number(17),
        NamedKey::F7 => number(18),
        NamedKey::F8 => number(19),
        NamedKey::F9 => number(20),
        NamedKey::F10 => number(21),
        NamedKey::F11 => number(23),
        NamedKey::F12 => number(24),
        _ => return None,
    };
    Some(sequence.into_bytes())
}

#[cfg(test)]
mod tests {
    use super::*;

    const NONE: ModifiersState = ModifiersState::empty();
    const CTRL: ModifiersState = ModifiersState::CONTROL;
    const ALT: ModifiersState = ModifiersState::ALT;
    const SHIFT: ModifiersState = ModifiersState::SHIFT;

    fn typed(text: &str, mods: ModifiersState) -> Option<Vec<u8>> {
        encode(&Key::Character(text.into()), Some(text), mods, false)
    }

    fn named(key: NamedKey, mods: ModifiersState, app_cursor: bool) -> Option<Vec<u8>> {
        encode(&Key::Named(key), None, mods, app_cursor)
    }

    #[test]
    fn text_keys() {
        assert_eq!(typed("é", NONE).unwrap(), "é".as_bytes());
        assert_eq!(typed("r", CTRL).unwrap(), b"\x12");
        assert_eq!(typed("/", CTRL).unwrap(), b"\x1f");
        assert_eq!(typed("p", ALT).unwrap(), b"\x1bp");
        assert_eq!(named(NamedKey::Space, CTRL, false).unwrap(), b"\0");
        assert_eq!(named(NamedKey::Backspace, NONE, false).unwrap(), b"\x7f");
    }

    #[test]
    fn function_keys() {
        assert_eq!(named(NamedKey::ArrowUp, NONE, false).unwrap(), b"\x1b[A");
        assert_eq!(named(NamedKey::ArrowUp, NONE, true).unwrap(), b"\x1bOA");
        assert_eq!(
            named(NamedKey::ArrowLeft, CTRL, true).unwrap(),
            b"\x1b[1;5D"
        );
        assert_eq!(named(NamedKey::Delete, ALT, false).unwrap(), b"\x1b[3;3~");
        assert_eq!(named(NamedKey::F4, ALT, false), None);
        assert_eq!(named(NamedKey::Shift, NONE, false), None);
    }

    #[test]
    fn shortcuts() {
        let ctrl_shift = CTRL | SHIFT;
        let alt_shift = ALT | SHIFT;
        let typed = |c: &str, mods| command(&Key::Character(c.into()), mods);
        assert_eq!(typed("T", ctrl_shift), Some(Command::NewTab));
        assert_eq!(typed("t", CTRL), None);
        assert_eq!(typed("9", CTRL | ALT), Some(Command::SelectTab(8)));
        assert_eq!(typed("0", CTRL | ALT), None);
        let split = Command::Split(Axis::Vertical);
        assert_eq!(typed("_", alt_shift), Some(split));
        assert_eq!(typed("p", ALT), Some(Command::SwitchShell));
        assert_eq!(typed("p", CTRL | ALT), None);

        let left = |mods| command(&Key::Named(NamedKey::ArrowLeft), mods);
        assert_eq!(left(ALT), Some(Command::Focus(Direction::Left)));
        assert_eq!(left(alt_shift), Some(Command::Resize(Direction::Left)));
        assert_eq!(left(CTRL), None);
        assert_eq!(left(NONE), None);
    }

    #[test]
    fn shown_shortcuts_work() {
        let directions = [
            Direction::Left,
            Direction::Right,
            Direction::Up,
            Direction::Down,
        ];
        let mut commands = vec![
            Command::NewTab,
            Command::ClosePane,
            Command::NextTab,
            Command::PreviousTab,
            Command::SelectTab(0),
            Command::SelectTab(8),
            Command::Split(Axis::Horizontal),
            Command::Split(Axis::Vertical),
            Command::SwitchShell,
            Command::Palette,
        ];
        commands.extend(directions.map(Command::Focus));
        commands.extend(directions.map(Command::Resize));
        for expected in commands {
            let shown = shortcut(&expected).unwrap();
            let (mut mods, mut rest) = (NONE, shown.as_str());
            for (name, modifier) in [("Ctrl+", CTRL), ("Alt+", ALT), ("Shift+", SHIFT)] {
                if let Some(after) = rest.strip_prefix(name) {
                    mods |= modifier;
                    rest = after;
                }
            }
            let key = match rest {
                "Tab" => Key::Named(NamedKey::Tab),
                "Left" => Key::Named(NamedKey::ArrowLeft),
                "Right" => Key::Named(NamedKey::ArrowRight),
                "Up" => Key::Named(NamedKey::ArrowUp),
                "Down" => Key::Named(NamedKey::ArrowDown),
                text => Key::Character(text.into()),
            };
            assert_eq!(command(&key, mods), Some(expected), "{shown}");
        }
        assert_eq!(shortcut(&Command::SelectTab(9)), None);
    }
}
