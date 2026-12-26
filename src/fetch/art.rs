//! The pictures of `fetch`. Each scene is a function that gives the color at a point, so any of
//! them can be drawn at any size, in any style, and moving.

use std::f32::consts::{PI, TAU};
use std::path::Path;

use remy_picture::Picture;

/// Red, green and blue, from 0 to 1. Black is empty.
pub type Color = [f32; 3];

/// Takes a point and the time in seconds. The middle is (0, 0), and y goes from -1 at the top to
/// 1 at the bottom. How far x goes depends on the shape of the picture.
pub type Scene = fn(f32, f32, f32) -> Color;

pub const SCENES: [(&str, Scene); 12] = [
    ("remy", remy),
    ("blackhole", black_hole),
    ("saturn", saturn),
    ("sunset", sunset),
    ("aurora", aurora),
    ("donut", donut),
    ("moon", moon),
    ("city", city),
    ("galaxy", galaxy),
    ("fire", fire),
    ("julia", julia),
    ("dune", dune),
];

pub enum Art {
    Scene(Scene),
    Picture(Picture),
}

impl Art {
    pub fn named(name: &str) -> Option<Self> {
        let (_, scene) = SCENES.iter().find(|(scene, _)| *scene == name)?;
        Some(Self::Scene(*scene))
    }

    pub fn from_file(path: &Path) -> Result<Self, String> {
        remy_picture::load(path, 320).map(Self::Picture)
    }

    pub fn moves(&self) -> bool {
        matches!(self, Self::Scene(_))
    }

    /// `reach` is how far x goes.
    pub fn at(&self, x: f32, y: f32, reach: f32, time: f32) -> Color {
        match self {
            Self::Scene(scene) => scene(x, y, time),
            Self::Picture(picture) => {
                let [width, height] = picture.size.map(|side| side as f32);
                // As large as it can be without cutting anything off.
                let zoom = (height / 2.0).max(width / 2.0 / reach);
                let (x, y) = (width / 2.0 + x * zoom, height / 2.0 + y * zoom);
                if x < 0.0 || y < 0.0 || x >= width || y >= height {
                    return [0.0; 3];
                }
                let start = (y as usize * width as usize + x as usize) * 4;
                std::array::from_fn(|channel| f32::from(picture.rgba[start + channel]) / 255.0)
            }
        }
    }
}

fn mix(a: Color, b: Color, part: f32) -> Color {
    let part = part.clamp(0.0, 1.0);
    std::array::from_fn(|i| a[i] + (b[i] - a[i]) * part)
}

fn scale(color: Color, by: f32) -> Color {
    color.map(|value| value * by)
}

fn add(a: Color, b: Color) -> Color {
    std::array::from_fn(|i| a[i] + b[i])
}

fn smooth(from: f32, to: f32, value: f32) -> f32 {
    let part = ((value - from) / (to - from)).clamp(0.0, 1.0);
    part * part * (3.0 - 2.0 * part)
}

/// A color wheel with soft colors.
fn rainbow(turn: f32) -> Color {
    [0.0, 0.33, 0.67].map(|shift| 0.6 + 0.4 * (TAU * (turn + shift)).cos())
}

/// A random-looking number from 0 to 1 that is always the same for the same place.
fn random(x: f32, y: f32) -> f32 {
    let mut hash = (x as i32 as u32).wrapping_mul(0x9E37_79B1)
        ^ (y as i32 as u32).wrapping_mul(0x85EB_CA77).rotate_left(13);
    hash = (hash ^ (hash >> 15)).wrapping_mul(0xC2B2_AE3D);
    ((hash ^ (hash >> 13)) & 0xFFFF) as f32 / 65535.0
}

/// Soft random hills, from 0 to 1.
fn noise(x: f32, y: f32) -> f32 {
    let (left, top) = (x.floor(), y.floor());
    let (u, v) = (smooth(0.0, 1.0, x - left), smooth(0.0, 1.0, y - top));
    let row = |y| random(left, y) * (1.0 - u) + random(left + 1.0, y) * u;
    row(top) * (1.0 - v) + row(top + 1.0) * v
}

