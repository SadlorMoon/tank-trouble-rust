//! Player portraits shown on the side cards.
//!
//! A portrait is a small upright picture (at most [`PORTRAIT_W`] × [`PORTRAIT_H`]) that a
//! player picks by clicking a card. It may be still, or animated: an animated portrait is
//! a `TTAP` file whose single picture holds every frame stacked top to bottom (see
//! [`tank_net::parse_animated_portrait`]). The client core keeps the file bytes, which are
//! what gets saved, sent over the network and stored in replays, next to the decoded
//! frames that are drawn. Decoding and encoding images is left to the platform shell: it
//! is asked with a [`DecodeRequest`] and answers with [`PortraitStore::decoded`].
//!
//! Three sets are kept. Local portraits belong to the seats of a game on this device and
//! are saved; seat 0 is also "my" portrait in an online room. Online portraits are the
//! ones the room server sent for each seat of the current room. Replay portraits come
//! from the replay being watched. Only local ones are saved.

use std::sync::Arc;

pub use tank_net::{
    encode_animated_portrait, parse_animated_portrait, MAX_PORTRAIT_BYTES, MAX_PORTRAIT_FRAMES,
    MAX_STILL_PORTRAIT_BYTES, PORTRAIT_FRAME_MS,
};
use tank_net::portrait_bytes_ok;

use crate::assets::Sprite;
use crate::painter::BitmapRgba;

/// Width of a stored portrait frame in pixels (three wide, four high).
pub const PORTRAIT_W: u32 = 144;
/// Height of a stored portrait frame in pixels.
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
    /// Seat of the replay being watched.
    Replay(u8),
}

/// A request for the shell to turn a picture into a bitmap. `bytes` is the picture
/// itself (JPEG, PNG or WebP); for an animated portrait it is the frame sheet without
/// the `TTAP` header, and the answer is the whole sheet.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DecodeRequest {
    pub key: PortraitKey,
    pub generation: u32,
    pub bytes: Arc<[u8]>,
}

#[derive(Clone, Debug)]
struct Entry {
    bytes: Arc<[u8]>,
    /// Decoded frames, empty until the shell answers. One frame for a still picture.
    frames: Vec<Arc<Sprite>>,
    /// Milliseconds each frame stays up; empty for a still picture.
    delays_ms: Vec<u16>,
    generation: u32,
}

impl Entry {
    fn frame_count(&self) -> usize {
        self.delays_ms.len().max(1)
    }

    /// The frame to show `now_ms` after an arbitrary start; all players run on the
    /// same clock so the result only depends on the time.
    fn frame_at(&self, now_ms: f64) -> Option<Arc<Sprite>> {
        if self.frames.len() <= 1 || self.delays_ms.len() != self.frames.len() {
            return self.frames.first().cloned();
        }
        let total: u64 = self.delays_ms.iter().map(|&d| u64::from(d)).sum();
        let mut t = if now_ms.is_finite() && now_ms > 0.0 { now_ms as u64 % total.max(1) } else { 0 };
        for (i, &d) in self.delays_ms.iter().enumerate() {
            if t < u64::from(d) {
                return self.frames.get(i).cloned();
            }
            t -= u64::from(d);
        }
        self.frames.last().cloned()
    }
}

#[derive(Debug, Default)]
struct Set {
    entries: [Option<Entry>; PORTRAIT_SEATS],
    shown: [Option<Arc<Sprite>>; PORTRAIT_SEATS],
}

impl Set {
    /// Picks each seat's current frame; returns whether any picture changed.
    fn refresh(&mut self, now_ms: f64) -> bool {
        let mut changed = false;
        for (shown, entry) in self.shown.iter_mut().zip(&self.entries) {
            let next = entry.as_ref().and_then(|e| e.frame_at(now_ms));
            let same = match (&*shown, &next) {
                (None, None) => true,
                (Some(a), Some(b)) => Arc::ptr_eq(a, b),
                _ => false,
            };
            if !same {
                *shown = next;
                changed = true;
            }
        }
        changed
    }
}

/// Portrait pictures for local seats, online seats and the replay being watched.
#[derive(Debug, Default)]
pub struct PortraitStore {
    local: Set,
    online: Set,
    replay: Set,
    now_ms: f64,
    next_generation: u32,
    decode_requests: Vec<DecodeRequest>,
}

/// Whether `bytes` can be kept and sent as a portrait: a still JPEG, PNG or WebP of at
/// most [`MAX_STILL_PORTRAIT_BYTES`], or an animated one of at most [`MAX_PORTRAIT_BYTES`].
pub fn acceptable_portrait_bytes(bytes: &[u8]) -> bool {
    !bytes.is_empty() && portrait_bytes_ok(bytes)
}

/// The picture inside a portrait file and the frame delays (empty for a still one).
fn picture_and_delays(bytes: &[u8]) -> (&[u8], Vec<u16>) {
    match parse_animated_portrait(bytes) {
        Some(anim) => (anim.image, anim.delays_ms),
        None => (bytes, Vec::new()),
    }
}

