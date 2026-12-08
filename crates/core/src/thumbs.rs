//! Thumbnails and real icons from the Windows shell, the same ones Explorer shows: photo and video
//! previews, and each program's own icon, as plain pixels for a UI to make textures of.
//!
//! The calls here block (the shell may read the file), so a UI makes them on worker threads of
//! its own, with COM initialised single-threaded there.

use crate::pixels::Image;
use std::path::Path;
use windows::core::HSTRING;
use windows::Win32::Foundation::SIZE;
use windows::Win32::Graphics::Gdi::{
    DeleteObject, GetDC, GetDIBits, GetObjectW, ReleaseDC, BITMAP, BITMAPINFO, BITMAPINFOHEADER,
    BI_RGB, DIB_RGB_COLORS, HBITMAP, HGDIOBJ,
};
use windows::Win32::UI::Shell::{
    IShellItemImageFactory, SHCreateItemFromParsingName, SIIGBF, SIIGBF_BIGGERSIZEOK, SIIGBF_INCACHEONLY,
    SIIGBF_RESIZETOFIT,
};

/// Sizes to ask the shell for, in pixels: a list row's 24 point tile and a grid tile's 88 point
/// preview, each enough at 250% scale.
pub const SMALL_PX: u32 = 64;
pub const LARGE_PX: u32 = 224;
/// The jumbo size the shell offers, for program icons shown large.
pub const JUMBO_PX: u32 = 256;

/// Files whose shell image says more than a glyph would: previews, and programs' own icons.
pub fn wants_thumb(name: &str) -> bool {
    let ext = Path::new(name)
        .extension()
        .map(|e| e.to_string_lossy().to_lowercase())
        .unwrap_or_default();
    matches!(
        ext.as_str(),
        "png"
            | "jpg"
            | "jpeg"
            | "gif"
            | "webp"
            | "bmp"
            | "heic"
            | "avif"
            | "tif"
            | "tiff"
            | "ico"
            | "mp4"
            | "mkv"
            | "mov"
            | "avi"
            | "webm"
            | "wmv"
            | "m4v"
            | "exe"
            | "lnk"
            | "url"
            | "msi"
            | "appref-ms"
            | "pdf"
    )
}

/// Programs and icons, whose shell image is a transparent icon rather than a photo: drawn small
/// and unframed, where a preview is fitted into a larger box.
pub fn is_program(name: &str) -> bool {
    let ext = Path::new(name)
        .extension()
        .map(|e| e.to_string_lossy().to_lowercase())
        .unwrap_or_default();
    matches!(
        ext.as_str(),
        "exe" | "lnk" | "url" | "msi" | "appref-ms" | "ico"
    )
}

/// `path` (an SVG, or the shell's thumbnail or icon) drawn to fit `px` by `px`, as
/// `(width, height, straight RGBA bytes)`. With `trim`, an image with a transparent margin is cut
/// down to its visible pixels: asked for at [`JUMBO_PX`], an old 32 px icon the shell centred in a
/// big transparent canvas comes back as the 32 px it really is, so its size is its true pixel
/// size. Calls the shell, so it must run on a COM single-threaded apartment thread.
pub fn extract_path_rgba(path: &Path, px: u32, trim: bool) -> Option<(u32, u32, Vec<u8>)> {
    load_path_image(path, px, trim).map(Image::into_unmultiplied)
}

/// Loads `path` (SVG or shell thumbnail/icon), premultiplied.
fn load_path_image(path: &Path, px: u32, trim: bool) -> Option<Image> {
    if crate::icon_pack::raster::is_svg(path) {
        crate::icon_pack::raster::svg_file(path, px)
    } else {
        let cached_only = crate::fsops::not_local(path);
        shell_image_as(path, px as i32, image_flags(cached_only)).map(|i| if trim { crop_to_opaque(i) } else { i })
    }
}

/// The shell's image for a file: a preview where there is one, else the file's own icon. The
/// calling thread must have COM initialised.
pub fn shell_image(path: &Path, px: i32) -> Option<Image> {
    shell_image_as(path, px, image_flags(false))
}

/// What the shell is asked for: fitted, any size up; for a file not on this disk, only from the
/// cache (no hydration: extracting an icon or a preview would read the whole file).
fn image_flags(cached_only: bool) -> SIIGBF {
    let flags = SIIGBF_RESIZETOFIT | SIIGBF_BIGGERSIZEOK;
    if cached_only {
        flags | SIIGBF_INCACHEONLY
    } else {
        flags
    }
}

