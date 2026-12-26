//! Pictures for the background. Windows decodes them, so every format that it knows works.

use std::path::{Path, PathBuf};

use windows::Win32::Foundation::GENERIC_READ;
use windows::Win32::Graphics::Imaging::{
    CLSID_WICImagingFactory, GUID_WICPixelFormat32bppPRGBA, IWICImagingFactory,
    WICBitmapDitherTypeNone, WICBitmapInterpolationModeFant, WICBitmapPaletteTypeCustom,
    WICDecodeMetadataCacheOnDemand,
};
use windows::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx,
    CoTaskMemFree, CoUninitialize,
};
use windows::Win32::UI::Shell::Common::COMDLG_FILTERSPEC;
use windows::Win32::UI::Shell::{FileOpenDialog, IFileOpenDialog, SIGDN_FILESYSPATH};
use windows::core::{HSTRING, w};

use crate::settings;

/// The name that stands for the picture on the user's desktop.
pub const DESKTOP: &str = "desktop";
/// Sharp enough for the background, and larger pictures would take a lot of memory.
const MAX_SIDE: u32 = 2560;
/// Blurry pictures are kept small, since the details are gone anyway.
const MAX_BLURRED_SIDE: u32 = 480;
/// In pixels of the small picture.
const MAX_BLUR_RADIUS: f32 = 14.0;

pub struct Picture {
    /// The size to show it at, in window pixels.
    pub size: [u32; 2],
    /// The size it is stored at.
    pub stored: [u32; 2],
    /// Premultiplied with their alpha.
    pub rgba: Vec<u8>,
}

impl Picture {
    pub fn empty() -> Self {
        Self {
            size: [1, 1],
            stored: [1, 1],
            rgba: vec![0; 4],
        }
    }
}

/// Lets COM work on this thread for as long as it lives.
struct Com(bool);

impl Com {
    fn start() -> Self {
        // SAFETY: every successful call is undone once, on the same thread.
        Self(unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) }.is_ok())
    }
}

impl Drop for Com {
    fn drop(&mut self) {
        if self.0 {
            // SAFETY: see `start`.
            unsafe { CoUninitialize() };
        }
    }
}

/// The folder for the user's own pictures.
pub fn folder() -> PathBuf {
    settings::path().with_file_name("wallpapers")
}

/// The names of the pictures in `folder`, in order.
pub fn list() -> Vec<String> {
    let files = std::fs::read_dir(folder()).into_iter().flatten().flatten();
    let mut names: Vec<_> = files
        .filter(|file| file.path().is_file())
        .filter_map(|file| file.file_name().into_string().ok())
        .collect();
    names.sort_unstable();
    names
}

fn resolve(image: &str) -> PathBuf {
    if image == DESKTOP {
        let data = std::env::var_os("APPDATA").unwrap_or_default();
        return Path::new(&data).join(r"Microsoft\Windows\Themes\TranscodedWallpaper");
    }
    if let Some(rest) = image.strip_prefix("~/").or(image.strip_prefix(r"~\")) {
        return std::env::home_dir().unwrap_or_default().join(rest);
    }
    folder().join(image) // A full path replaces the folder.
}

/// Reads a full path, a file in `folder`, or the picture on the desktop. `blur` is from 0 to 1.
pub fn load(image: &str, blur: f32) -> Result<Picture, String> {
    let path = resolve(image);
    let explain = |error: String| format!("Can't show the picture {}: {error}", path.display());
    // The error from the decoder doesn't say it as well.
    std::fs::metadata(&path).map_err(|error| explain(error.to_string()))?;
    let mut picture = decode(&path, blur > 0.0).map_err(|error| explain(error.message()))?;
    let radius = (blur * MAX_BLUR_RADIUS).ceil() as usize;
    if radius > 0 {
        // Three of these look like a smooth, round blur.
        for _ in 0..3 {
            soften(&mut picture, radius);
        }
    }
    Ok(picture)
}

fn decode(path: &Path, small: bool) -> windows::core::Result<Picture> {
    let _com = Com::start();
    let fit = |[width, height]: [u32; 2], max: u32| {
        let scale = (f64::from(max) / f64::from(width.max(height).max(1))).min(1.0);
        [width, height].map(|side| ((f64::from(side) * scale).round() as u32).max(1))
    };
    // SAFETY: plain COM calls. `rgba` has room for the size that is asked for.
    unsafe {
        let factory: IWICImagingFactory =
            CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)?;
        let decoder = factory.CreateDecoderFromFilename(
            &HSTRING::from(path),
            None,
            GENERIC_READ,
            WICDecodeMetadataCacheOnDemand,
        )?;
        let frame = decoder.GetFrame(0)?;
        let mut original = [0, 0];
        let [width, height] = &mut original;
        frame.GetSize(width, height)?;
        let size = fit(original, MAX_SIDE);
        let stored = if small {
            fit(size, MAX_BLURRED_SIDE)
        } else {
            size
        };
        let scaler = factory.CreateBitmapScaler()?;
        scaler.Initialize(&frame, stored[0], stored[1], WICBitmapInterpolationModeFant)?;
        let converter = factory.CreateFormatConverter()?;
        converter.Initialize(
            &scaler,
            &GUID_WICPixelFormat32bppPRGBA,
            WICBitmapDitherTypeNone,
            None,
            0.0,
            WICBitmapPaletteTypeCustom,
        )?;
        let stride = stored[0] * 4;
        let mut rgba = vec![0; stride as usize * stored[1] as usize];
        converter.CopyPixels(std::ptr::null(), stride, &mut rgba)?;
        Ok(Picture { size, stored, rgba })
    }
}