/// Noise with finer and finer detail.
fn clouds(x: f32, y: f32) -> f32 {
    0.55 * noise(x, y) + 0.3 * noise(x * 2.1 + 9.0, y * 2.1) + 0.15 * noise(x * 4.3, y * 4.3 + 5.0)
}

fn stars(x: f32, y: f32, time: f32, amount: f32) -> Color {
    let (column, row) = ((x * 14.0).floor(), (y * 14.0).floor());
    let chance = random(column, row + 77.0);
    if chance > amount {
        return [0.0; 3];
    }
    let place = |seed: f32| 0.25 + 0.5 * random(column + seed, row - seed);
    let (dx, dy) = (x * 14.0 - column - place(3.0), y * 14.0 - row - place(8.0));
    let twinkle = 0.65 + 0.35 * (time * 3.0 + chance * 900.0).sin();
    let light = smooth(0.3, 0.0, (dx * dx + dy * dy).sqrt()) * twinkle;
    scale(mix([0.7, 0.8, 1.0], [1.0, 0.9, 0.7], place(5.0)), light)
}

/// The logo, with light running over it and steam from the spoon.
fn remy(x: f32, y: f32, time: f32) -> Color {
    const SIDE: usize = 64;
    const LOGO: &[u8; SIDE * SIDE] = include_bytes!("../../assets/logo-64.bin");
    let pixel = |x: f32, y: f32| {
        let inside = |value: f32| (0.0..SIDE as f32).contains(&value);
        if !inside(x) || !inside(y) {
            return 0.0;
        }
        f32::from(LOGO[y as usize * SIDE + x as usize]) / 255.0
    };
    let to_logo = |value: f32| (value / 0.98 + 1.0) * SIDE as f32 / 2.0;
    let shape = pixel(to_logo(x), to_logo(y));
    if shape > 0.3 {
        let warm = mix([1.0, 0.78, 0.35], [1.0, 0.36, 0.55], (y + 1.0) / 2.0);
        let color = mix(warm, [0.62, 0.42, 1.0], (y - 0.2) * 1.3);
        let band = ((x + y * 0.6) * 1.6 - time * 1.4).sin().max(0.0).powi(10);
        let weave = 0.72 + 0.28 * noise(x * 9.0, y * 9.0);
        return scale(mix(color, [1.0; 3], band * 0.8), weave * shape);
    }
    // Above the spoon.
    let height = -0.1 - y;
    let sway = 0.09 * (y * 9.0 + time * 2.5).sin() * (0.4 + height);
    let steam = smooth(0.13, 0.0, (x - 0.56 - sway).abs())
        * smooth(0.0, 0.15, height)
        * smooth(0.85, 0.2, height)
        * noise(x * 6.0, y * 5.0 + time * 2.0);
    add(
        scale([0.75, 0.8, 1.0], steam * 1.1),
        scale(stars(x, y, time, 0.1), 0.8),
    )
}

