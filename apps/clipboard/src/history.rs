//! The history itself: newest first, de-duplicated, capped. Pure, so it can be tested.
//!
//! Pinned items stay until unpinned or deleted, and do not count towards the caps. Unpinned items
//! are capped by number ([`CAP`]) and pictures among them by their bytes ([`IMAGE_BUDGET`]);
//! past either, the oldest unpinned ones go. Copying something already in the history moves it
//! to the top (taking the new formatting), and keeps its pin.

use crate::item::{Content, Item};

/// How many unpinned items are kept.
pub const CAP: usize = 50;
/// How many bytes of pictures (compressed) unpinned items may hold together.
pub const IMAGE_BUDGET: usize = 96 << 20;

#[derive(Debug)]
pub struct History {
    /// Newest first.
    items: Vec<Item>,
    next_id: u64,
    cap: usize,
    image_budget: usize,
}

impl Default for History {
    fn default() -> Self {
        Self::with_caps(CAP, IMAGE_BUDGET)
    }
}

impl History {
    pub fn with_caps(cap: usize, image_budget: usize) -> Self {
        Self { items: Vec::new(), next_id: 1, cap, image_budget }
    }

    /// Newest first.
    pub fn items(&self) -> &[Item] {
        &self.items
    }

    pub fn get(&self, id: u64) -> Option<&Item> {
        self.items.iter().find(|i| i.id == id)
    }

    /// Adds what was just copied at the top, or moves its earlier copy there. Its id.
    pub fn add(&mut self, content: Content, now: u64) -> u64 {
        let key = content.key();
        let (id, pinned) = match self.items.iter().position(|i| i.key == key) {
            Some(at) => {
                let old = self.items.remove(at);
                (old.id, old.pinned)
            }
            None => {
                let id = self.next_id;
                self.next_id += 1;
                (id, false)
            }
        };
        self.items.insert(0, Item { id, pinned, copied_at: now, content, key });
        self.trim();
        id
    }

    /// Puts back items read from disk (oldest last, as saved), with their pins and times. Ids are
    /// given afresh.
    pub fn restore(&mut self, saved: Vec<(bool, u64, Content)>) {
        for (pinned, copied_at, content) in saved {
            let key = content.key();
            if self.items.iter().any(|i| i.key == key) {
                continue;
            }
            let id = self.next_id;
            self.next_id += 1;
            self.items.push(Item { id, pinned, copied_at, content, key });
        }
        self.trim();
    }

    /// Moves an item to the top (it was just pasted), as copying it again would.
    pub fn promote(&mut self, id: u64, now: u64) {
        if let Some(at) = self.items.iter().position(|i| i.id == id) {
            let mut item = self.items.remove(at);
            item.copied_at = now;
            self.items.insert(0, item);
        }
    }

    pub fn set_pinned(&mut self, id: u64, pinned: bool) -> bool {
        let Some(item) = self.items.iter_mut().find(|i| i.id == id) else { return false };
        if item.pinned == pinned {
            return false;
        }
        item.pinned = pinned;
        // Unpinning may put it over a cap.
        self.trim();
        true
    }

    pub fn remove(&mut self, id: u64) -> bool {
        let before = self.items.len();
        self.items.retain(|i| i.id != id);
        self.items.len() != before
    }

    /// Clear all, as Windows' history does it: pinned items stay.
    pub fn clear_unpinned(&mut self) -> bool {
        let before = self.items.len();
        self.items.retain(|i| i.pinned);
        self.items.len() != before
    }

    pub fn has_unpinned(&self) -> bool {
        self.items.iter().any(|i| !i.pinned)
    }

    /// The items `query` finds (all for an empty one), newest first.
    pub fn search(&self, query: &str) -> Vec<&Item> {
        let q = query.trim().to_lowercase();
        self.items.iter().filter(|i| q.is_empty() || i.content.matches(&q)).collect()
    }

