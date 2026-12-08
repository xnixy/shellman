//! Live Windows-mockup previews (File Explorer + Notepad dialog, Settings page, and Weights)
//! rendered directly in GPUI using the font families loaded into `FontStore`.

use super::fonts_view::Faces;
use gpui::{div, px, rgba, AnyElement, IntoElement, ParentElement, SharedString, Styled};
use shellman_gpui::theme::Palette;

pub fn explorer(faces: &Faces, p: &Palette) -> AnyElement {
    let regular: SharedString = faces.family_or(&faces.regular).to_owned().into();
    let files = [
        ("Budget 2026.xlsx", "10/18/2026 9:41 AM", "Excel Worksheet", "24 KB"),
        ("Holiday photos", "10/12/2026 6:02 PM", "File folder", ""),
        ("Lease agreement.pdf", "9/30/2026 11:15 AM", "PDF Document", "1,204 KB"),
        ("Notes.txt", "9/28/2026 8:20 PM", "Text Document", "2 KB"),
        ("R\u{00e9}sum\u{00e9} \u{2013} Final.docx", "9/02/2026 3:47 PM", "Word Document", "88 KB"),
    ];

    let (bg, pane, line, text_c, dim_c, card_c, footer_c) = if p.is_light {
        (
            rgba(0xf9f9f9ff),
            rgba(0xf3f3f3ff),
            rgba(0x00000018),
            rgba(0x181818ff),
            rgba(0x5a5a5aff),
            rgba(0xffffffff),
            rgba(0xeeeeeeff),
        )
    } else {
        (
            rgba(0x202020ff),
            rgba(0x1b1b1bff),
            rgba(0xffffff1a),
            rgba(0xf2f2f2ff),
            rgba(0xa8a8a8ff),
            rgba(0x292929ff),
            rgba(0x1f1f1fff),
        )
    };

    let nav = ["Home", "Gallery", "Desktop", "Downloads", "Documents", "Pictures", "Music"];
    let mut nav_col = div().w(px(140.)).flex_shrink_0().bg(pane).p(px(8.)).flex().flex_col().gap(px(2.));
    for item in nav {
        let active = item == "Documents";
        let mut r = div()
            .px(px(10.))
            .py(px(5.))
            .rounded(px(5.))
            .text_size(px(12.))
            .text_color(text_c)
            .flex()
            .items_center()
            .gap(px(6.));
        if active {
            r = r
                .bg(rgba(0x88888822))
                .child(div().w(px(3.)).h(px(12.)).rounded(px(2.)).bg(p.accent));
        }
        r = r.child(item);
        nav_col = nav_col.child(r);
    }

    let mut list_col = div().flex_1().min_w_0().p(px(10.)).flex().flex_col().gap(px(4.));
    list_col = list_col.child(
        div()
            .w_full()
            .pb(px(4.))
            .flex()
            .text_size(px(11.5))
            .text_color(dim_c)
            .child(div().flex_1().child("Name"))
            .child(div().w(px(130.)).child("Date modified"))
            .child(div().w(px(70.)).flex().justify_end().child("Size")),
    );
    for (idx, (name, dt, _kind, sz)) in files.iter().enumerate() {
        let sel = idx == 2;
        list_col = list_col.child(
            div()
                .w_full()
                .px(px(6.))
                .py(px(4.))
                .rounded(px(4.))
                .bg(if sel { p.accent_bg } else { rgba(0x00000000) })
                .flex()
                .text_size(px(12.))
                .child(div().flex_1().min_w_0().overflow_x_hidden().whitespace_nowrap().text_color(text_c).child(*name))
                .child(div().w(px(130.)).text_color(dim_c).child(*dt))
                .child(div().w(px(70.)).text_color(dim_c).flex().justify_end().child(*sz)),
        );
    }

    let msg_box = div()
        .absolute()
        .right(px(14.))
        .bottom(px(28.))
        .w(px(270.))
        .rounded(px(8.))
        .bg(card_c)
        .border_1()
        .border_color(line)
        .shadow_md()
        .overflow_hidden()
        .child(
            div()
                .p(px(12.))
                .flex()
                .flex_col()
                .gap(px(6.))
                .child(div().text_size(px(12.)).text_color(text_c).child("Notepad"))
                .child(
                    div()
                        .text_size(px(15.))
                        .text_color(p.accent_text)
                        .child("Do you want to save changes to Untitled?"),
                ),
        )
        .child(
            div()
                .bg(footer_c)
                .px(px(10.))
                .py(px(8.))
                .flex()
                .justify_end()
                .gap(px(6.))
                .child(
                    div()
                        .px(px(10.))
                        .py(px(4.))
                        .rounded(px(4.))
                        .bg(p.accent)
                        .text_size(px(12.))
                        .text_color(p.on_accent)
                        .child("Save"),
                )
                .child(
                    div()
                        .px(px(10.))
                        .py(px(4.))
                        .rounded(px(4.))
                        .bg(rgba(0x88888824))
                        .text_size(px(12.))
                        .text_color(text_c)
                        .child("Don't save"),
                )
                .child(
                    div()
                        .px(px(10.))
                        .py(px(4.))
                        .rounded(px(4.))
                        .bg(rgba(0x88888824))
                        .text_size(px(12.))
                        .text_color(text_c)
                        .child("Cancel"),
                ),
        );

    div()
        .w_full()
        .h(px(290.))
        .rounded(px(10.))
        .bg(bg)
        .border_1()
        .border_color(line)
        .font_family(regular)
        .relative()
        .overflow_hidden()
        .flex()
        .flex_col()
        .child(
            div()
                .px(px(12.))
                .py(px(8.))
                .border_b_1()
                .border_color(line)
                .flex()
                .items_center()
                .gap(px(8.))
                .child(div().w(px(12.)).h(px(10.)).rounded(px(2.)).bg(rgba(0xffc846ff)))
                .child(div().text_size(px(12.)).text_color(text_c).child("Documents - File Explorer")),
        )
        .child(
            div()
                .px(px(12.))
                .py(px(6.))
                .border_b_1()
                .border_color(line)
                .flex()
                .gap(px(16.))
                .text_size(px(12.))
                .text_color(text_c)
                .children(["New", "Cut", "Copy", "Paste", "Rename", "Sort", "View"]),
        )
        .child(
            div()
                .flex_1()
                .min_h(px(0.))
                .flex()
                .child(nav_col)
                .child(list_col),
        )
        .child(
            div()
                .px(px(12.))
                .py(px(4.))
                .border_t_1()
                .border_color(line)
                .text_size(px(11.5))
                .text_color(dim_c)
                .child("5 items    1 item selected  1.17 MB"),
        )
        .child(msg_box)
        .into_any_element()
}