/// Follows light as it bends around the hole, into the glowing disk or past it.
fn black_hole(x: f32, y: f32, time: f32) -> Color {
    let tilt = 0.17_f32;
    let turn = |[x, y, z]: Color| {
        [
            x,
            y * tilt.cos() - z * tilt.sin(),
            y * tilt.sin() + z * tilt.cos(),
        ]
    };
    let mut place = turn([0.0, 0.0, -14.0]);
    place[1] = place[1].abs();
    let length = (1.0 + (x * x + y * y) * 0.36).sqrt();
    let mut going = turn([x * 0.6 / length, -y * 0.6 / length, 1.0 / length]);
    going[1] = -going[1].abs().copysign(y + 0.28);
    let cross = [
        place[1] * going[2] - place[2] * going[1],
        place[2] * going[0] - place[0] * going[2],
        place[0] * going[1] - place[1] * going[0],
    ];
    let spin: f32 = cross.iter().map(|value| value * value).sum();
    let mut light = [0.0; 3];
    let mut clear = 1.0_f32;
    for _ in 0..150 {
        let distance = place.iter().map(|value| value * value).sum::<f32>().sqrt();
        if distance < 1.0 {
            return light;
        }
        if distance > 18.0 {
            break;
        }
        let step = (distance * 0.09).clamp(0.05, 0.6);
        let pull = -1.5 * spin / distance.powi(5);
        let before = place;
        for axis in 0..3 {
            going[axis] += place[axis] * pull * step;
            place[axis] += going[axis] * step;
        }
        if before[1] * place[1] < 0.0 {
            let part = before[1] / (before[1] - place[1]);
            let at = |axis: usize| before[axis] + (place[axis] - before[axis]) * part;
            let radius = at(0).hypot(at(2));
            if (2.4..7.5).contains(&radius) {
                let angle = at(2).atan2(at(0)) + time * 5.0 / radius.powf(1.5);
                let streaks = 0.35
                    + 0.9 * noise(radius * 4.5, 20.0 + 3.0 * (angle).sin())
                    + 0.3 * (angle * 2.0 + radius * 3.0).sin();
                let edges = smooth(2.4, 3.0, radius) * smooth(7.5, 4.5, radius);
                // The side that comes closer is brighter.
                let motion = 1.0 - 0.55 * at(0) / radius;
                let heat = mix([1.0, 0.86, 0.62], [0.95, 0.25, 0.08], (radius - 2.6) / 3.6);
                let glow = (streaks * edges * motion).max(0.0);
                light = add(light, scale(heat, glow * clear * 1.25));
                clear *= 1.0 - 0.75 * edges;
            }
        }
    }
    add(
        light,
        scale(stars(going[0] * 2.2, going[1] * 2.2, time, 0.13), clear),
    )
}

fn saturn(x: f32, y: f32, time: f32) -> Color {
    // Small enough for the ring to fit.
    let (x, y) = (x * 1.28, y * 1.28);
    let (sin, cos) = (-0.38_f32).sin_cos();
    let (across, up) = (x * cos - y * sin, x * sin + y * cos);
    let radius = 0.52;
    let distance = across.hypot(up);
    // The ring is a flat circle seen from a low angle.
    let ring_distance = across.hypot(up / 0.27);
    let ring = smooth(0.7, 0.74, ring_distance) * smooth(1.22, 1.16, ring_distance);
    let gap = 1.0 - 0.9 * smooth(0.035, 0.015, (ring_distance - 1.0).abs());
    let grooves = 0.72 + 0.28 * noise(ring_distance * 42.0, 1.0);
    let sparkle = 1.0 + 0.25 * (up.atan2(across) * 9.0 + time * 1.5).sin();
    let mut ring_color = scale(
        mix(
            [0.98, 0.86, 0.66],
            [0.62, 0.52, 0.72],
            (ring_distance - 0.7) / 0.5,
        ),
        ring * gap * grooves * sparkle * 0.85,
    );
    if distance < radius {
        let depth = (radius * radius - distance * distance).sqrt() / radius;
        let light = (across * -0.75 / radius + up * -0.5 / radius + depth * 0.6).max(0.05);
        let swirl = 0.05 * noise(across * 6.0 + time * 0.5, up * 14.0);
        let bands = 0.5 + 0.5 * ((up + swirl) * 34.0).sin();
        let body = mix([0.96, 0.72, 0.42], [0.74, 0.43, 0.36], bands * 0.8);
        let color = scale(body, light * 1.05 + 0.04);
        if up < 0.0 {
            return color;
        }
        return if ring > 0.1 { ring_color } else { color };
    }
    // The planet's shadow.
    if up < 0.0 && across > 0.15 && across < 0.75 {
        ring_color = scale(ring_color, 0.35);
    }
    add(ring_color, stars(x, y, time, 0.16))
}