/// Replaces each pixel with the average of those up to `radius` away, along both axes.
fn soften(picture: &mut Picture, radius: usize) {
    let [width, height] = picture.stored.map(|side| side as usize);
    let mut line = Vec::new();
    // Each line starts at `start(index)`, and its pixels are `step` apart.
    let mut run = |lines: usize, length: usize, start: fn(usize, usize) -> usize, step: usize| {
        for index in 0..lines {
            let at = |pixel: usize| (start(index, width) + pixel * step) * 4;
            line.clear();
            line.extend((0..length).map(|pixel| -> [u8; 4] {
                let from = at(pixel);
                std::array::from_fn(|channel| picture.rgba[from + channel])
            }));
            // The edges repeat, so they don't get darker.
            let pixel = |position: isize| line[position.clamp(0, length as isize - 1) as usize];
            let (reach, count) = (radius as isize, 2 * radius as u32 + 1);
            let mut sums = [0_u32; 4];
            for position in -reach..=reach {
                for (sum, value) in sums.iter_mut().zip(pixel(position)) {
                    *sum += u32::from(value);
                }
            }
            for position in 0..length {
                let to = at(position);
                let (enters, leaves) = (
                    pixel(position as isize + reach + 1),
                    pixel(position as isize - reach),
                );
                for channel in 0..4 {
                    picture.rgba[to + channel] = (sums[channel] / count) as u8;
                    sums[channel] += u32::from(enters[channel]);
                    sums[channel] -= u32::from(leaves[channel]);
                }
            }
        }
    };
    run(height, width, |line, width| line * width, 1);
    run(width, height, |line, _| line, width);
}

/// Lets the user pick a picture. Blocks until then. None if they cancel.
pub fn choose() -> Option<String> {
    let _com = Com::start();
    // SAFETY: plain COM calls. The path is freed once, after it was copied.
    unsafe {
        let dialog: IFileOpenDialog =
            CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER).ok()?;
        let types = [COMDLG_FILTERSPEC {
            pszName: w!("Pictures"),
            pszSpec: w!("*.jpg;*.jpeg;*.png;*.webp;*.bmp;*.gif;*.heic;*.avif;*.tif;*.tiff"),
        }];
        dialog.SetFileTypes(&types).ok()?;
        dialog.SetTitle(w!("Choose a background")).ok()?;
        dialog.Show(None).ok()?;
        let path = dialog
            .GetResult()
            .ok()?
            .GetDisplayName(SIGDN_FILESYSPATH)
            .ok()?;
        let text = path.to_string().ok();
        CoTaskMemFree(Some(path.0.cast()));
        text
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A bitmap file, two pixels wide and one high: red, then blue.
    const BITMAP: [u8; 62] = {
        let mut file = [0; 62];
        let header: [u8; 30] = [
            b'B', b'M', 62, 0, 0, 0, 0, 0, 0, 0, 54, 0, 0, 0, 40, 0, 0, 0, 2, 0, 0, 0, 1, 0, 0, 0,
            1, 0, 24, 0,
        ];
        let mut index = 0;
        while index < header.len() {
            file[index] = header[index];
            index += 1;
        }
        file[56] = 255;
        file[57] = 255;
        file
    };

    #[test]
    fn loads_and_blurs_pictures() {
        let path = std::env::temp_dir().join(format!("remy-picture-{}.bmp", std::process::id()));
        std::fs::write(&path, BITMAP).unwrap();
        let name = path.to_string_lossy();
        let sharp = load(&name, 0.0).unwrap();
        assert_eq!((sharp.size, sharp.stored), ([2, 1], [2, 1]));
        assert_eq!(sharp.rgba, [255, 0, 0, 255, 0, 0, 255, 255]);
        let blurry = load(&name, 1.0).unwrap();
        assert!(blurry.rgba[2] > 50 && blurry.rgba[4] > 50 && blurry.rgba[3] == 255);
        std::fs::write(&path, "text").unwrap();
        assert!(load(&name, 0.0).is_err());
        std::fs::remove_file(&path).unwrap();
        assert!(load(&name, 0.0).is_err());
    }

    #[test]
    fn finds_pictures() {
        assert_eq!(resolve("sky.jpg"), folder().join("sky.jpg"));
        assert_eq!(resolve(r"C:\sky.jpg"), Path::new(r"C:\sky.jpg"));
        assert!(!resolve("~/sky.jpg").starts_with(folder()));
    }
}