fn shell_image_as(path: &Path, px: i32, flags: SIIGBF) -> Option<Image> {
    unsafe {
        let factory: IShellItemImageFactory =
            SHCreateItemFromParsingName(&HSTRING::from(path.as_os_str()), None).ok()?;
        let hbmp = factory
            .GetImage(SIZE { cx: px, cy: px }, flags)
            .ok()?;
        let image = to_color_image(hbmp);
        let _ = DeleteObject(HGDIOBJ(hbmp.0));
        image
    }
}

/// The image cut down to the box around its visible pixels (alpha above a faint threshold).
/// Unchanged when it has no transparency at all, or nothing visible.
fn crop_to_opaque(img: Image) -> Image {
    let [w, h] = img.size;
    let (mut x0, mut y0, mut x1, mut y1) = (w, h, 0, 0);
    for y in 0..h {
        for x in 0..w {
            if img.pixels[y * w + x][3] > 12 {
                x0 = x0.min(x);
                y0 = y0.min(y);
                x1 = x1.max(x + 1);
                y1 = y1.max(y + 1);
            }
        }
    }
    if x1 <= x0 || (x0, y0, x1, y1) == (0, 0, w, h) {
        return img;
    }
    let mut pixels = Vec::with_capacity((x1 - x0) * (y1 - y0));
    for y in y0..y1 {
        pixels.extend_from_slice(&img.pixels[y * w + x0..y * w + x1]);
    }
    Image { size: [x1 - x0, y1 - y0], pixels }
}

/// Copy a 32-bit bitmap out as RGBA. Shell bitmaps are premultiplied BGRA, and photo previews
/// often leave alpha at zero, which means opaque.
pub(crate) unsafe fn to_color_image(hbmp: HBITMAP) -> Option<Image> {
    let mut bm = BITMAP::default();
    if GetObjectW(
        HGDIOBJ(hbmp.0),
        size_of::<BITMAP>() as i32,
        Some((&raw mut bm).cast()),
    ) == 0
    {
        return None;
    }
    let (w, h) = (bm.bmWidth, bm.bmHeight.abs());
    if w <= 0 || h <= 0 {
        return None;
    }
    let mut info = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: w,
            // Negative height asks for rows top to bottom.
            biHeight: -h,
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            ..Default::default()
        },
        ..Default::default()
    };
    let mut buf = vec![0u8; (w * h * 4) as usize];
    let dc = GetDC(None);
    let lines = GetDIBits(
        dc,
        hbmp,
        0,
        h as u32,
        Some(buf.as_mut_ptr().cast()),
        &mut info,
        DIB_RGB_COLORS,
    );
    ReleaseDC(None, dc);
    if lines == 0 {
        return None;
    }
    let opaque = buf.chunks_exact(4).all(|p| p[3] == 0);
    for p in buf.chunks_exact_mut(4) {
        p.swap(0, 2);
        if opaque {
            p[3] = 255;
        }
    }
    Some(Image::from_rgba_premultiplied(
        [w as usize, h as usize],
        &buf,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::System::Com::{CoInitializeEx, COINIT_APARTMENTTHREADED};

    #[test]
    fn picks_previewable_files() {
        assert!(wants_thumb("Photo.JPG"));
        assert!(wants_thumb("setup.exe"));
        assert!(!wants_thumb("notes.txt"));
        assert!(!wants_thumb("Makefile"));
    }

    #[test]
    fn files_not_on_this_disk_are_drawn_from_the_cache_only() {
        assert!(image_flags(true).contains(SIIGBF_INCACHEONLY));
        assert!(!image_flags(false).contains(SIIGBF_INCACHEONLY));
        assert!(image_flags(true).contains(SIIGBF_RESIZETOFIT | SIIGBF_BIGGERSIZEOK));
    }

    #[test]
    fn crop_keeps_only_the_visible_box() {
        let mut img = Image::new([8, 8], [0; 4]);
        for (x, y) in [(2, 3), (4, 5)] {
            img.pixels[y * 8 + x] = [200, 0, 0, 255];
        }
        let cropped = crop_to_opaque(img);
        assert_eq!(cropped.size, [3, 3]);
        let blank = crop_to_opaque(Image::new([4, 4], [0; 4]));
        assert_eq!(blank.size, [4, 4]);
    }

    #[test]
    fn shell_gives_an_icon_for_an_exe() {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        }
        let img = shell_image(Path::new(r"C:\Windows\System32\notepad.exe"), 48)
            .expect("notepad has an icon");
        assert!(img.size[0] > 0 && img.size[1] > 0);
        assert!(img.pixels.iter().any(|p| p[3] > 0));
    }
}
