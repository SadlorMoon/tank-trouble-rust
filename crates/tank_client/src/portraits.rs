//! Player portraits shown on the side cards.
//!
//! A portrait is a small upright picture (at most [`PORTRAIT_W`] × [`PORTRAIT_H`]) that a
//! player picks by clicking their card. The client core keeps the compressed file bytes,
//! which are what gets saved and sent over the network, next to the decoded bitmap that
//! is drawn. Decoding and encoding images is left to the platform shell: it is asked with
//! a [`DecodeRequest`] and answers with [`PortraitStore::decoded`].
//!
//! Two sets are kept. Local portraits belong to the seats of a game on this device and
//! are saved; seat 0 is also "my" portrait in an online room. Online portraits are the
//! ones the room server sent for each seat of the current room and are never saved.

use std::sync::Arc;

use tank_net::{looks_like_portrait_image, MAX_PORTRAIT_BYTES};

use crate::assets::Sprite;
use crate::painter::BitmapRgba;

/// Width of a stored portrait in pixels (three wide, four high).
pub const PORTRAIT_W: u32 = 144;
/// Height of a stored portrait in pixels.
pub const PORTRAIT_H: u32 = 192;
/// Seats per set.
pub const PORTRAIT_SEATS: usize = 8;

/// Which picture a request or answer is about.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum PortraitKey {
    /// Seat of a game on this device. Seat 0 is also used as "my" online portrait.
    Local(u8),
    /// Seat of the online room this client is in.
    Online(u8),
}

/// A request for the shell to turn file bytes into a bitmap.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DecodeRequest {
    pub key: PortraitKey,
    pub generation: u32,
    pub bytes: Arc<[u8]>,
}

#[derive(Clone, Debug)]
struct Entry {
    bytes: Arc<[u8]>,
    sprite: Option<Arc<Sprite>>,
    generation: u32,
}

/// Portrait pictures for local seats and online seats.
#[derive(Debug, Default)]
pub struct PortraitStore {
    local: [Option<Entry>; PORTRAIT_SEATS],
    online: [Option<Entry>; PORTRAIT_SEATS],
    local_sprites: [Option<Arc<Sprite>>; PORTRAIT_SEATS],
    online_sprites: [Option<Arc<Sprite>>; PORTRAIT_SEATS],
    next_generation: u32,
    decode_requests: Vec<DecodeRequest>,
}

/// Whether `bytes` can be kept and sent as a portrait.
pub fn acceptable_portrait_bytes(bytes: &[u8]) -> bool {
    !bytes.is_empty() && bytes.len() <= MAX_PORTRAIT_BYTES && looks_like_portrait_image(bytes)
}

impl PortraitStore {
    pub fn new() -> Self {
        Self::default()
    }

    fn slot_mut(&mut self, key: PortraitKey) -> Option<&mut Option<Entry>> {
        match key {
            PortraitKey::Local(i) => self.local.get_mut(usize::from(i)),
            PortraitKey::Online(i) => self.online.get_mut(usize::from(i)),
        }
    }

    fn entry(&self, key: PortraitKey) -> Option<&Entry> {
        match key {
            PortraitKey::Local(i) => self.local.get(usize::from(i))?.as_ref(),
            PortraitKey::Online(i) => self.online.get(usize::from(i))?.as_ref(),
        }
    }

    fn refresh_sprites(&mut self) {
        for (i, e) in self.local.iter().enumerate() {
            self.local_sprites[i] = e.as_ref().and_then(|e| e.sprite.clone());
        }
        for (i, e) in self.online.iter().enumerate() {
            self.online_sprites[i] = e.as_ref().and_then(|e| e.sprite.clone());
        }
    }

    fn bump(&mut self) -> u32 {
        self.next_generation = self.next_generation.wrapping_add(1);
        self.next_generation
    }

    /// Stores a picture the player just picked; the shell already made both forms.
    /// Returns false (and keeps the old one) when the file or bitmap is unusable.
    pub fn set_picked(&mut self, key: PortraitKey, bytes: Vec<u8>, bitmap: BitmapRgba) -> bool {
        if !acceptable_portrait_bytes(&bytes)
            || bitmap.width > PORTRAIT_W * 2
            || bitmap.height > PORTRAIT_H * 2
        {
            return false;
        }
        let generation = self.bump();
        let Some(slot) = self.slot_mut(key) else {
            return false;
        };
        *slot = Some(Entry {
            bytes: Arc::from(bytes),
            sprite: Some(Arc::new(Sprite::new(bitmap, (0.0, 0.0)))),
            generation,
        });
        self.refresh_sprites();
        true
    }

