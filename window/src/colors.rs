//! The color palette, and how cell colors map to it.

use alacritty_terminal::term::cell::Flags;
use alacritty_terminal::term::color::Colors;
use alacritty_terminal::vte::ansi::{Color, NamedColor, Rgb};
use egui::Color32;

const FOREGROUND: Rgb = rgb(0x8cf5a2);
const BACKGROUND: Rgb = rgb(0x07100a);
pub const SELECTION: Color32 = Color32::from_rgb(0x1f, 0x5a, 0x34);

const ANSI: [Rgb; 16] = [
    rgb(0x16241a),
    rgb(0xf0625d),
    rgb(0x4fd66b),
    rgb(0xe8b84a),
    rgb(0x5aa9f0),
    rgb(0xc98af0),
    rgb(0x4fd0c4),
    rgb(0xc4d8c8),
    rgb(0x5f7a66),
    rgb(0xff8a80),
    rgb(0x86ff9e),
    rgb(0xffd977),
    rgb(0x8cc8ff),
    rgb(0xe2b0ff),
    rgb(0x86f2e6),
    rgb(0xf2fff5),
];

const fn rgb(hex: u32) -> Rgb {
    Rgb {
        r: (hex >> 16) as u8,
        g: (hex >> 8) as u8,
        b: hex as u8,
    }
}

fn dim(color: Rgb) -> Rgb {
    let dim = |channel: u8| (u16::from(channel) * 2 / 3) as u8;
    Rgb {
        r: dim(color.r),
        g: dim(color.g),
        b: dim(color.b),
    }
}

/// The color at a terminal color index, where a program may have replaced it.
pub fn lookup(index: usize, replaced: &Colors) -> Rgb {
    if let Some(color) = replaced[index] {
        return color;
    }
    const DIM_BLACK: usize = NamedColor::DimBlack as usize;
    const DIM_WHITE: usize = NamedColor::DimWhite as usize;
    match index {
        0..16 => ANSI[index],
        16..232 => {
            let level = |step: usize| if step == 0 { 0 } else { (55 + step * 40) as u8 };
            let index = index - 16;
            Rgb {
                r: level(index / 36),
                g: level(index / 6 % 6),
                b: level(index % 6),
            }
        }
        232..256 => {
            let gray = (8 + (index - 232) * 10) as u8;
            Rgb {
                r: gray,
                g: gray,
                b: gray,
            }
        }
        DIM_BLACK..=DIM_WHITE => dim(lookup(index - DIM_BLACK, replaced)),
        _ if index == NamedColor::Background as usize => BACKGROUND,
        _ if index == NamedColor::DimForeground as usize => dim(FOREGROUND),
        _ => FOREGROUND,
    }
}

pub fn named(color: NamedColor, replaced: &Colors) -> Color32 {
    to_egui(lookup(color as usize, replaced))
}

/// The foreground and background to draw a cell with.
pub fn cell(fg: Color, bg: Color, flags: Flags, replaced: &Colors) -> (Color32, Color32) {
    let resolve = |color| match color {
        Color::Named(name) => lookup(name as usize, replaced),
        Color::Indexed(index) => lookup(index.into(), replaced),
        Color::Spec(rgb) => rgb,
    };
    let (mut fg, mut bg) = (resolve(fg), resolve(bg));
    if flags.contains(Flags::DIM) {
        fg = dim(fg);
    }
    if flags.contains(Flags::INVERSE) {
        std::mem::swap(&mut fg, &mut bg);
    }
    if flags.contains(Flags::HIDDEN) {
        fg = bg;
    }
    (to_egui(fg), to_egui(bg))
}

fn to_egui(color: Rgb) -> Color32 {
    Color32::from_rgb(color.r, color.g, color.b)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn color_cube_and_overrides() {
        let mut replaced = Colors::default();
        assert_eq!(lookup(16, &replaced), rgb(0x000000));
        assert_eq!(lookup(208, &replaced), rgb(0xff8700));
        assert_eq!(lookup(255, &replaced), rgb(0xeeeeee));
        assert_eq!(lookup(NamedColor::DimRed as usize, &replaced), dim(ANSI[1]));
        replaced[1] = Some(rgb(0x123456));
        assert_eq!(lookup(1, &replaced), rgb(0x123456));
    }
}
