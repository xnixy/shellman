//! Turning a picture file into frames GPUI can draw, off the UI thread.
//!
//! Stills go through WIC, Windows' imaging codecs, so whatever Windows can open is shown: JPEG,
//! PNG, BMP, ICO, TIFF, WebP, and HEIC and AVIF where their extensions are installed. The photo
//! is turned upright as its EXIF orientation says, then by the quarter turns asked for, scaled
//! down only when it is larger than a texture can be, and converted to BGRA with straight alpha.
//! Animated GIFs and WebPs are played with the `image` crate GPUI already uses, which puts each
//! frame together over the ones before.

use gpui::RenderImage;
use image::{AnimationDecoder, Delay, Frame, RgbaImage};
use std::os::windows::ffi::OsStrExt;
use std::path::Path;
use std::sync::Arc;
use windows::core::{w, Interface, PCWSTR};
use windows::Win32::Foundation::GENERIC_READ;
use windows::Win32::Graphics::Imaging::{
    CLSID_WICImagingFactory, GUID_WICPixelFormat32bppBGRA, IWICBitmapDecoder, IWICBitmapFrameDecode,
    IWICBitmapSource, IWICImagingFactory, WICBitmapCacheOnLoad, WICBitmapDitherTypeNone,
    WICBitmapInterpolationModeFant, WICBitmapPaletteTypeCustom, WICBitmapTransformFlipHorizontal,
    WICBitmapTransformOptions, WICBitmapTransformRotate0, WICBitmapTransformRotate180,
    WICBitmapTransformRotate270, WICBitmapTransformRotate90, WICDecodeMetadataCacheOnDemand,
};
use windows::Win32::System::Com::StructuredStorage::{PropVariantClear, PropVariantToUInt16, PROPVARIANT};
use windows::Win32::System::Com::{CoCreateInstance, CLSCTX_INPROC_SERVER};

/// The longest side a picture is kept at. GPUI's textures go to 16384, but a picture that large
/// would take a gigabyte; 8192 holds a 48-megapixel photo whole.
pub const MAX_SIDE: u32 = 8192;
/// Animations larger than this in all their frames together are shown still (their first frame).
const MAX_ANIMATION_BYTES: usize = 768 << 20;

/// A decoded picture, ready to draw.
pub struct Decoded {
    pub image: Arc<RenderImage>,
    /// Its size as shown (after turning, before any scaling down), for the info panel and zoom.
    pub size: (u32, u32),
    /// Its pixels' size: `size`, or smaller when it was scaled down to fit a texture.
    pub pixels: (u32, u32),
}

/// One WIC factory for a worker thread (COM must be initialised there).
pub fn factory() -> Option<IWICImagingFactory> {
    unsafe { CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER).ok() }
}

/// Decodes `path`, turned `turns` quarter turns clockwise (0 to 3).
pub fn decode(factory: &IWICImagingFactory, path: &Path, turns: u8) -> Result<Decoded, String> {
    if let Some(animated) = animation(path, turns) {
        return Ok(animated);
    }
    still(factory, path, turns)
}

fn wide(path: &Path) -> Vec<u16> {
    path.as_os_str().encode_wide().chain(Some(0)).collect()
}

fn decoder(factory: &IWICImagingFactory, path: &Path) -> Result<IWICBitmapDecoder, String> {
    let name = wide(path);
    unsafe {
        factory
            .CreateDecoderFromFilename(PCWSTR(name.as_ptr()), None, GENERIC_READ, WICDecodeMetadataCacheOnDemand)
            .map_err(|e| no_codec_message(path, &e))
    }
}

/// What to say when Windows cannot open a picture: for HEIC and AVIF that is usually a missing
/// codec, which the Microsoft Store has.
fn no_codec_message(path: &Path, e: &windows::core::Error) -> String {
    let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase();
    match ext.as_str() {
        "heic" | "heif" => "Windows has no codec for HEIC pictures. Install \"HEIF Image Extensions\" from the Microsoft Store to see them.".into(),
        "avif" => "Windows has no codec for AVIF pictures. Install \"AV1 Video Extension\" from the Microsoft Store to see them.".into(),
        _ => format!("This picture can't be opened ({}).", e.message()),
    }
}