pub fn settings_page(faces: &Faces, p: &Palette) -> AnyElement {
    let display: SharedString = faces.family_or(&faces.display).to_owned().into();
    let text_f: SharedString = faces.family_or(&faces.text).to_owned().into();
    let small: SharedString = faces.family_or(&faces.small).to_owned().into();

    let (bg, card_c, line, text_c, dim_c) = if p.is_light {
        (
            rgba(0xf5f5f5ff),
            rgba(0xffffffff),
            rgba(0x00000018),
            rgba(0x181818ff),
            rgba(0x5a5a5aff),
        )
    } else {
        (
            rgba(0x202020ff),
            rgba(0x2b2b2bff),
            rgba(0xffffff1a),
            rgba(0xf2f2f2ff),
            rgba(0xa8a8a8ff),
        )
    };

    let mock_row = |title: &'static str, detail: &'static str, on: bool| {
        div()
            .w_full()
            .px(px(14.))
            .py(px(10.))
            .rounded(px(6.))
            .bg(card_c)
            .flex()
            .items_center()
            .justify_between()
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(2.))
                    .child(div().font_family(text_f.clone()).text_size(px(14.)).text_color(text_c).child(title))
                    .child(div().font_family(small.clone()).text_size(px(12.)).text_color(dim_c).child(detail)),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .child(div().font_family(text_f.clone()).text_size(px(13.)).text_color(text_c).child(if on { "On" } else { "Off" }))
                    .child(
                        div()
                            .w(px(36.))
                            .h(px(18.))
                            .rounded(px(9.))
                            .bg(if on { p.accent } else { rgba(0x88888844) })
                            .px(px(3.))
                            .flex()
                            .items_center()
                            .justify_end()
                            .child(div().w(px(12.)).h(px(12.)).rounded(px(6.)).bg(if on { p.on_accent } else { dim_c })),
                    ),
            )
    };

    div()
        .w_full()
        .p(px(16.))
        .rounded(px(10.))
        .bg(bg)
        .border_1()
        .border_color(line)
        .flex()
        .flex_col()
        .gap(px(10.))
        .child(
            div()
                .font_family(display)
                .text_size(px(26.))
                .text_color(text_c)
                .child("System  \u{203a}  Display"),
        )
        .child(mock_row(
            "Brightness",
            "Adjust the brightness of built-in displays",
            false,
        ))
        .child(mock_row(
            "Night light",
            "Use warmer colors to help block blue light",
            true,
        ))
        .into_any_element()
}

pub fn weights(faces: &Faces, p: &Palette) -> AnyElement {
    let lines: [(&str, &Option<String>); 7] = [
        ("Light", &faces.light),
        ("Semilight", &faces.semilight),
        ("Regular", &faces.regular),
        ("Semibold", &faces.semibold),
        ("Bold", &faces.bold),
        ("Black", &faces.black),
        ("Italic", &faces.italic),
    ];

    let mut col = div().w_full().flex().flex_col().gap(px(6.));
    for (label, slot) in lines {
        let fam: SharedString = faces.family_or(slot).to_owned().into();
        col = col.child(
            div()
                .w_full()
                .flex()
                .items_center()
                .gap(px(12.))
                .child(div().w(px(80.)).text_size(px(12.)).text_color(p.muted).child(label))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .overflow_x_hidden()
                        .whitespace_nowrap()
                        .font_family(fam)
                        .text_size(px(16.))
                        .text_color(p.text)
                        .child("The quick brown fox jumps over the lazy dog 0123"),
                ),
        );
    }
    col.into_any_element()
}