    /// Drop the oldest unpinned items past the caps.
    fn trim(&mut self) {
        let mut kept = 0;
        let mut image_bytes = 0;
        let (cap, budget) = (self.cap, self.image_budget);
        self.items.retain(|i| {
            if i.pinned {
                return true;
            }
            if kept >= cap {
                return false;
            }
            if i.content.is_image() {
                let bytes = i.content.bytes();
                if image_bytes + bytes > budget {
                    return false;
                }
                image_bytes += bytes;
            }
            kept += 1;
            true
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::item::tests::{image, text};

    fn texts(h: &History) -> Vec<String> {
        h.items()
            .iter()
            .map(|i| match &i.content {
                Content::Text { text, .. } => text.to_string(),
                c => c.describe(),
            })
            .collect()
    }

    #[test]
    fn newest_first_and_capped() {
        let mut h = History::with_caps(3, 1 << 20);
        for (n, t) in ["a", "b", "c", "d"].iter().enumerate() {
            h.add(text(t), n as u64);
        }
        assert_eq!(texts(&h), ["d", "c", "b"]);
    }

    #[test]
    fn copying_again_moves_it_up_and_keeps_its_id_and_pin() {
        let mut h = History::default();
        let a = h.add(text("a"), 1);
        h.add(text("b"), 2);
        h.set_pinned(a, true);
        let again = h.add(Content::Text { text: "a".into(), html: Some(b"<i>a</i>".to_vec().into()), rtf: None }, 3);
        assert_eq!(again, a);
        assert_eq!(texts(&h), ["a", "b"]);
        let top = &h.items()[0];
        assert!(top.pinned);
        assert_eq!(top.copied_at, 3);
        assert!(matches!(&top.content, Content::Text { html: Some(_), .. }), "the newer formatting is kept");
    }

    #[test]
    fn pins_do_not_count_and_survive_the_cap_and_clear() {
        let mut h = History::with_caps(2, 1 << 20);
        let keep = h.add(text("keep"), 0);
        h.set_pinned(keep, true);
        for t in ["x", "y", "z"] {
            h.add(text(t), 1);
        }
        assert_eq!(texts(&h), ["z", "y", "keep"]);
        assert!(h.clear_unpinned());
        assert_eq!(texts(&h), ["keep"]);
        assert!(!h.clear_unpinned(), "nothing left to clear");
        assert!(!h.has_unpinned());
    }

    #[test]
    fn unpinning_over_the_cap_lets_the_oldest_go() {
        let mut h = History::with_caps(1, 1 << 20);
        let old = h.add(text("old"), 0);
        h.set_pinned(old, true);
        h.add(text("new"), 1);
        h.set_pinned(old, false);
        assert_eq!(texts(&h), ["new"]);
    }

    #[test]
    fn pictures_share_a_byte_budget() {
        // Each test picture holds 104 bytes.
        let mut h = History::with_caps(10, 250);
        h.add(image(1, 1, 1), 0);
        h.add(text("t"), 1);
        h.add(image(1, 1, 2), 2);
        h.add(image(1, 1, 3), 3);
        let kinds: Vec<bool> = h.items().iter().map(|i| i.content.is_image()).collect();
        assert_eq!(kinds, [true, true, false], "the oldest picture went, the text stayed");
    }

    #[test]
    fn delete_promote_and_search() {
        let mut h = History::default();
        let a = h.add(text("apple"), 0);
        let b = h.add(text("banana"), 1);
        h.add(image(2, 2, 9), 2);
        h.promote(a, 5);
        assert_eq!(h.items()[0].id, a);
        assert_eq!(h.search(" APP ").len(), 1);
        assert_eq!(h.search("").len(), 3);
        assert_eq!(h.search("picture").len(), 1);
        assert!(h.remove(b));
        assert!(!h.remove(b));
        assert_eq!(h.items().len(), 2);
    }

    #[test]
    fn restored_items_keep_their_order_and_pins() {
        let mut h = History::default();
        h.restore(vec![(true, 9, text("pinned")), (false, 3, text("older")), (false, 1, text("pinned"))]);
        assert_eq!(texts(&h), ["pinned", "older"], "a duplicate on disk is read once");
        assert!(h.items()[0].pinned);
        let next = h.add(text("new"), 10);
        assert!(h.items().iter().filter(|i| i.id == next).count() == 1);
    }
}