/// The frame to show: the first, or for an icon the largest of its sizes.
fn best_frame(decoder: &IWICBitmapDecoder, path: &Path) -> Result<IWICBitmapFrameDecode, String> {
    unsafe {
        let count = decoder.GetFrameCount().unwrap_or(1).max(1);
        let is_icon = path.extension().is_some_and(|e| e.eq_ignore_ascii_case("ico"));
        let mut best = (0u64, 0u32);
        if is_icon {
            for i in 0..count.min(64) {
                let Ok(f) = decoder.GetFrame(i) else { continue };
                let (mut w, mut h) = (0, 0);
                if f.GetSize(&mut w, &mut h).is_ok() && (w as u64 * h as u64) > best.0 {
                    best = (w as u64 * h as u64, i);
                }
            }
        }
        decoder.GetFrame(best.1).map_err(|e| format!("This picture can't be read ({}).", e.message()))
    }
}

/// The EXIF orientation WIC finds in the frame's metadata, 1 to 8.
fn orientation(frame: &IWICBitmapFrameDecode) -> u16 {
    unsafe {
        let Ok(reader) = frame.GetMetadataQueryReader() else {
            return 1;
        };
        let mut value = PROPVARIANT::default();
        let mut found = 1;
        if reader.GetMetadataByName(w!("System.Photo.Orientation"), &mut value).is_ok() {
            found = PropVariantToUInt16(&value).unwrap_or(1);
        }
        let _ = PropVariantClear(&mut value);
        if (1..=8).contains(&found) {
            found
        } else {
            1
        }
    }
}

/// An EXIF orientation as WIC's transform: quarter turns clockwise, then a mirror left to right.
pub fn orientation_transform(o: u16) -> (u8, bool) {
    match o {
        2 => (0, true),
        3 => (2, false),
        4 => (2, true),
        5 => (1, true),
        6 => (1, false),
        7 => (3, true),
        8 => (3, false),
        _ => (0, false),
    }
}

fn rotation(turns: u8) -> WICBitmapTransformOptions {
    match turns % 4 {
        1 => WICBitmapTransformRotate90,
        2 => WICBitmapTransformRotate180,
        3 => WICBitmapTransformRotate270,
        _ => WICBitmapTransformRotate0,
    }
}

/// The size to scale `size` down to so neither side is over [`MAX_SIDE`].
pub fn capped(size: (u32, u32)) -> (u32, u32) {
    let longest = size.0.max(size.1);
    if longest <= MAX_SIDE {
        return size;
    }
    let k = MAX_SIDE as f64 / longest as f64;
    (((size.0 as f64 * k).round() as u32).max(1), ((size.1 as f64 * k).round() as u32).max(1))
}