fn sunset(x: f32, y: f32, time: f32) -> Color {
    let horizon = 0.28;
    if y > horizon {
        let depth = 0.22 / (y - horizon + 0.015);
        let lines_across = ((depth * 1.7 + time * 0.9).fract() - 0.5).abs() * 2.0;
        let lines_down = ((x * depth * 1.6).rem_euclid(1.0) - 0.5).abs() * 2.0;
        let sharp = (1.0 - 0.045 * depth).clamp(0.5, 0.92);
        let line = smooth(sharp - 0.12, 1.0, lines_across.max(lines_down));
        let color = mix([0.15, 0.75, 1.0], [1.0, 0.2, 0.75], (y - horizon) * 1.8);
        let shine = smooth(0.4, 0.0, x.abs()) * smooth(0.45, 0.0, y - horizon) * 0.35;
        return add(scale(color, line), scale([1.0, 0.4, 0.45], shine));
    }
    let ridge = |shift: f32, size: f32| {
        let height = 0.5 * noise(x * 3.0 + shift, 2.0) + 0.22 * noise(x * 8.0 + shift, 6.0);
        horizon - size * height * smooth(0.12, 0.75, x.abs())
    };
    let mountain = ridge(20.0, 0.95);
    if y > mountain {
        let edge = smooth(0.05, 0.0, y - mountain);
        let facets = 0.22 * smooth(0.8, 1.0, ((x + y) * 9.0).sin().abs());
        return scale([0.7, 0.35, 1.0], 0.1 + facets + edge * 0.9);
    }
    let sun = x.hypot(y + 0.2);
    if sun < 0.56 {
        let height = (y + 0.76) / 1.0;
        let slit = ((y * 13.0 - time * 0.5).rem_euclid(1.0) - 0.5).abs() * 2.0;
        if y > -0.2 && slit < 0.15 + (y + 0.2) * 1.1 {
            return [0.0; 3];
        }
        return mix([1.0, 0.87, 0.3], [1.0, 0.18, 0.62], height * 1.05);
    }
    let halo = smooth(0.95, 0.56, sun) * 0.22;
    add(scale([1.0, 0.3, 0.6], halo), stars(x, y, time, 0.13))
}

fn aurora(x: f32, y: f32, time: f32) -> Color {
    let tree = |shift: f32, count: f32, base: f32, size: f32| {
        let column = (x * count + shift).floor();
        let middle = 0.5 + 0.3 * (random(column, shift) - 0.5);
        let height = size * (0.55 + 0.6 * random(column + 5.0, shift));
        let across = ((x * count + shift).fract().rem_euclid(1.0) - middle).abs() / count;
        let down = (y - (base - height)) / height;
        // Layers of branches.
        let width = height * 0.3 * down * (0.62 + 0.38 * (down * 5.0).fract());
        (0.0..1.05).contains(&down) && across < width
    };
    if tree(3.0, 4.2, 0.98, 0.62) {
        return [0.16, 0.62, 0.42];
    }
    if tree(11.0, 6.5, 0.9, 0.42) {
        return [0.08, 0.36, 0.4];
    }
    if y > 0.86 {
        return scale([0.55, 0.8, 0.95], 0.35 + 0.3 * noise(x * 12.0, y * 12.0));
    }
    let mut light = scale(stars(x, y, time, 0.14), 0.9);
    for layer in 0..3 {
        let number = layer as f32;
        let wave = 0.24 * (x * 2.1 + number * 1.9 + time * 0.45).sin()
            + 0.1 * (x * 5.3 - time * 0.7 + number).sin();
        let bottom = -0.05 + number * 0.22 + wave;
        let height = bottom - y;
        let rays = 0.35 + 0.65 * noise(x * 13.0 + wave * 9.0 + time * 0.8, number * 7.0);
        let curtain = smooth(-0.05, 0.05, height) * smooth(0.95, 0.0, height) * rays;
        let color = mix([0.2, 1.0, 0.55], [0.66, 0.3, 1.0], height * 1.5);
        light = add(light, scale(color, curtain * curtain * 0.95));
    }
    light
}

