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
    /// Marks what is active in the modern style.
    Accent,
    /// Matches the background, unless it is set.
    TitleBar,
}

#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum Theme {
    #[default]
    Green,
    Amber,
    Ice,
    Plain,
    Midnight,
    Carbon,
    Moss,
    Sakura,
    Lagoon,
    Ember,
}

impl Theme {
    pub const ALL: [Self; 10] = [
        Self::Green,
        Self::Amber,
        Self::Ice,
        Self::Plain,
        Self::Midnight,
        Self::Carbon,
        Self::Moss,
        Self::Sakura,
        Self::Lagoon,
        Self::Ember,
    ];

    /// As in the settings file.
    pub fn name(self) -> &'static str {
        match self {
            Self::Green => "green",
            Self::Amber => "amber",
            Self::Ice => "ice",
            Self::Plain => "plain",
            Self::Midnight => "midnight",
            Self::Carbon => "carbon",
            Self::Moss => "moss",
            Self::Sakura => "sakura",
            Self::Lagoon => "lagoon",
            Self::Ember => "ember",
        }
    }

    pub fn palette(self) -> Palette {
        // Four rows: normal, bright, then foreground, background, cursor, selection
        // and accent.
        #[rustfmt::skip]
        let colors = match self {
            Self::Green => [
                0x16241a, 0xf0625d, 0x4fd66b, 0xe8b84a, 0x5aa9f0, 0xc98af0, 0x4fd0c4, 0xc4d8c8,
                0x5f7a66, 0xff8a80, 0x86ff9e, 0xffd977, 0x8cc8ff, 0xe2b0ff, 0x86f2e6, 0xf2fff5,
                0x8cf5a2, 0x07100a, 0x8cf5a2, 0x1f5a34, 0x8cf5a2,
            ],
            Self::Amber => [
                0x2a1c0c, 0xf0705a, 0xb8c850, 0xffc640, 0x8fb0d8, 0xe094b4, 0x96ccb0, 0xe4cca4,
                0x8a6c44, 0xff9478, 0xd6e678, 0xffdc80, 0xb4d0f4, 0xf8b8d0, 0xb8ecd0, 0xfff4e0,
                0xffb642, 0x120a03, 0xffb642, 0x6a4210, 0xffb642,
            ],
            Self::Ice => [
                0x162030, 0xf0707c, 0x68d4a0, 0xe8c878, 0x60a8f8, 0xb494f4, 0x5cd4ec, 0xc4d4e4,
                0x60748c, 0xff949c, 0x90f0c0, 0xffe09c, 0x94c8ff, 0xd0b8ff, 0x94ecff, 0xf4faff,
                0xa4dcff, 0x060c14, 0xa4dcff, 0x1c4a70, 0xa4dcff,
            ],
            Self::Plain => [
                0x1c1c1c, 0xe06c6c, 0x7cc47c, 0xd8b468, 0x6ca4e8, 0xbc8cdc, 0x64c0c8, 0xcccccc,
                0x767676, 0xff9090, 0xa0e8a0, 0xf4d48c, 0x98c4ff, 0xdcb0f8, 0x90e4ec, 0xffffff,
                0xd8d8d8, 0x0c0c0c, 0xd8d8d8, 0x404858, 0xd8d8d8,
            ],
            Self::Midnight => [
                0x1b1c26, 0xf2727f, 0x6fd39b, 0xe9c46f, 0x7c9cff, 0xb58cff, 0x62cfe0, 0xc9cbd8,
                0x6b6e82, 0xff95a0, 0x95eab9, 0xffdc93, 0xa3baff, 0xcfb2ff, 0x92e6f2, 0xf7f7fb,
                0xe4e4ec, 0x0b0b11, 0xe4e4ec, 0x30335a, 0x8088ff,
            ],
            Self::Carbon => [
                0x1f1f1f, 0xf07178, 0x7fd1a0, 0xe5c07b, 0x6cb0ff, 0xc792ea, 0x6fd0d8, 0xc8c8c8,
                0x707070, 0xff9aa0, 0xa6e8bf, 0xffdc9c, 0x9dcbff, 0xdfb8f7, 0x9fe8ee, 0xffffff,
                0xededed, 0x0a0a0a, 0xededed, 0x2c3a4e, 0x4c9dff,
            ],
            Self::Moss => [
                0x1e241b, 0xf0716a, 0xa3d65c, 0xe6c95a, 0x7fb4d8, 0xd08fd0, 0x7cc9b0, 0xc9d1c0,
                0x747d6b, 0xff968e, 0xc3f07c, 0xffe482, 0xa6d3f2, 0xeab2ea, 0xa5e8d2, 0xf6faf0,
                0xe3e8dc, 0x0d110c, 0xc3f07c, 0x35452a, 0xa8e05f,
            ],
            Self::Sakura => [
                0x261a24, 0xff6f8f, 0x8fd6a5, 0xf2c98a, 0x8fb0ff, 0xf08fd0, 0x86d3e0, 0xd8c8d2,
                0x86707f, 0xff9bb2, 0xb3efc4, 0xffe0ae, 0xb5caff, 0xffb5e4, 0xaeeaf4, 0xfff5fa,
                0xf3e4ec, 0x120b11, 0xffa3c4, 0x56304a, 0xff8fb8,
            ],
            Self::Lagoon => [
                0x14232a, 0xf47c7c, 0x5fd6a8, 0xe8cd7a, 0x5fb2f0, 0xa99bf5, 0x45d5d0, 0xbfd2d6,
                0x5f7b84, 0xffa09c, 0x8cf0c8, 0xffe5a0, 0x93cfff, 0xcabfff, 0x82f2ec, 0xf2fdff,
                0xdcebee, 0x071014, 0x5eead4, 0x17434a, 0x2dd4bf,
            ],
            Self::Ember => [
                0x281a14, 0xff6b57, 0xa9cf6d, 0xffbf5c, 0x86aee0, 0xe08fb8, 0x7fcbbd, 0xdccdc2,
                0x8a7468, 0xff947f, 0xcbea95, 0xffd98c, 0xafcdf5, 0xf8b5d3, 0xa9e8dc, 0xfff6ef,
                0xf2e6dd, 0x120c09, 0xff9a5c, 0x5a3420, 0xff8a4c,
            ],
        };
        let mut palette = [rgb(0); 22];
        for (color, value) in palette.iter_mut().zip(colors) {
            *color = rgb(value);
        }
        palette[Name::TitleBar as usize] = palette[Name::Background as usize];
        Palette(palette)
    }
}

/// One color for each `Name`.
#[derive(Clone, Copy)]
pub struct Palette([Rgb; 22]);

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

    /// The foreground at part of its strength, for the quiet parts of the modern style.
    pub fn tint(&self, part: f32) -> Color32 {
        self.get(Name::Foreground).gamma_multiply(part)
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