fn still(factory: &IWICImagingFactory, path: &Path, turns: u8) -> Result<Decoded, String> {
    let decoder = decoder(factory, path)?;
    let frame = best_frame(&decoder, path)?;
    let fail = |what: &str, e: windows::core::Error| format!("This picture can't be {what} ({}).", e.message());
    unsafe {
        let (mut w, mut h) = (0u32, 0u32);
        frame.GetSize(&mut w, &mut h).map_err(|e| fail("read", e))?;
        if w == 0 || h == 0 {
            return Err("This picture is empty.".into());
        }
        let (exif_turns, mirror) = orientation_transform(orientation(&frame));
        let mut source: IWICBitmapSource = frame.cast().map_err(|e| fail("read", e))?;

        let (sw, sh) = capped((w, h));
        if (sw, sh) != (w, h) {
            let scaler = factory.CreateBitmapScaler().map_err(|e| fail("scaled", e))?;
            scaler.Initialize(&source, sw, sh, WICBitmapInterpolationModeFant).map_err(|e| fail("scaled", e))?;
            source = scaler.cast().map_err(|e| fail("scaled", e))?;
        }
        let converter = factory.CreateFormatConverter().map_err(|e| fail("converted", e))?;
        converter
            .Initialize(&source, &GUID_WICPixelFormat32bppBGRA, WICBitmapDitherTypeNone, None, 0.0, WICBitmapPaletteTypeCustom)
            .map_err(|e| fail("converted", e))?;
        source = converter.cast().map_err(|e| fail("converted", e))?;

        let total_turns = (exif_turns + turns) % 4;
        if total_turns != 0 || mirror {
            // Turning reads the source out of order, so it is decoded into memory once first
            // rather than again for every strip.
            let held = factory.CreateBitmapFromSource(&source, WICBitmapCacheOnLoad).map_err(|e| fail("read", e))?;
            source = held.cast().map_err(|e| fail("read", e))?;
            for (t, flip) in [(exif_turns, mirror), (turns % 4, false)] {
                if t == 0 && !flip {
                    continue;
                }
                let rotator = factory.CreateBitmapFlipRotator().map_err(|e| fail("turned", e))?;
                let mut options = rotation(t);
                if flip {
                    options = WICBitmapTransformOptions(options.0 | WICBitmapTransformFlipHorizontal.0);
                }
                rotator.Initialize(&source, options).map_err(|e| fail("turned", e))?;
                source = rotator.cast().map_err(|e| fail("turned", e))?;
            }
        }

        let (mut pw, mut ph) = (0u32, 0u32);
        source.GetSize(&mut pw, &mut ph).map_err(|e| fail("read", e))?;
        let stride = pw as usize * 4;
        let mut bgra = vec![0u8; stride * ph as usize];
        source.CopyPixels(std::ptr::null(), stride as u32, &mut bgra).map_err(|e| fail("read", e))?;
        let size = if total_turns % 2 == 1 { (h, w) } else { (w, h) };
        let buffer = RgbaImage::from_raw(pw, ph, bgra).ok_or("This picture is damaged.")?;
        Ok(Decoded { image: Arc::new(RenderImage::new(vec![Frame::new(buffer)])), size, pixels: (pw, ph) })
    }
}