/// Cuts a decoded sheet into `count` frames stacked top to bottom. Each frame may be
/// at most twice the stored size, so a shell that decodes at 2x still fits.
fn split_frames(sheet: BitmapRgba, count: usize) -> Option<Vec<Arc<Sprite>>> {
    let count_u32 = u32::try_from(count).ok().filter(|&n| n >= 1)?;
    if !sheet.height.is_multiple_of(count_u32) {
        return None;
    }
    let frame_h = sheet.height / count_u32;
    if sheet.width > PORTRAIT_W * 2 || frame_h > PORTRAIT_H * 2 || frame_h == 0 {
        return None;
    }
    if count == 1 {
        return Some(vec![Arc::new(Sprite::new(sheet, (0.0, 0.0)))]);
    }
    let row = sheet.width as usize * 4;
    let frame_bytes = row * frame_h as usize;
    let frames = sheet
        .data
        .chunks_exact(frame_bytes)
        .map(|chunk| {
            let bitmap = BitmapRgba::new(sheet.width, frame_h, chunk.to_vec())?;
            Some(Arc::new(Sprite::new(bitmap, (0.0, 0.0))))
        })
        .collect::<Option<Vec<_>>>()?;
    (frames.len() == count).then_some(frames)
}

/// The pictures of a set, as a replay keeps them: seats inside the game only.
pub fn replay_portrait_files(files: &[Option<Arc<[u8]>>], tank_count: usize) -> Vec<(u8, Vec<u8>)> {
    files
        .iter()
        .enumerate()
        .take(tank_count.min(PORTRAIT_SEATS))
        .filter_map(|(i, f)| {
            let f = f.as_ref()?;
            (f.len() <= tank_core::MAX_REPLAY_PORTRAIT_BYTES).then(|| (i as u8, f.to_vec()))
        })
        .collect()
}

impl PortraitStore {
    pub fn new() -> Self {
        Self::default()
    }

    fn set_of(&self, key: PortraitKey) -> (&Set, usize) {
        match key {
            PortraitKey::Local(i) => (&self.local, usize::from(i)),
            PortraitKey::Online(i) => (&self.online, usize::from(i)),
            PortraitKey::Replay(i) => (&self.replay, usize::from(i)),
        }
    }

    fn slot_mut(&mut self, key: PortraitKey) -> Option<&mut Option<Entry>> {
        let (set, i) = match key {
            PortraitKey::Local(i) => (&mut self.local, i),
            PortraitKey::Online(i) => (&mut self.online, i),
            PortraitKey::Replay(i) => (&mut self.replay, i),
        };
        set.entries.get_mut(usize::from(i))
    }

    fn entry(&self, key: PortraitKey) -> Option<&Entry> {
        let (set, i) = self.set_of(key);
        set.entries.get(i)?.as_ref()
    }

    fn refresh_sprites(&mut self) {
        let now = self.now_ms;
        self.local.refresh(now);
        self.online.refresh(now);
        self.replay.refresh(now);
    }

    fn bump(&mut self) -> u32 {
        self.next_generation = self.next_generation.wrapping_add(1);
        self.next_generation
    }

    /// Moves animated pictures on to the frame for `now_ms` (any steady clock).
    /// Returns whether a local seat's picture changed, which the game view must be told.
    pub fn animate(&mut self, now_ms: f64) -> bool {
        self.now_ms = now_ms;
        let local = self.local.refresh(now_ms);
        self.online.refresh(now_ms);
        self.replay.refresh(now_ms);
        local
    }

    /// Stores a picture the player just picked; the shell already made both forms (for
    /// an animated one, `bitmap` is the whole frame sheet). Returns false (and keeps the
    /// old one) when the file or bitmap is unusable.
    pub fn set_picked(&mut self, key: PortraitKey, bytes: Vec<u8>, bitmap: BitmapRgba) -> bool {
        if !acceptable_portrait_bytes(&bytes) {
            return false;
        }
        let (_, delays_ms) = picture_and_delays(&bytes);
        let Some(frames) = split_frames(bitmap, delays_ms.len().max(1)) else {
            return false;
        };
        let generation = self.bump();
        let Some(slot) = self.slot_mut(key) else {
            return false;
        };
        *slot = Some(Entry { bytes: Arc::from(bytes), frames, delays_ms, generation });
        self.decode_requests.retain(|r| r.key != key);
        self.refresh_sprites();
        true
    }

