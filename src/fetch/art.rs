//! The art of `fetch`. All of it is the user's own: pictures, and text files with characters.

use std::path::{Path, PathBuf};

use remy_picture::Picture;

use super::layout::width_of;

/// Red, green and blue, from 0 to 1. Black is empty.
pub type Color = [f32; 3];

/// A line with only this in a text file starts the next frame of art that moves.
const NEXT_FRAME: &str = "[frame]";

pub enum Art {
    Picture(Picture),
    /// The lines of each frame. All frames have the same size.
    Text(Vec<Vec<String>>),
    None,
}

/// Where the user's art is.
pub fn folder() -> PathBuf {
    let home = std::env::home_dir().unwrap_or_default();
    home.join(".remy").join("art")
}

/// The name and the path of everything in `folder`, by name.
pub fn all(folder: &Path) -> Vec<(String, PathBuf)> {
    let files = std::fs::read_dir(folder).into_iter().flatten().flatten();
    let mut all: Vec<_> = files
        .map(|file| file.path())
        .filter(|path| path.is_file())
        .filter_map(|path| Some((path.file_stem()?.to_str()?.to_owned(), path)))
        .collect();
    all.sort();
    all
}

pub fn find(folder: &Path, name: &str) -> Option<PathBuf> {
    let mut all = all(folder).into_iter();
    all.find(|(other, _)| other.to_lowercase() == name.to_lowercase())
        .map(|(_, path)| path)
}

/// Copies a file into `folder` and returns the name of the new art.
pub fn add(file: &Path, folder: &Path) -> Result<String, String> {
    load(file)?;
    let (Some(name), Some(file_name)) = (
        file.file_stem().and_then(|name| name.to_str()),
        file.file_name(),
    ) else {
        return Err("it needs a name".into());
    };
    if ["random", "none"].contains(&name) || name.starts_with('-') {
        return Err(format!("art can't have the name {name:?}, rename the file"));
    }
    if let Some(path) = find(folder, name) {
        return Err(format!("{} has that name already", path.display()));
    }
    let new = folder.join(file_name);
    std::fs::create_dir_all(folder)
        .and_then(|()| std::fs::copy(file, &new))
        .map_err(|error| {
            // Half a file is of no use.
            let _ = std::fs::remove_file(&new);
            error.to_string()
        })?;
    Ok(name.into())
}

pub fn load(path: &Path) -> Result<Art, String> {
    let is_text = path
        .extension()
        .is_some_and(|extension| extension.eq_ignore_ascii_case("txt"));
    if !is_text {
        return remy_picture::load(path, 320).map(Art::Picture);
    }
    let text = std::fs::read(path).map_err(|error| error.to_string())?;
    let text = String::from_utf8(text).map_err(|_| "it is not UTF-8 text")?;
    frames(&text).map(Art::Text)
}

fn frames(text: &str) -> Result<Vec<Vec<String>>, String> {
    let lines: Vec<&str> = text.trim_start_matches('\u{feff}').lines().collect();
    let frames: Vec<&[&str]> = lines
        .split(|line| line.trim() == NEXT_FRAME)
        .filter(|frame| !frame.is_empty())
        .collect();
    let width = frames.iter().copied().flatten().map(|line| width_of(line));
    let width = width.max().unwrap_or(0);
    let height = frames.iter().map(|frame| frame.len()).max().unwrap_or(0);
    if width == 0 {
        return Err("it is empty".into());
    }
    let pad = |line: &str| {
        let room = width - width_of(line);
        format!("{line}\x1b[0m{}", " ".repeat(room))
    };
    let fill = |frame: &&[&str]| {
        let missing = height - frame.len();
        let lines = frame.iter().copied();
        lines
            .chain(std::iter::repeat_n("", missing))
            .map(pad)
            .collect()
    };
    Ok(frames.iter().map(fill).collect())
}

/// The color at a point. The middle is (0, 0), y goes from -1 at the top to 1 at the bottom, and
/// x goes as far as `reach`.
pub fn color_at(picture: &Picture, x: f32, y: f32, reach: f32) -> Color {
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frames_have_the_same_size() {
        let frames = frames("\u{feff}ab\n[frame]\nabcd\n\nx\n[frame]\n").unwrap();
        assert_eq!(frames.len(), 2);
        for frame in &frames {
            assert_eq!(frame.len(), 3);
            assert!(frame.iter().all(|line| width_of(line) == 4), "{frame:?}");
        }
        assert!(super::frames("\n[frame]\n").is_err());
    }

    #[test]
    fn adds_art() {
        let home = std::env::temp_dir().join(format!("remy-art-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&home);
        std::fs::create_dir(&home).unwrap();
        let folder = home.join("art");
        let write = |name: &str, bytes: &[u8]| {
            let path = home.join(name);
            std::fs::write(&path, bytes).unwrap();
            path
        };
        assert!(all(&folder).is_empty());

        let cat = write("Cat.txt", b"=^.^=");
        assert_eq!(add(&cat, &folder), Ok("Cat".into()));
        assert_eq!(find(&folder, "cat"), Some(folder.join("Cat.txt")));
        // Nothing gets replaced.
        assert!(add(&cat, &folder).is_err());

        for (name, bytes) in [
            ("random.txt", b"x".as_slice()),
            ("empty.txt", b""),
            ("old.txt", b"\xff\xfe"),
            ("broken.png", b"text"),
        ] {
            assert!(add(&write(name, bytes), &folder).is_err(), "{name}");
        }
        assert_eq!(all(&folder).len(), 1);
        std::fs::remove_dir_all(&home).unwrap();
    }
}