/// An animated GIF or WebP, every frame put together, or None for a still one (or one too large
/// to keep all its frames), which WIC then shows.
fn animation(path: &Path, turns: u8) -> Option<Decoded> {
    let ext = path.extension()?.to_str()?.to_ascii_lowercase();
    let reader = std::io::BufReader::new(std::fs::File::open(path).ok()?);
    let frames: Box<dyn Iterator<Item = image::ImageResult<Frame>>> = match ext.as_str() {
        "gif" => Box::new(image::codecs::gif::GifDecoder::new(reader).ok()?.into_frames().into_iter()),
        "webp" => {
            let d = image::codecs::webp::WebPDecoder::new(reader).ok()?;
            if !d.has_animation() {
                return None;
            }
            Box::new(d.into_frames().into_iter())
        }
        _ => return None,
    };
    let mut out = Vec::new();
    let mut bytes = 0usize;
    for frame in frames {
        let frame = frame.ok()?;
        let delay = frame.delay();
        let mut buffer = frame.into_buffer();
        bytes += buffer.as_raw().len();
        if bytes > MAX_ANIMATION_BYTES || buffer.width().max(buffer.height()) > MAX_SIDE {
            return None;
        }
        buffer = match turns % 4 {
            1 => image::imageops::rotate90(&buffer),
            2 => image::imageops::rotate180(&buffer),
            3 => image::imageops::rotate270(&buffer),
            _ => buffer,
        };
        // RGBA to the BGRA GPUI draws.
        for px in buffer.as_flat_samples_mut().samples.chunks_exact_mut(4) {
            px.swap(0, 2);
        }
        // Browsers show a frame of no delay (or almost none) for a tenth of a second.
        let (n, d) = delay.numer_denom_ms();
        let ms = if d == 0 { 0 } else { n / d };
        let delay = if ms < 20 { Delay::from_numer_denom_ms(100, 1) } else { delay };
        out.push(Frame::from_parts(buffer, 0, 0, delay));
    }
    if out.len() < 2 {
        return None;
    }
    let (w, h) = out[0].buffer().dimensions();
    Some(Decoded { image: Arc::new(RenderImage::new(out)), size: (w, h), pixels: (w, h) })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn huge_pictures_are_scaled_to_the_texture_limit() {
        assert_eq!(capped((6000, 4000)), (6000, 4000));
        assert_eq!(capped((16384, 8192)), (8192, 4096));
        assert_eq!(capped((100, 40000)), (20, 8192));
    }

    #[test]
    fn exif_orientations_turn_and_mirror() {
        assert_eq!(orientation_transform(1), (0, false));
        assert_eq!(orientation_transform(6), (1, false));
        assert_eq!(orientation_transform(8), (3, false));
        assert_eq!(orientation_transform(5), (1, true));
        assert_eq!(orientation_transform(0), (0, false));
    }

    /// Decodes a small PNG written for the test, turned, with WIC.
    #[test]
    fn a_png_decodes_and_turns() {
        crate::com::ensure();
        let dir = std::env::temp_dir().join(format!("shellman-photos-decode-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("red-blue.png");
        // 3 x 2: the left column red, the rest blue.
        let mut rgba = Vec::new();
        for _y in 0..2 {
            rgba.extend_from_slice(&[255, 0, 0, 255]);
            rgba.extend_from_slice(&[0, 0, 255, 255, 0, 0, 255, 255]);
        }
        let buf = RgbaImage::from_raw(3, 2, rgba).unwrap();
        let mut png = Vec::new();
        image::DynamicImage::ImageRgba8(buf)
            .write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
            .unwrap();
        std::fs::write(&path, png).unwrap();

        let f = factory().expect("WIC");
        let d = decode(&f, &path, 0).expect("decodes");
        assert_eq!(d.size, (3, 2));
        let px = d.image.as_bytes(0).unwrap();
        assert_eq!(&px[..4], &[0, 0, 255, 255], "BGRA: red first");
        assert_eq!(&px[4..8], &[255, 0, 0, 255]);
        // A quarter turn clockwise: 2 x 3, the red column now along the top.
        let t = decode(&f, &path, 1).expect("decodes turned");
        assert_eq!((t.size, t.pixels), ((2, 3), (2, 3)));
        let px = t.image.as_bytes(0).unwrap();
        assert_eq!(&px[..8], &[0, 0, 255, 255, 0, 0, 255, 255]);
        assert_eq!(&px[8..12], &[255, 0, 0, 255]);
        assert!(decode(&f, &dir.join("missing.png"), 0).is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// An animated GIF keeps its frames and their delays, the shortest raised to a tenth of a
    /// second, in GPUI's byte order.
    #[test]
    fn an_animated_gif_keeps_its_frames() {
        use image::codecs::gif::GifEncoder;
        let dir = std::env::temp_dir().join(format!("shellman-photos-gif-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("two.gif");
        let red = RgbaImage::from_pixel(4, 4, image::Rgba([255, 0, 0, 255]));
        let blue = RgbaImage::from_pixel(4, 4, image::Rgba([0, 0, 255, 255]));
        {
            let mut enc = GifEncoder::new(std::fs::File::create(&path).unwrap());
            enc.encode_frame(Frame::from_parts(red, 0, 0, Delay::from_numer_denom_ms(200, 1))).unwrap();
            enc.encode_frame(Frame::from_parts(blue, 0, 0, Delay::from_numer_denom_ms(0, 1))).unwrap();
        }
        let d = animation(&path, 0).expect("animated");
        assert_eq!(d.image.frame_count(), 2);
        assert_eq!(&d.image.as_bytes(0).unwrap()[..4], &[0, 0, 255, 255], "BGRA: red");
        assert_eq!(&d.image.as_bytes(1).unwrap()[..4], &[255, 0, 0, 255], "BGRA: blue");
        assert_eq!(d.image.delay(0).numer_denom_ms(), (200, 1));
        assert_eq!(d.image.delay(1).numer_denom_ms(), (100, 1));
        if let Some(extra) = std::env::var_os("PHOTOS_EXTRA_GIF") {
            let e = animation(Path::new(&extra), 0);
            eprintln!("extra frames: {:?}", e.map(|d| d.image.frame_count()));
        }
        let _ = std::fs::remove_dir_all(&dir);
    }
}
