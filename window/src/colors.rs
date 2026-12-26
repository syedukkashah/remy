//! The color palette, and how cell colors map to it.

use alacritty_terminal::term::cell::Flags;
use alacritty_terminal::term::color::Colors;
use alacritty_terminal::vte::ansi::{Color, NamedColor, Rgb};
use egui::Color32;
use serde::Deserialize;

/// The colors a theme or the settings file can set. The first 16 are the ANSI colors, in order.
#[derive(Clone, Copy, Debug, Deserialize, Eq, Ord, PartialEq, PartialOrd)]
#[serde(rename_all = "snake_case")]
pub enum Name {
    Black,
    Red,
    Green,
    Yellow,
    Blue,
    Magenta,
    Cyan,
    White,
    BrightBlack,
    BrightRed,
    BrightGreen,
    BrightYellow,
    BrightBlue,
    BrightMagenta,
    BrightCyan,
    BrightWhite,
    Foreground,
    Background,
    Cursor,
    Selection,
}

#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum Theme {
    #[default]
    Green,
    Amber,
    Ice,
    Plain,
}

impl Theme {
    pub const ALL: [Self; 4] = [Self::Green, Self::Amber, Self::Ice, Self::Plain];

    /// As in the settings file.
    pub fn name(self) -> &'static str {
        match self {
            Self::Green => "green",
            Self::Amber => "amber",
            Self::Ice => "ice",
            Self::Plain => "plain",
        }
    }

    pub fn palette(self) -> Palette {
        // Four rows: normal, bright, then foreground, background, cursor and selection.
        #[rustfmt::skip]
        let colors = match self {
            Self::Green => [
                0x16241a, 0xf0625d, 0x4fd66b, 0xe8b84a, 0x5aa9f0, 0xc98af0, 0x4fd0c4, 0xc4d8c8,
                0x5f7a66, 0xff8a80, 0x86ff9e, 0xffd977, 0x8cc8ff, 0xe2b0ff, 0x86f2e6, 0xf2fff5,
                0x8cf5a2, 0x07100a, 0x8cf5a2, 0x1f5a34,
            ],
            Self::Amber => [
                0x2a1c0c, 0xf0705a, 0xb8c850, 0xffc640, 0x8fb0d8, 0xe094b4, 0x96ccb0, 0xe4cca4,
                0x8a6c44, 0xff9478, 0xd6e678, 0xffdc80, 0xb4d0f4, 0xf8b8d0, 0xb8ecd0, 0xfff4e0,
                0xffb642, 0x120a03, 0xffb642, 0x6a4210,
            ],
            Self::Ice => [
                0x162030, 0xf0707c, 0x68d4a0, 0xe8c878, 0x60a8f8, 0xb494f4, 0x5cd4ec, 0xc4d4e4,
                0x60748c, 0xff949c, 0x90f0c0, 0xffe09c, 0x94c8ff, 0xd0b8ff, 0x94ecff, 0xf4faff,
                0xa4dcff, 0x060c14, 0xa4dcff, 0x1c4a70,
            ],
            Self::Plain => [
                0x1c1c1c, 0xe06c6c, 0x7cc47c, 0xd8b468, 0x6ca4e8, 0xbc8cdc, 0x64c0c8, 0xcccccc,
                0x767676, 0xff9090, 0xa0e8a0, 0xf4d48c, 0x98c4ff, 0xdcb0f8, 0x90e4ec, 0xffffff,
                0xd8d8d8, 0x0c0c0c, 0xd8d8d8, 0x404858,
            ],
        };
        Palette(colors.map(rgb))
    }
}

/// One color for each `Name`.
#[derive(Clone, Copy)]
pub struct Palette([Rgb; 20]);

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

impl Palette {
    pub fn get(&self, name: Name) -> Color32 {
        to_egui(self.0[name as usize])
    }

    pub fn set(&mut self, name: Name, color: Rgb) {
        self.0[name as usize] = color;
    }

    /// The color at a terminal color index, where a program may have replaced it.
    pub fn lookup(&self, index: usize, replaced: &Colors) -> Rgb {
        if let Some(color) = replaced[index] {
            return color;
        }
        const DIM_BLACK: usize = NamedColor::DimBlack as usize;
        const DIM_WHITE: usize = NamedColor::DimWhite as usize;
        match index {
            0..16 => self.0[index],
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
            DIM_BLACK..=DIM_WHITE => dim(self.lookup(index - DIM_BLACK, replaced)),
            _ if index == NamedColor::Background as usize => self.0[Name::Background as usize],
            _ if index == NamedColor::Cursor as usize => self.0[Name::Cursor as usize],
            _ if index == NamedColor::DimForeground as usize => {
                dim(self.0[Name::Foreground as usize])
            }
            _ => self.0[Name::Foreground as usize],
        }
    }

    pub fn named(&self, color: NamedColor, replaced: &Colors) -> Color32 {
        to_egui(self.lookup(color as usize, replaced))
    }

    /// The foreground and background to draw a cell with.
    pub fn cell(
        &self,
        fg: Color,
        bg: Color,
        flags: Flags,
        replaced: &Colors,
    ) -> (Color32, Color32) {
        let resolve = |color| match color {
            Color::Named(name) => self.lookup(name as usize, replaced),
            Color::Indexed(index) => self.lookup(index.into(), replaced),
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
}

fn to_egui(color: Rgb) -> Color32 {
    Color32::from_rgb(color.r, color.g, color.b)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn color_cube_and_overrides() {
        let palette = Theme::Green.palette();
        let mut replaced = Colors::default();
        assert_eq!(palette.lookup(16, &replaced), rgb(0x000000));
        assert_eq!(palette.lookup(208, &replaced), rgb(0xff8700));
        assert_eq!(palette.lookup(255, &replaced), rgb(0xeeeeee));
        assert_eq!(
            palette.lookup(NamedColor::DimRed as usize, &replaced),
            dim(rgb(0xf0625d))
        );
        replaced[1] = Some(rgb(0x123456));
        assert_eq!(palette.lookup(1, &replaced), rgb(0x123456));
    }
}