/// A ring with icing, lit from the top left, that turns.
fn donut(x: f32, y: f32, time: f32) -> Color {
    let (tilt, roll) = (0.2 + 0.7 * time, 0.45 + 0.4 * time);
    let turn = |[x, y, z]: Color| {
        let (y, z) = (
            y * tilt.cos() - z * tilt.sin(),
            y * tilt.sin() + z * tilt.cos(),
        );
        [
            x * roll.cos() - y * roll.sin(),
            x * roll.sin() + y * roll.cos(),
            z,
        ]
    };
    let distance = |point: Color| {
        let [x, y, z] = turn(point);
        ((x.hypot(y) - 0.6).hypot(z) - 0.29, (y.atan2(x), z))
    };
    let mut depth = -1.5;
    for _ in 0..48 {
        let (gap, (around, side)) = distance([x, y, depth]);
        if gap < 0.004 {
            let point = [x, y, depth];
            let slope: Color = std::array::from_fn(|axis| {
                let mut moved = point;
                moved[axis] += 0.01;
                (distance(moved).0 - gap) / 0.01
            });
            let light = (-0.5 * slope[0] - 0.62 * slope[1] - 0.6 * slope[2]).max(0.0);
            let is_iced = side < 0.05 + 0.05 * (around * 7.0).sin();
            let color = if is_iced {
                let sprinkle = random((around * 9.0).floor(), (side * 22.0).floor());
                if sprinkle > 0.8 {
                    rainbow(sprinkle * 40.0)
                } else {
                    [1.0, 0.45, 0.72]
                }
            } else {
                [0.93, 0.66, 0.36]
            };
            let shine = light.powi(18) * 0.7;
            return add(scale(color, 0.13 + 0.95 * light), [shine; 3]);
        }
        depth += gap;
        if depth > 1.5 {
            break;
        }
    }
    [0.0; 3]
}

/// A moon over the sea, with a small boat.
fn moon(x: f32, y: f32, time: f32) -> Color {
    let horizon = 0.3;
    let (moon_x, moon_y) = (0.3, -0.36);
    let bob = 0.015 * (time * 1.6).sin();
    let (boat_x, boat_y) = (x + 0.52, y - 0.33 - bob);
    if (0.0..0.1).contains(&boat_y) && boat_x.abs() < 0.24 - boat_y {
        return scale([0.95, 0.5, 0.3], 0.8);
    }
    let sail = boat_y + 0.5;
    if (0.0..0.46).contains(&sail) && boat_x > -0.12 * sail / 0.46 && boat_x < 0.36 * sail {
        return if boat_x.abs() < 0.012 {
            [0.6, 0.4, 0.3]
        } else {
            [0.96, 0.92, 0.84]
        };
    }
    if y > horizon {
        let depth = y - horizon;
        let wave = (y * 34.0 / (0.35 + depth) + 2.0 * (x * 5.0 + time).sin() - time * 1.5).sin();
        let path = smooth(0.12 + depth * 0.7, 0.0, (x - moon_x).abs());
        let glint = smooth(0.1, 0.9, wave) * (0.16 + path);
        return add(
            scale([0.1, 0.3, 0.52], 0.32 + 0.25 * wave.max(0.0)),
            scale([1.0, 0.93, 0.75], glint * 0.75),
        );
    }
    let (dx, dy) = (x - moon_x, y - moon_y);
    let distance = dx.hypot(dy);
    if distance < 0.38 {
        let craters = clouds(dx * 6.0 + 3.0, dy * 6.0 + 1.0);
        let edge = smooth(0.38, 0.33, distance);
        return scale(
            [1.0, 0.95, 0.8],
            (0.5 + 0.55 * craters) * (0.6 + 0.4 * edge),
        );
    }
    let halo = smooth(0.8, 0.38, distance) * 0.2;
    let cloud = smooth(0.55, 0.85, clouds(x * 2.0 + time * 0.12, y * 7.0)) * 0.3;
    add(
        scale([0.7, 0.75, 1.0], halo + cloud),
        stars(x, y, time, 0.12),
    )
}

/// Towers at night, mirrored in a wet street.
fn city(x: f32, y: f32, time: f32) -> Color {
    let street = 0.5;
    if y > street {
        let ripple = 0.03 * (y * 55.0 - time * 3.0).sin();
        let mirrored = skyline(x + ripple, street - (y - street) * 1.7, time);
        return scale(mirrored, 0.5 * smooth(0.6, 0.0, y - street));
    }
    skyline(x, y, time)
}

