//! Loading font bytes into GPUI's `TextSystem` on demand for the Fonts page's tiles and
//! preview. Reads OpenType family names directly so `.font_family(...)` targets the loaded face.

use crate::app::SettingsView;
use gpui::Context;
use std::borrow::Cow;
use std::collections::{HashMap, HashSet};

/// Tracks font keys asked from the worker and their resolved font family names in GPUI.
#[derive(Default)]
pub struct FontStore {
    asked: HashSet<String>,
    families: HashMap<String, String>,
}

impl FontStore {
    pub fn known(&self, key: &str) -> bool {
        self.asked.contains(key) || self.families.contains_key(key)
    }

    pub fn mark_asked(&mut self, key: &str) {
        self.asked.insert(key.to_owned());
    }

    pub fn insert(
        &mut self,
        cx: &mut Context<SettingsView>,
        key: String,
        bytes: &[u8],
        index: u32,
    ) {
        self.asked.insert(key.clone());
        if bytes.is_empty() {
            return;
        }
        let family = sfnt_family_name(bytes, index);
        if cx
            .text_system()
            .add_fonts(vec![Cow::Owned(bytes.to_vec())])
            .is_ok()
        {
            if let Some(name) = family {
                self.families.insert(key, name);
            }
        }
    }

    /// Returns the registered GPUI font family name for `key`, if loaded.
    pub fn family(&self, key: &str) -> Option<String> {
        self.families.get(key).cloned()
    }
}

/// Extracts the OpenType `name` table typographic family (ID 16) or legacy family (ID 1)
/// from SFNT/TTC font bytes.
fn sfnt_family_name(data: &[u8], face_index: u32) -> Option<String> {
    let offset = if data.starts_with(b"ttcf") && data.len() >= 12 {
        let count = u32::from_be_bytes(data[8..12].try_into().ok()?);
        if face_index >= count {
            return None;
        }
        let pos = 12 + (face_index as usize) * 4;
        u32::from_be_bytes(data.get(pos..pos + 4)?.try_into().ok()?) as usize
    } else {
        0
    };
    let head = data.get(offset..)?;
    if head.len() < 12 {
        return None;
    }
    let num_tables = u16::from_be_bytes([head[4], head[5]]) as usize;
    let mut name_table = None;
    for i in 0..num_tables {
        let rec = 12 + i * 16;
        let entry = data.get(offset + rec..offset + rec + 16)?;
        if &entry[0..4] == b"name" {
            let off = u32::from_be_bytes(entry[8..12].try_into().ok()?) as usize;
            let len = u32::from_be_bytes(entry[12..16].try_into().ok()?) as usize;
            name_table = data.get(off..off + len);
            break;
        }
    }
    let tbl = name_table?;
    if tbl.len() < 6 {
        return None;
    }
    let count = u16::from_be_bytes([tbl[2], tbl[3]]) as usize;
    let storage = u16::from_be_bytes([tbl[4], tbl[5]]) as usize;
    let mut best_1 = None;
    for i in 0..count {
        let rec = 6 + i * 12;
        let r = tbl.get(rec..rec + 12)?;
        let plat = u16::from_be_bytes([r[0], r[1]]);
        let name_id = u16::from_be_bytes([r[6], r[7]]);
        let len = u16::from_be_bytes([r[8], r[9]]) as usize;
        let off = u16::from_be_bytes([r[10], r[11]]) as usize;
        if (name_id == 16 || name_id == 1) && (plat == 3 || plat == 0) {
            let raw = tbl.get(storage + off..storage + off + len)?;
            let utf16: Vec<u16> = raw
                .chunks_exact(2)
                .map(|b| u16::from_be_bytes([b[0], b[1]]))
                .collect();
            if let Ok(s) = String::from_utf16(&utf16) {
                if !s.is_empty() {
                    if name_id == 16 {
                        return Some(s);
                    }
                    if best_1.is_none() {
                        best_1 = Some(s);
                    }
                }
            }
        }
    }
    best_1
}
