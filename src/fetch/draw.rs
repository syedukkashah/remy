//! Turns colors into characters.

use std::fmt::Write;

use serde::Deserialize;

use remy_picture::Picture;

use super::art::{Color, color_at};

#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum Style {
    /// Letters and signs, from faint to dense.
    #[default]
    Ascii,
    /// Small dots, eight to a character.
    Braille,
    /// Two solid colors to a character.
    Blocks,
}

/// Which way the user's own colors go.
#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum Direction {
    /// From dark parts to bright ones.
    #[default]
    Light,
    Down,
    Across,
}

pub struct Look<'a> {
    pub style: Style,
    /// For the ASCII style, from faint to dense.
    pub characters: &'a [char],
    /// Whether the ASCII style follows the outlines.
    pub edges: bool,
    /// Instead of the picture's own. Empty for those.
    pub colors: &'a [Color],
    pub direction: Direction,
}

/// One `String` for each line, all `width` characters wide.
pub fn draw(picture: &Picture, look: &Look, width: usize, height: usize) -> Vec<String> {
    // Characters are about twice as tall as wide.
    let reach = width as f32 / (2 * height) as f32;
    (0..height)
        .map(|row| {
            let mut line = Line::default();
            for column in 0..width {
                // Two wide and four high, like the dots of braille.
                let samples: [[Color; 2]; 4] = std::array::from_fn(|down| {
                    std::array::from_fn(|across| {
                        let x = (column as f32 + 0.25 + 0.5 * across as f32) / width as f32;
                        let y = (row as f32 + 0.125 + 0.25 * down as f32) / height as f32;
                        let (x, y) = (x * 2.0 - 1.0, y * 2.0 - 1.0);
                        recolor(color_at(picture, x * reach, y, reach), look, x, y)
                    })
                });
                match look.style {
                    Style::Ascii => ascii(&mut line, &samples, look),
                    Style::Braille => braille(&mut line, &samples, row, column),
                    Style::Blocks => blocks(&mut line, &samples),
                }
            }
            line.finish()
        })
        .collect()
}

fn light([red, green, blue]: Color) -> f32 {
    // Half by eye, half by the strongest channel, so that deep blues and reds are not lost.
    let seen = 0.3 * red + 0.59 * green + 0.11 * blue;
    ((seen + red.max(green).max(blue)) / 2.0).clamp(0.0, 1.0)
}

fn recolor(color: Color, look: &Look, x: f32, y: f32) -> Color {
    let Some(last) = look.colors.len().checked_sub(1) else {
        return color;
    };
    let light = light(color);
    let part = match look.direction {
        Direction::Light => light,
        Direction::Down => (y + 1.0) / 2.0,
        Direction::Across => (x + 1.0) / 2.0,
    };
    let place = part.clamp(0.0, 1.0) * last as f32;
    let (from, to) = (place as usize, (place as usize + 1).min(last));
    std::array::from_fn(|i| {
        let (from, to) = (look.colors[from][i], look.colors[to][i]);
        (from + (to - from) * place.fract()) * light.sqrt()
    })
}

fn average<'a>(colors: impl IntoIterator<Item = &'a Color>) -> Color {
    let (mut sum, mut count) = ([0.0; 3], 0.0_f32);
    for color in colors {
        for (sum, value) in sum.iter_mut().zip(color) {
            *sum += value;
        }
        count += 1.0;
    }
    sum.map(|value| value / count.max(1.0))
}

/// Brighter, since a character covers only a part of its cell.
fn boost(color: Color, wanted: f32) -> Color {
    let strongest = color.into_iter().fold(0.01, f32::max);
    let by = (wanted / strongest).max(1.0);
    color.map(|value| value * by)
}

fn ascii(line: &mut Line, samples: &[[Color; 2]; 4], look: &Look) {
    let color = average(samples.iter().flatten());
    let bright = light(color).powf(0.8);
    let last = look.characters.len().saturating_sub(1);
    let index = (bright * last as f32).round() as usize;
    let mut sign = look.characters.get(index).copied().unwrap_or(' ');
    if look.edges {
        // Top left, top right, bottom left and bottom right.
        let corners = [(0, 0), (0, 1), (2, 0), (2, 1)].map(|(row, column)| {
            light(average([&samples[row][column], &samples[row + 1][column]]))
        });
        let (low, high) = corners
            .iter()
            .fold((1.0_f32, 0.0_f32), |(low, high), value| {
                (low.min(*value), high.max(*value))
            });
        if high - low > 0.4 {
            sign = match corners.map(|value| value > (low + high) / 2.0) {
                [true, true, false, false] => '"',
                [false, false, true, true] => '_',
                [true, false, true, false] | [false, true, false, true] => '|',
                [true, false, false, false] => '`',
                [false, true, false, false] => '\'',
                [false, false, true, false] => '.',
                [false, false, false, true] => ',',
                [false, true, true, true] => 'd',
                [true, false, true, true] => 'b',
                [true, true, false, true] => 'Y',
                [true, true, true, false] => 'P',
                [true, false, false, true] => '\\',
                [false, true, true, false] => '/',
                _ => sign,
            };
        }
    }
    line.push(sign, Some(boost(color, 0.35 + 0.65 * bright)), None);
}