    /// Stores file bytes that still need decoding (loaded from storage, the network or a
    /// replay). Empty bytes clear the picture. Returns whether anything changed.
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
        let (picture, delays_ms) = picture_and_delays(bytes);
        let picture: Arc<[u8]> = Arc::from(picture);
        let Some(slot) = self.slot_mut(key) else {
            return false;
        };
        *slot = Some(Entry { bytes: Arc::from(bytes), frames: Vec::new(), delays_ms, generation });
        self.decode_requests.retain(|r| r.key != key);
        self.decode_requests.push(DecodeRequest { key, generation, bytes: picture });
        self.refresh_sprites();
        true
    }

    /// The shell's answer to a [`DecodeRequest`]. A stale or unusable answer is ignored.
    pub fn decoded(&mut self, key: PortraitKey, generation: u32, bitmap: BitmapRgba) -> bool {
        let Some(Some(entry)) = self.slot_mut(key) else {
            return false;
        };
        if entry.generation != generation {
            return false;
        }
        let Some(frames) = split_frames(bitmap, entry.frame_count()) else {
            return false;
        };
        entry.frames = frames;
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

    /// Drops every replay picture, when a replay closes or another opens.
    pub fn clear_replay(&mut self) {
        for i in 0..PORTRAIT_SEATS {
            self.clear(PortraitKey::Replay(i as u8));
        }
    }

    pub fn bytes(&self, key: PortraitKey) -> Option<&[u8]> {
        self.entry(key).map(|e| &*e.bytes)
    }

    /// Whether this seat's picture moves.
    pub fn is_animated(&self, key: PortraitKey) -> bool {
        self.entry(key).is_some_and(|e| !e.delays_ms.is_empty())
    }

    /// File bytes of every local seat, for a replay of a game on this device.
    pub fn local_files(&self) -> Vec<Option<Arc<[u8]>>> {
        self.local.entries.iter().map(|e| e.as_ref().map(|e| e.bytes.clone())).collect()
    }

    pub fn take_decode_requests(&mut self) -> Vec<DecodeRequest> {
        std::mem::take(&mut self.decode_requests)
    }

    /// Pictures to draw for a local game, by seat.
    pub fn local_sprites(&self) -> &[Option<Arc<Sprite>>] {
        &self.local.shown
    }

    /// Pictures to draw in an online room, by seat.
    pub fn online_sprites(&self) -> &[Option<Arc<Sprite>>] {
        &self.online.shown
    }

    /// Pictures to draw for the replay being watched, by seat.
    pub fn replay_sprites(&self) -> &[Option<Arc<Sprite>>] {
        &self.replay.shown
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
        assert!(!store.set_bytes(PortraitKey::Local(1), &vec![0xFF; MAX_STILL_PORTRAIT_BYTES + 1]));
        assert!(!store.set_picked(PortraitKey::Local(9), jpeg(3), bitmap()));
        assert!(store.set_bytes(PortraitKey::Local(0), &[]), "empty clears");
        assert!(store.bytes(PortraitKey::Local(0)).is_none());
    }

    #[test]
    fn animated_pictures_split_into_frames_and_follow_the_clock() {
        let mut store = PortraitStore::new();
        let file = encode_animated_portrait(3, 4, &[100, 300], &jpeg(7)).unwrap();
        let sheet = || BitmapRgba::new(3, 8, (0..96).map(|i| i as u8).collect()).unwrap();
        assert!(store.set_bytes(PortraitKey::Online(1), &file));
        let req = store.take_decode_requests().pop().unwrap();
        assert_eq!(&*req.bytes, &jpeg(7)[..], "the shell only decodes the picture");
        assert!(store.is_animated(PortraitKey::Online(1)));
        // A sheet that does not split into two frames is refused.
        assert!(!store.decoded(PortraitKey::Online(1), req.generation, BitmapRgba::new(3, 7, vec![0; 84]).unwrap()));
        assert!(store.decoded(PortraitKey::Online(1), req.generation, sheet()));
        store.animate(50.0);
        let first = store.online_sprites()[1].clone().unwrap();
        assert_eq!(first.image.height, 4);
        assert_eq!(first.image.data[0], 0);
        store.animate(150.0);
        let second = store.online_sprites()[1].clone().unwrap();
        assert_eq!(second.image.data[0], 48, "the second frame starts half way down the sheet");
        store.animate(410.0);
        assert!(Arc::ptr_eq(store.online_sprites()[1].as_ref().unwrap(), &first), "the loop restarts");

        // A picked animated picture shows at once; only local changes ask for a redraw.
        assert!(store.set_picked(PortraitKey::Local(2), file.clone(), sheet()));
        assert!(store.animate(150.0));
        assert!(!store.animate(160.0));
        assert_eq!(store.local_files()[2].as_deref(), Some(&file[..]));
        assert!(replay_portrait_files(&store.local_files(), 2).is_empty(), "seat 2 is outside a 2-player game");
        assert_eq!(replay_portrait_files(&store.local_files(), 3), [(2, file.clone())]);

        // Replay pictures are their own set.
        assert!(store.set_bytes(PortraitKey::Replay(0), &jpeg(1)));
        assert!(store.local_sprites()[0].is_none() && store.online_sprites()[0].is_none());
        store.clear_replay();
        assert!(store.bytes(PortraitKey::Replay(0)).is_none());
    }
}