fn skyline(x: f32, y: f32, time: f32) -> Color {
    for (layer, count, size) in [(0.0, 3.4, 0.95), (1.0, 5.2, 1.4)] {
        let place = x * count + layer * 7.3 + 40.0;
        let tower = place.floor();
        let across = place.fract();
        let top = 0.5 - size * (0.25 + 0.75 * random(tower, layer));
        let antenna =
            random(tower, layer + 9.0) > 0.55 && (across - 0.5).abs() < 0.035 && y > top - 0.2;
        if antenna {
            let blinks = (time * 2.0 + tower).sin() > 0.0 && y < top - 0.14;
            return if blinks {
                [1.0, 0.2, 0.25]
            } else {
                [0.3, 0.3, 0.42]
            };
        }
        if y < top || !(0.06..0.94).contains(&across) {
            continue;
        }
        let near = 1.0 - 0.5 * layer;
        let hue = mix(
            [0.25, 0.75, 1.0],
            [1.0, 0.3, 0.75],
            random(tower, 3.0 + layer),
        );
        if y < top + 0.045 || !(0.11..0.89).contains(&across) {
            return scale(hue, near);
        }
        let (column, row) = ((across * 6.0).floor(), (y * 15.0).floor());
        let in_window = (0.2..0.85).contains(&(across * 6.0).fract())
            && (0.25..0.8).contains(&(y * 15.0).rem_euclid(1.0));
        let changes = (time * 0.1 + random(column + tower, row) * 9.0).floor();
        let is_lit = random(column + tower * 13.0, row + changes * 31.0 + layer) > 0.45;
        return if in_window && is_lit {
            scale([1.0, 0.82, 0.45], near)
        } else {
            scale(hue, 0.14 * near)
        };
    }
    let glow = smooth(-0.6, 0.6, y) * 0.16;
    add(scale([0.9, 0.3, 0.8], glow), stars(x, y, time, 0.12))
}

fn galaxy(x: f32, y: f32, time: f32) -> Color {
    let (across, down) = (x * 0.94 + y * 0.34, (y * 0.94 - x * 0.34) * 1.9);
    let radius = across.hypot(down);
    let angle = down.atan2(across);
    let arms = 0.5 + 0.5 * (2.0 * angle - 7.5 * (radius + 0.12).ln() + time * 0.9).cos();
    let dust = clouds(across * 5.0 + 8.0, down * 5.0 + 3.0);
    let disk = arms.powf(1.7) * smooth(1.3, 0.15, radius) * (0.4 + dust);
    let core = (-radius * radius * 22.0).exp();
    let color = mix([1.0, 0.72, 0.86], [0.36, 0.5, 1.0], radius * 1.25);
    let births = smooth(0.72, 0.95, noise(across * 15.0, down * 15.0)) * disk;
    let mut light = add(scale(color, disk), scale([1.0, 0.92, 0.74], core * 1.3));
    light = add(light, scale([1.0, 0.35, 0.55], births));
    add(light, stars(x, y, time, 0.17))
}

fn fire(x: f32, y: f32, time: f32) -> Color {
    let height = (1.0 - y) / 2.0;
    let flow = clouds(x * 3.2, y * 2.4 + time * 2.2) - 0.5;
    let detail = clouds(x * 7.0 + 4.0, y * 5.0 + time * 3.6) - 0.5;
    let bent = x + flow * height * 0.9;
    let width = 0.85 * (1.0 - height).max(0.0).powf(0.75);
    let heat = smooth(1.0, 0.0, bent.abs() / width.max(0.02)) * (1.25 - height) + detail * 0.75;
    if heat < 0.16 {
        let (column, rise) = ((x * 9.0).floor(), y * 5.0 + time * 4.0);
        let is_spark = random(column, rise.floor()) > 0.955 && height > 0.3;
        return if is_spark { [1.0, 0.6, 0.2] } else { [0.0; 3] };
    }
    let cool = mix([0.55, 0.06, 0.1], [1.0, 0.38, 0.06], (heat - 0.16) * 2.6);
    let hot = mix(cool, [1.0, 0.86, 0.3], (heat - 0.5) * 2.4);
    mix(hot, [1.0, 0.98, 0.85], (heat - 0.92) * 2.5)
}

