//! Reads pictures with the decoders of Windows, so every format that it knows works, and none of
//! them makes remy larger.

use std::path::Path;

use windows::Win32::Foundation::GENERIC_READ;
use windows::Win32::Graphics::Imaging::{
    CLSID_WICImagingFactory, GUID_WICPixelFormat32bppPRGBA, IWICImagingFactory,
    WICBitmapDitherTypeNone, WICBitmapInterpolationModeFant, WICBitmapPaletteTypeCustom,
    WICDecodeMetadataCacheOnDemand,
};
use windows::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx,
    CoUninitialize,
};
use windows::core::HSTRING;

pub struct Picture {
    /// The size of the file's picture.
    pub original: [u32; 2],
    pub size: [u32; 2],
    /// Premultiplied with their alpha.
    pub rgba: Vec<u8>,
}

/// Lets COM work on this thread for as long as it lives.
pub struct Com(bool);

impl Com {
    pub fn start() -> Self {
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

/// The size of a picture whose longer side is at most `max`.
pub fn fit([width, height]: [u32; 2], max: u32) -> [u32; 2] {
    let scale = (f64::from(max) / f64::from(width.max(height).max(1))).min(1.0);
    [width, height].map(|side| ((f64::from(side) * scale).round() as u32).max(1))
}

/// Reads a picture, and shrinks it if a side is longer than `max_side`.
pub fn load(path: &Path, max_side: u32) -> Result<Picture, String> {
    // The error from the decoder doesn't say it as well.
    std::fs::metadata(path).map_err(|error| error.to_string())?;
    decode(path, max_side).map_err(|error| error.message())
}

fn decode(path: &Path, max_side: u32) -> windows::core::Result<Picture> {
    let _com = Com::start();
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
        let size = fit(original, max_side);
        let scaler = factory.CreateBitmapScaler()?;
        scaler.Initialize(&frame, size[0], size[1], WICBitmapInterpolationModeFant)?;
        let converter = factory.CreateFormatConverter()?;
        converter.Initialize(
            &scaler,
            &GUID_WICPixelFormat32bppPRGBA,
            WICBitmapDitherTypeNone,
            None,
            0.0,
            WICBitmapPaletteTypeCustom,
        )?;
        let stride = size[0] * 4;
        let mut rgba = vec![0; stride as usize * size[1] as usize];
        converter.CopyPixels(std::ptr::null(), stride, &mut rgba)?;
        Ok(Picture {
            original,
            size,
            rgba,
        })
    }
}
