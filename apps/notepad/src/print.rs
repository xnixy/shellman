//! Printing: Windows' print dialog, then the text drawn on each page with GDI in Consolas 10 pt,
//! wrapped to the page, the file's name at the top and the page number at the bottom. GPUI has no
//! printing of its own; GDI is what Windows' own Notepad prints with.
//!
//! It all runs on a thread of its own: the print dialog is modal and pumps messages, which inside
//! one of GPUI's event handlers would re-enter it.

use crate::wrap::{self, Shown};
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{GlobalFree, HWND};
use windows::Win32::Graphics::Gdi::{
    CreateFontW, DeleteDC, DeleteObject, GetDeviceCaps, GetTextMetricsW, SelectObject, SetTextAlign, TextOutW, CLIP_DEFAULT_PRECIS,
    DEFAULT_CHARSET, DEFAULT_QUALITY, FF_MODERN, FIXED_PITCH, FW_NORMAL, HDC, HORZRES, LOGPIXELSX, LOGPIXELSY, OUT_DEFAULT_PRECIS,
    TA_CENTER, TA_LEFT, TEXTMETRICW, VERTRES,
};
use windows::Win32::Storage::Xps::{EndDoc, EndPage, StartDocW, StartPage, DOCINFOW};
use windows::Win32::UI::Controls::Dialogs::{PrintDlgW, PD_NOPAGENUMS, PD_NOSELECTION, PD_RETURNDC, PD_USEDEVMODECOPIESANDCOLLATE, PRINTDLGW};

/// Asks for a printer and prints `text` (with `\n` line breaks) as the document `name`.
pub fn print(owner: isize, name: String, text: String) {
    std::thread::spawn(move || unsafe {
        let mut pd = PRINTDLGW {
            lStructSize: std::mem::size_of::<PRINTDLGW>() as u32,
            hwndOwner: HWND(owner as *mut _),
            Flags: PD_RETURNDC | PD_NOSELECTION | PD_NOPAGENUMS | PD_USEDEVMODECOPIESANDCOLLATE,
            ..Default::default()
        };
        if !PrintDlgW(&mut pd).as_bool() {
            return;
        }
        for g in [pd.hDevMode, pd.hDevNames] {
            if !g.is_invalid() {
                let _ = GlobalFree(Some(g));
            }
        }
        if pd.hDC.is_invalid() {
            return;
        }
        if let Err(e) = pages(pd.hDC, &name, &text) {
            eprintln!("notepad: printing stopped: {e}");
        }
        let _ = DeleteDC(pd.hDC);
    });
}

unsafe fn pages(hdc: HDC, name: &str, text: &str) -> Result<(), String> {
    unsafe {
        let title: Vec<u16> = name.encode_utf16().chain([0]).collect();
        let doc = DOCINFOW { cbSize: std::mem::size_of::<DOCINFOW>() as i32, lpszDocName: PCWSTR(title.as_ptr()), ..Default::default() };
        if StartDocW(hdc, &doc) <= 0 {
            return Err("the printer would not start the document".into());
        }
        let dpi_x = GetDeviceCaps(Some(hdc), LOGPIXELSX);
        let dpi_y = GetDeviceCaps(Some(hdc), LOGPIXELSY);
        let font = CreateFontW(
            -(10 * dpi_y / 72),
            0,
            0,
            0,
            FW_NORMAL.0 as i32,
            0,
            0,
            0,
            DEFAULT_CHARSET,
            OUT_DEFAULT_PRECIS,
            CLIP_DEFAULT_PRECIS,
            DEFAULT_QUALITY,
            (FIXED_PITCH.0 | FF_MODERN.0) as u32,
            w!("Consolas"),
        );
        let old = SelectObject(hdc, font.into());
        let mut tm = TEXTMETRICW::default();
        let _ = GetTextMetricsW(hdc, &mut tm);
        let line_h = (tm.tmHeight + tm.tmExternalLeading).max(1);
        let char_w = tm.tmAveCharWidth.max(1);
        let (page_w, page_h) = (GetDeviceCaps(Some(hdc), HORZRES), GetDeviceCaps(Some(hdc), VERTRES));
        // Three quarters of an inch all round, less on a small page.
        let (mx, my) = ((dpi_x * 3 / 4).min(page_w / 8), (dpi_y * 3 / 4).min(page_h / 8));
        let cols = ((page_w - 2 * mx) / char_w).max(10) as usize;
        let body_top = my + line_h * 2;
        let per_page = ((page_h - my * 2 - line_h * 4) / line_h).max(1) as usize;

        let mut rows: Vec<String> = Vec::new();
        for line in text.split('\n') {
            let starts = wrap::rows(line, Some(cols));
            for r in wrap::row_ranges(line, &starts) {
                rows.push(Shown::new(&line[r], 0).text);
            }
        }
        let out = |x: i32, y: i32, s: &str| {
            let w: Vec<u16> = s.encode_utf16().collect();
            let _ = TextOutW(hdc, x, y, &w);
        };
        let total = rows.len().div_ceil(per_page).max(1);
        for (n, chunk) in rows.chunks(per_page).chain(std::iter::once(&[][..]).take(usize::from(rows.is_empty()))).enumerate() {
            if StartPage(hdc) <= 0 {
                break;
            }
            SetTextAlign(hdc, TA_LEFT);
            out(mx, my, name);
            for (k, row) in chunk.iter().enumerate() {
                out(mx, body_top + k as i32 * line_h, row);
            }
            SetTextAlign(hdc, TA_CENTER);
            out(page_w / 2, page_h - my - line_h, &format!("Page {} of {total}", n + 1));
            if EndPage(hdc) <= 0 {
                break;
            }
        }
        EndDoc(hdc);
        SelectObject(hdc, old);
        let _ = DeleteObject(font.into());
        Ok(())
    }
}