/// A worm leaps over the desert, under two moons, while someone watches.
fn dune(x: f32, y: f32, time: f32) -> Color {
    // How far along its way the worm is. It is gone for a moment before it comes back.
    let head = (time / 9.0 + 0.42).fract() * 1.9;
    let front = 0.5 + 0.07 * (x * 2.3 + 0.6).sin() + 0.03 * (x * 5.1).cos();

    // Someone in a cloak, on the closest dune.
    let (walker_x, walker_y) = (x + 0.78 - 0.02 * (time * 0.7).sin(), y - 0.4);
    let cloak = 0.022 + 0.24 * (walker_y + 0.09).max(0.0);
    let is_head = walker_x.hypot(walker_y + 0.12) < 0.034;
    if is_head || ((-0.09..0.12).contains(&walker_y) && walker_x.abs() < cloak) {
        return [0.55, 0.85, 1.0];
    }
    if y > front {
        return sand(x, y - front, time, 0.0);
    }
    if let Some(color) = worm(x, y, head, time) {
        return color;
    }
    // Sand flies up where the worm comes out and where it goes back in.
    for (place, start) in [(WORM_X - WORM_WIDTH, 0.0), (WORM_X + WORM_WIDTH, 1.0)] {
        let since = head - start;
        let strength = smooth(-0.04, 0.1, since) * smooth(0.85, 0.5, since);
        let (across, up) = (x - place, front - y);
        let reach = 0.24 + 0.7 * up;
        let grains = noise(
            x * 16.0 - across * 20.0 * time.fract(),
            y * 13.0 + time * 7.0,
        );
        let cloud = smooth(reach, 0.0, across.abs()) * smooth(0.55, 0.0, up) * strength;
        if grains * cloud > 0.1 {
            return scale([1.0, 0.75, 0.42], 0.4 + 1.2 * grains * cloud);
        }
    }

    let middle = 0.31 + 0.09 * (1.0 - (x * 1.7 - 0.5).sin().abs());
    if y > middle {
        return scale(sand(x + 3.0, y - middle, time, 0.4), 0.62);
    }
    let far = 0.2 - 0.05 * (x * 3.1 + 1.0).sin().abs();
    if y > far {
        return scale([0.62, 0.26, 0.2], 0.55 + 0.8 * (y - far));
    }
    for (moon_x, moon_y, size) in [(-0.52, -0.56, 0.23), (-0.16, -0.76, 0.1)] {
        let (dx, dy) = ((x - moon_x) / size, (y - moon_y) / size);
        if dx.hypot(dy) < 1.0 {
            let craters = 0.62 + 0.45 * clouds(dx * 2.6 + 7.0, dy * 2.6 + size * 30.0);
            // Lit from the right.
            let light = smooth(-0.95, 0.35, dx - dy * 0.3);
            return scale([1.0, 0.88, 0.72], craters * (0.12 + 0.88 * light));
        }
    }
    // Dust in the last light.
    let dusk = smooth(-0.55, 0.2, y);
    let wind = clouds(x * 1.8 - time * 0.35, y * 8.0);
    let haze = mix([0.42, 0.12, 0.3], [1.0, 0.42, 0.16], dusk);
    add(
        scale(haze, dusk * dusk * (0.05 + 0.34 * wind)),
        scale(stars(x, y, time, 0.12), 1.0 - dusk),
    )
}

/// Lit slopes with ripples that the wind moves. `depth` is how far below the crest it is.
fn sand(x: f32, depth: f32, time: f32, shift: f32) -> Color {
    let ripples =
        ((depth * 30.0 + 2.2 * (x * 3.4 + depth * 3.0).sin() - time * 0.8).sin() + 1.0) / 2.0;
    let side = 0.5 + 0.5 * (x * 2.6 + shift + depth * 2.2).sin();
    let crest = smooth(0.07, 0.0, depth);
    let color = mix([0.72, 0.27, 0.12], [1.0, 0.68, 0.32], side);
    let glint = f32::from(noise(x * 30.0 - time * 5.0, depth * 40.0) > 0.88);
    scale(
        color,
        0.24 + 0.3 * ripples * side + 0.55 * crest + 0.25 * glint * side,
    )
}

/// The middle of the worm's leap, and half its width and height.
const WORM_X: f32 = 0.22;
const WORM_WIDTH: f32 = 0.5;
const WORM_HEIGHT: f32 = 0.86;