    /// Stores file bytes that still need decoding (loaded from storage or the network).
    /// Empty bytes clear the picture. Returns whether anything changed.
    pub fn set_bytes(&mut self, key: PortraitKey, bytes: &[u8]) -> bool {
        if bytes.is_empty() {
            return self.clear(key);
        }
        if !acceptable_portrait_bytes(bytes) {
            return false;
        }
        if self.entry(key).is_some_and(|e| &*e.bytes == bytes) {
            return false;
        }
        let generation = self.bump();
        let bytes: Arc<[u8]> = Arc::from(bytes);
        let Some(slot) = self.slot_mut(key) else {
            return false;
        };
        *slot = Some(Entry { bytes: bytes.clone(), sprite: None, generation });
        self.decode_requests.retain(|r| r.key != key);
        self.decode_requests.push(DecodeRequest { key, generation, bytes });
        self.refresh_sprites();
        true
    }

    /// The shell's answer to a [`DecodeRequest`]. A stale answer is ignored.
    pub fn decoded(&mut self, key: PortraitKey, generation: u32, bitmap: BitmapRgba) -> bool {
        if bitmap.width > PORTRAIT_W * 2 || bitmap.height > PORTRAIT_H * 2 {
            return false;
        }
        let Some(Some(entry)) = self.slot_mut(key) else {
            return false;
        };
        if entry.generation != generation {
            return false;
        }
        entry.sprite = Some(Arc::new(Sprite::new(bitmap, (0.0, 0.0))));
        self.refresh_sprites();
        true
    }

    pub fn clear(&mut self, key: PortraitKey) -> bool {
        self.decode_requests.retain(|r| r.key != key);
        let changed = self.slot_mut(key).and_then(Option::take).is_some();
        if changed {
            self.refresh_sprites();
        }
        changed
    }

    /// Drops every online picture, when leaving a room.
    pub fn clear_online(&mut self) {
        for i in 0..PORTRAIT_SEATS {
            self.clear(PortraitKey::Online(i as u8));
        }
    }

    pub fn bytes(&self, key: PortraitKey) -> Option<&[u8]> {
        self.entry(key).map(|e| &*e.bytes)
    }

    pub fn take_decode_requests(&mut self) -> Vec<DecodeRequest> {
        std::mem::take(&mut self.decode_requests)
    }

    /// Pictures to draw for a local game, by seat.
    pub fn local_sprites(&self) -> &[Option<Arc<Sprite>>] {
        &self.local_sprites
    }

    /// Pictures to draw in an online room, by seat.
    pub fn online_sprites(&self) -> &[Option<Arc<Sprite>>] {
        &self.online_sprites
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn jpeg(tag: u8) -> Vec<u8> {
        vec![0xFF, 0xD8, 0xFF, 0xE0, tag]
    }

    fn bitmap() -> BitmapRgba {
        BitmapRgba::new(3, 4, vec![200; 48]).unwrap()
    }

    #[test]
    fn bytes_wait_for_a_matching_decode() {
        let mut store = PortraitStore::new();
        assert!(store.set_bytes(PortraitKey::Online(2), &jpeg(1)));
        assert!(!store.set_bytes(PortraitKey::Online(2), &jpeg(1)), "same bytes are not redone");
        assert!(store.online_sprites()[2].is_none());
        let reqs = store.take_decode_requests();
        assert_eq!(reqs.len(), 1);
        // A newer picture makes the first answer stale.
        assert!(store.set_bytes(PortraitKey::Online(2), &jpeg(2)));
        assert!(!store.decoded(PortraitKey::Online(2), reqs[0].generation, bitmap()));
        let newer = store.take_decode_requests();
        assert!(store.decoded(PortraitKey::Online(2), newer[0].generation, bitmap()));
        assert!(store.online_sprites()[2].is_some());
        assert!(store.local_sprites().iter().all(Option::is_none));
        store.clear_online();
        assert!(store.online_sprites()[2].is_none());
    }

    #[test]
    fn picked_pictures_are_shown_at_once_and_bad_files_are_refused() {
        let mut store = PortraitStore::new();
        assert!(store.set_picked(PortraitKey::Local(0), jpeg(3), bitmap()));
        assert!(store.local_sprites()[0].is_some());
        assert_eq!(store.bytes(PortraitKey::Local(0)), Some(&jpeg(3)[..]));
        assert!(!store.set_picked(PortraitKey::Local(1), b"GIF89a".to_vec(), bitmap()));
        assert!(!store.set_bytes(PortraitKey::Local(1), &vec![0xFF; MAX_PORTRAIT_BYTES + 1]));
        assert!(!store.set_picked(PortraitKey::Local(9), jpeg(3), bitmap()));
        assert!(store.set_bytes(PortraitKey::Local(0), &[]), "empty clears");
        assert!(store.bytes(PortraitKey::Local(0)).is_none());
    }
}