fn braille(line: &mut Line, samples: &[[Color; 2]; 4], row: usize, column: usize) {
    const BITS: [[u32; 2]; 4] = [[0x01, 0x08], [0x02, 0x10], [0x04, 0x20], [0x40, 0x80]];
    /// Spreads out the dots of half-bright areas.
    const LIMITS: [[f32; 4]; 4] = [
        [0.03, 0.53, 0.16, 0.66],
        [0.78, 0.28, 0.91, 0.41],
        [0.22, 0.72, 0.09, 0.59],
        [0.97, 0.47, 0.84, 0.34],
    ];
    let mut dots = 0;
    let mut lit = Vec::with_capacity(8);
    for (down, samples) in samples.iter().enumerate() {
        for (across, color) in samples.iter().enumerate() {
            let limit = LIMITS[(row * 4 + down) % 4][(column * 2 + across) % 4];
            if light(*color).powf(0.75) > 0.08 + 0.72 * limit {
                dots |= BITS[down][across];
                lit.push(color);
            }
        }
    }
    let sign = char::from_u32(0x2800 + dots).unwrap_or(' ');
    let color = (dots != 0).then(|| boost(average(lit), 0.75));
    line.push(if dots == 0 { ' ' } else { sign }, color, None);
}

fn blocks(line: &mut Line, samples: &[[Color; 2]; 4]) {
    let top = average(samples[..2].iter().flatten());
    let bottom = average(samples[2..].iter().flatten());
    let shown = |color: Color| (light(color) > 0.05).then_some(color);
    match (shown(top), shown(bottom)) {
        (None, None) => line.push(' ', None, None),
        (Some(top), None) => line.push('▀', Some(top), None),
        (top, Some(bottom)) if top.is_none() => line.push('▄', Some(bottom), None),
        (top, bottom) => line.push('▀', top, bottom),
    }
}

/// Text with colors, which are only written when they change.
#[derive(Default)]
struct Line {
    text: String,
    colors: [Option<[u8; 3]>; 2],
}

impl Line {
    fn push(&mut self, sign: char, front: Option<Color>, back: Option<Color>) {
        if sign != ' ' || back.is_some() || self.colors[1].is_some() {
            let new = [front, back].map(|color| color.map(to_bytes));
            if new[1].is_none() && self.colors[1].is_some() {
                self.text.push_str("\x1b[49m");
            }
            for (code, new, old) in [(38, new[0], self.colors[0]), (48, new[1], self.colors[1])] {
                if let Some([red, green, blue]) = new
                    && new != old
                {
                    // Writing to a String can't fail.
                    let _ = write!(self.text, "\x1b[{code};2;{red};{green};{blue}m");
                }
            }
            self.colors = new;
        }
        self.text.push(sign);
    }

    fn finish(mut self) -> String {
        self.text.push_str("\x1b[0m");
        self.text
    }
}

fn to_bytes(color: Color) -> [u8; 3] {
    // Steps of 8 look the same and need far fewer color changes.
    color.map(|value| ((value.clamp(0.0, 1.0) * 31.0).round() * 255.0 / 31.0) as u8)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fetch::layout::width_of;

    #[test]
    fn lines_have_the_right_width() {
        let picture = Picture {
            original: [2, 1],
            size: [2, 1],
            rgba: vec![255, 255, 255, 255, 90, 90, 90, 255],
        };
        let characters: Vec<char> = " .:#@".chars().collect();
        for style in [Style::Ascii, Style::Braille, Style::Blocks] {
            let look = Look {
                style,
                characters: &characters,
                edges: true,
                colors: &[[1.0, 0.0, 0.0], [0.0, 0.0, 1.0]],
                direction: Direction::Down,
            };
            let lines = draw(&picture, &look, 30, 15);
            assert_eq!(lines.len(), 15);
            assert!(lines.iter().all(|line| width_of(line) == 30));
            assert!(lines.iter().any(|line| line.contains("38;2;")));
        }
    }
}