/// `head` goes from 0, where it comes out of the sand, to 1, where it goes back in, and on.
fn worm(x: f32, y: f32, head: f32, time: f32) -> Option<Color> {
    const LENGTH: f32 = 0.85;
    const STEPS: usize = 48;
    const BOTTOM: f32 = 0.62;
    let place = |part: f32| {
        let angle = PI * (1.0 - part);
        (
            WORM_X + WORM_WIDTH * angle.cos(),
            BOTTOM - WORM_HEIGHT * angle.sin(),
        )
    };
    // The mouth, a little ahead of the body and wide open.
    if (0.0..1.0).contains(&head) {
        let (mouth_x, mouth_y) = place(head);
        let (dx, dy) = (x - mouth_x, y - mouth_y);
        let radius = dx.hypot(dy) / 0.215;
        if radius < 1.0 {
            let angle = dy.atan2(dx);
            let gape = 0.72 + 0.06 * (time * 5.0).sin();
            if radius > gape {
                let lips = 0.75 + 0.25 * (angle * 3.0 + 0.5).cos();
                return Some(scale([0.98, 0.66, 0.42], lips));
            }
            // Rows of teeth that point to the middle.
            let teeth = (angle * 9.0).cos() * 0.5 + 0.5;
            if radius > gape * (0.92 - 0.45 * teeth) {
                return Some([1.0, 0.97, 0.86]);
            }
            return Some(scale(
                [0.85, 0.12, 0.08],
                0.12 + 0.5 * (radius / gape).powi(2),
            ));
        }
    }
    let (start, end) = ((head - LENGTH).max(0.0), head.min(1.0));
    if start >= end {
        return None;
    }
    let mut nearest = (f32::MAX, 0.0);
    for step in 0..=STEPS {
        let part = start + (end - start) * step as f32 / STEPS as f32;
        let (body_x, body_y) = place(part);
        let distance = (x - body_x).hypot(y - body_y);
        if distance < nearest.0 {
            nearest = (distance, part);
        }
    }
    let (distance, part) = nearest;
    // Thin at the tail.
    let thickness = 0.175 * smooth(-0.12, 0.35, part - (head - LENGTH));
    if distance > thickness {
        return None;
    }
    let (body_x, body_y) = place(part);
    let across = distance / thickness;
    let round = (1.0 - across * across).sqrt();
    // The light comes from the moons, at the top left.
    let facing = ((body_x - x) * 0.6 + (body_y - y) * 0.8) / thickness;
    let light = (0.35 + 0.35 * round + 0.5 * facing).clamp(0.08, 1.0);
    // The rings are fixed to the body, so they move with it.
    let ring = ((head - part) * 30.0).fract();
    let groove = if ring < 0.24 { 0.32 } else { 0.8 + 0.2 * ring };
    let skin = mix([0.6, 0.3, 0.22], [1.0, 0.74, 0.48], light);
    Some(scale(skin, light * groove + 0.06))
}

fn julia(x: f32, y: f32, time: f32) -> Color {
    let turn = 2.45 + time * 0.22;
    let (real, imaginary) = (0.7885 * turn.cos(), 0.7885 * turn.sin());
    let (mut a, mut b) = (x * 1.12, y * 1.12);
    let mut steps = 0.0;
    while steps < 70.0 {
        let size = a * a + b * b;
        if size > 16.0 {
            let part = steps + 1.0 - (size.ln() / 2.0 / std::f32::consts::LN_2).log2();
            let light = smooth(2.0, 26.0, part);
            return scale(rainbow(0.62 + part * 0.021), light);
        }
        (a, b) = (a * a - b * b + real, 2.0 * a * b + imaginary);
        steps += 1.0;
    }
    let inside = (a.hypot(b) * PI).sin().abs();
    scale([1.0, 0.92, 0.8], 0.55 + 0.45 * inside)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scenes_have_light_and_dark() {
        for (name, scene) in SCENES {
            let mut lit = 0;
            for step in 0..900 {
                let (x, y) = (
                    (step % 30) as f32 / 15.0 - 1.0,
                    (step / 30) as f32 / 15.0 - 1.0,
                );
                let color = scene(x, y, 1.5);
                assert!(color.iter().all(|value| value.is_finite()), "{name}");
                lit += usize::from(color.iter().any(|value| *value > 0.3));
            }
            assert!((90..890).contains(&lit), "{name}: {lit}");
        }
    }
}
