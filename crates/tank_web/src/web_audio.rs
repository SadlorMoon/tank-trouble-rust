//! Pure-Rust `web-sys` Web Audio API mixer for 4399 TankTrouble (`WebAudioMixer`).
//!
//! Features:
//! - Loads built-in `/assets/sounds/manifest.json` (with fallback `/assets/sounds/4399_original/manifest.json`)
//!   using a zero-dependency pure-Rust JSON manifest parser (no `serde_json` in WASM).
//! - Supports community sound mod pack hot-swapping (`set_sound_pack`) overlaid on top of
//!   `4399_original` raw buffers, with automatic per-clip fallback if a mod clip is missing or
//!   fails `decodeAudioData`.
//! - Copies each `Vec<u8>` into a fresh `js_sys::Uint8Array` before `decodeAudioData` so browser
//!   `ArrayBuffer` detachment never corrupts cached raw byte buffers.
//! - Handles iOS Safari / mobile Web Audio gesture unlock (`AudioContext` + `webkitAudioContext`
//!   fallback), background/lock-screen `suspended` / `"interrupted"` auto-`resume()`, `-10dB`
//!   `DynamicsCompressorNode` anti-clipping limiter, 16-voice concurrency cap, per-stem cooldowns,
//!   and `(owner, stem)` looping nodes (e.g. `gatling_motor`).

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;

use wasm_bindgen::closure::Closure;
use wasm_bindgen::prelude::*;
use wasm_bindgen::JsCast;
use web_sys::{
    AddEventListenerOptions, AudioBuffer, AudioBufferSourceNode, AudioContext, AudioContextState,
    AudioNode, DynamicsCompressorNode, Event, EventTarget, GainNode, Performance, Response, Window,
};

const DEFAULT_PACK_ID: &str = "4399_original";
const PRIMARY_SOUNDS_BASE: &str = "/assets/sounds";
const FALLBACK_SOUNDS_BASE: &str = "/assets/sounds/4399_original";
const DEFAULT_MASTER_VOLUME: f32 = 0.72;
const MAX_ACTIVE_VOICES: usize = 16;

fn stop_source_node(src: &AudioBufferSourceNode) {
    if let Ok(stop_val) = js_sys::Reflect::get(src.as_ref(), &JsValue::from_str("stop")) {
        if let Ok(stop_fn) = stop_val.dyn_into::<js_sys::Function>() {
            let _ = stop_fn.call0(src.as_ref());
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct ManifestClipEntry {
    stem: String,
    file: String,
}

struct ActiveLoopVoice {
    source: AudioBufferSourceNode,
    gain: GainNode,
}

/// Pure-Rust Web Audio API mixer keyed by canonical lowercase sound stems (`"bullet"`,
/// `"gatling_motor"`, `"explosion"`, `"ui_click"`, etc.).
pub struct WebAudioMixer {
    window: Window,
    performance: Option<Performance>,
    ctx: Option<AudioContext>,
    compressor: Option<DynamicsCompressorNode>,
    master_gain: Option<GainNode>,
    default_base_url: String,
    default_loaded: bool,
    default_loading: bool,
    pending_pack_request: Option<(String, Option<String>)>,
    active_pack_id: String,
    pack_generation: u64,
    default_raw_buffers: HashMap<String, Vec<u8>>,
    active_raw_buffers: HashMap<String, Vec<u8>>,
    decoded_buffers: HashMap<String, AudioBuffer>,
    decoding_stems: HashSet<String>,
    muted: bool,
    volume: f32,
    active_voices: usize,
    next_voice_id: u64,
    last_played_ms: HashMap<String, f64>,
    desired_loops: HashMap<(usize,String),f32>,
    loops_in_background: bool,
    active_loops: HashMap<(usize, String), ActiveLoopVoice>,
    in_flight_voice_closures: HashMap<u64, Closure<dyn FnMut(Event)>>,
    retired_event_closures: Vec<Closure<dyn FnMut(Event)>>,
    in_flight_async_closures: HashMap<u64, Closure<dyn FnMut(JsValue)>>,
    retired_async_closures: Vec<Closure<dyn FnMut(JsValue)>>,
    next_async_cb_id: u64,
}

impl WebAudioMixer {
    /// Creates a new `WebAudioMixer` and immediately starts pre-fetching the built-in 4399 sound
    /// manifest and raw audio bytes in the background.
    pub fn new(window: Window) -> Rc<RefCell<Self>> {
        let performance = window.performance();
        let mixer = Rc::new(RefCell::new(Self {
            window,
            performance,
            ctx: None,
            compressor: None,
            master_gain: None,
            default_base_url: String::from(PRIMARY_SOUNDS_BASE),
            default_loaded: false,
            default_loading: false,
            pending_pack_request: None,
            active_pack_id: String::from(DEFAULT_PACK_ID),
            pack_generation: 1,
            default_raw_buffers: HashMap::with_capacity(32),
            active_raw_buffers: HashMap::with_capacity(32),
            decoded_buffers: HashMap::with_capacity(32),
            decoding_stems: HashSet::with_capacity(32),
            muted: false,
            volume: DEFAULT_MASTER_VOLUME,
            active_voices: 0,
            next_voice_id: 1,
            last_played_ms: HashMap::with_capacity(32),
            desired_loops: HashMap::with_capacity(8),
            loops_in_background: false,
            active_loops: HashMap::with_capacity(8),
            in_flight_voice_closures: HashMap::with_capacity(MAX_ACTIVE_VOICES + 2),
            retired_event_closures: Vec::new(),
            in_flight_async_closures: HashMap::with_capacity(64),
            retired_async_closures: Vec::new(),
            next_async_cb_id: 1,
        }));
        Self::start_default_pack_load(&mixer);
        mixer
    }

    /// Lazily initializes `AudioContext` (with `webkitAudioContext` fallback for older iOS Safari),
    /// builds the `-10dB` compressor + master gain graph, resumes `"suspended"` / `"interrupted"`
    /// contexts, and kicks off async `decodeAudioData` for any undecoded raw buffers.
    pub fn unlock_or_resume(this: &Rc<RefCell<Self>>) {
        let needs_default_fetch = {
            let Ok(mut m) = this.try_borrow_mut() else {
                return;
            };
            m.gc_retired_closures();

            if m.ctx.is_none() {
                if let Some(ctx) = create_audio_context(&m.window) {
                    let master = ctx.create_gain().ok();
                    if let Some(ref g) = master {
                        let target_gain = if m.muted { 0.0 } else { m.volume };
                        g.gain().set_value(target_gain);
                        let dest = ctx.destination();
                        let _ = g.connect_with_audio_node(dest.as_ref());
                    }

                    let comp = ctx.create_dynamics_compressor().ok();
                    if let (Some(ref c), Some(ref g)) = (&comp, &master) {
                        c.threshold().set_value(-10.0);
                        c.knee().set_value(12.0);
                        c.ratio().set_value(6.0);
                        c.attack().set_value(0.003);
                        c.release().set_value(0.18);
                        let g_node: &AudioNode = g.as_ref();
                        if c.connect_with_audio_node(g_node).is_err() {
                            // Fall back to direct master_gain routing if compressor link fails.
                        }
                    }

                    m.compressor = comp;
                    m.master_gain = master;
                    m.ctx = Some(ctx);
                }
            }

            if let Some(ref ctx) = m.ctx {
                if audio_context_needs_resume(ctx) {
                    let _ = ctx.resume();
                }
            }

            m.loops_in_background=false;
            m.restore_loops();
            !m.default_loaded && !m.default_loading
        };

        if needs_default_fetch {
            Self::start_default_pack_load(this);
        }
        Self::decode_pending_buffers(this);
    }

    /// Switches to `pack_id` (or resets to `"4399_original"` when `pack_id` is empty / `"default"`
    /// / `"4399_original"`). Custom packs overlay `default_raw_buffers` so missing or broken clips
    /// automatically fall back to built-in 4399 audio.
    pub fn set_sound_pack(this: &Rc<RefCell<Self>>, pack_id: &str, base_url: Option<&str>) {
        let clean_id = pack_id.trim();
        let requested_base = base_url
            .map(|s| s.trim().trim_end_matches('/').to_owned())
            .filter(|s| !s.is_empty());

        enum Action {
            QueueUntilDefaultReady,
            ResetToDefault,
            FetchCustom { id: String, base: String, gen: u64 },
        }

        let action = {
            let Ok(mut m) = this.try_borrow_mut() else {
                return;
            };
            m.gc_retired_closures();

            if !m.default_loaded {
                m.pending_pack_request = Some((clean_id.to_owned(), requested_base));
                Action::QueueUntilDefaultReady
            } else {
                let is_default = clean_id.is_empty()
                    || clean_id.eq_ignore_ascii_case("default")
                    || clean_id.eq_ignore_ascii_case(DEFAULT_PACK_ID)
                    || requested_base.as_deref() == Some(m.default_base_url.as_str());

                m.suspend_voices();
                m.pack_generation = m.pack_generation.wrapping_add(1);
                let gen = m.pack_generation;

                if is_default {
                    m.active_pack_id = String::from(DEFAULT_PACK_ID);
                    m.active_raw_buffers = m.default_raw_buffers.clone();
                    m.decoded_buffers.clear();
                    m.decoding_stems.clear();
                    Action::ResetToDefault
                } else {
                    let resolved_base = requested_base
                        .unwrap_or_else(|| format!("/mods/sounds/{}", encode_uri_segment(clean_id)));
                    Action::FetchCustom {
                        id: clean_id.to_owned(),
                        base: resolved_base,
                        gen,
                    }
                }
            }
        };

        match action {
            Action::QueueUntilDefaultReady => {
                Self::start_default_pack_load(this);
            }
            Action::ResetToDefault => {
                Self::decode_pending_buffers(this);
            }
            Action::FetchCustom { id, base, gen } => {
                Self::fetch_custom_pack(this, id, base, gen);
            }
        }
    }

    pub fn set_muted(&mut self, muted: bool) {
        self.muted = muted;
        self.sync_master_gain();
        if muted { self.suspend_voices(); } else { self.restore_loops(); }
    }

    #[inline]
    pub fn is_muted(&self) -> bool {
        self.muted
    }

    pub fn toggle_muted(&mut self) -> bool {
        let next = !self.muted;
        self.set_muted(next);
        next
    }

    pub fn set_volume(&mut self, volume: f32) {
        let clean = if volume.is_finite() {
            volume.clamp(0.0, 1.0)
        } else {
            DEFAULT_MASTER_VOLUME
        };
        self.volume = clean;
        self.sync_master_gain();
        if clean > 0.0 {self.restore_loops();} else {self.suspend_voices();}
    }

    #[inline]
    pub fn volume(&self) -> f32 {
        self.volume
    }

    #[inline]
    pub fn active_pack_id(&self) -> &str {
        &self.active_pack_id
    }

    #[inline]
    pub fn decoded_clip_count(&self) -> usize {
        self.decoded_buffers.len()
    }

    /// Plays a one-shot sound identified by `stem` with per-stem cooldown throttling and
    /// `MAX_ACTIVE_VOICES` polyphony limiting.
    pub fn play_stem(this: &Rc<RefCell<Self>>, stem: &str, volume_scale: f32) {
        let norm = normalize_stem(stem);
        if norm.is_empty() || !volume_scale.is_finite() || volume_scale <= 0.0 {
            return;
        }

        let mut needs_decode = false;
        {
            let Ok(mut m) = this.try_borrow_mut() else {
                return;
            };
            m.gc_retired_closures();

            if m.muted || m.volume <= 0.0 {
                return;
            }
            let Some(ctx) = m.ctx.clone() else {
                return;
            };
            if audio_context_needs_resume(&ctx) {
                let _ = ctx.resume();
            }
            if ctx.state() != AudioContextState::Running {
                return;
            }
            if m.active_voices >= MAX_ACTIVE_VOICES {
                return;
            }

            if m.decoded_buffers.len() < m.active_raw_buffers.len()
                && m.decoding_stems.is_empty()
            {
                needs_decode = true;
            }

            let Some(buffer) = m.resolve_decoded_buffer(&norm).cloned() else {
                // Kick off decode outside borrow if raw bytes exist but aren't decoded yet.
                if needs_decode {
                    drop(m);
                    Self::decode_pending_buffers(this);
                }
                return;
            };

            let now_ms = m.now_ms();
            let cooldown = clip_cooldown_ms(&norm);
            if let Some(&prev_ms) = m.last_played_ms.get(&norm) {
                if now_ms >= prev_ms && (now_ms - prev_ms) < cooldown {
                    return;
                }
            }

            let Some(bus_target) = m.bus_input_node() else {
                return;
            };
            let Ok(src) = ctx.create_buffer_source() else {
                return;
            };
            let Ok(voice_gain) = ctx.create_gain() else {
                return;
            };

            src.set_buffer(Some(&buffer));
            voice_gain
                .gain()
                .set_value(volume_scale.clamp(0.0, 2.0));

            let voice_gain_node: &AudioNode = voice_gain.as_ref();
            if src.connect_with_audio_node(voice_gain_node).is_err()
                || voice_gain.connect_with_audio_node(&bus_target).is_err()
            {
                return;
            }

            let voice_id = m.next_voice_id;
            m.next_voice_id = m.next_voice_id.wrapping_add(1);
            m.last_played_ms.insert(norm, now_ms);
            m.active_voices += 1;

            let weak = Rc::downgrade(this);
            let on_ended =
                Closure::<dyn FnMut(Event)>::own_assert_unwind_safe(move |_ev: Event| {
                    if let Some(rc) = weak.upgrade() {
                        if let Ok(mut inner) = rc.try_borrow_mut() {
                            inner.active_voices = inner.active_voices.saturating_sub(1);
                            if let Some(done_cb) = inner.in_flight_voice_closures.remove(&voice_id)
                            {
                                inner.retired_event_closures.push(done_cb);
                            }
                        }
                    }
                });

            let opts = AddEventListenerOptions::new();
            opts.set_once(true);
            let src_target: &EventTarget = src.as_ref();
            let _ = src_target.add_event_listener_with_callback_and_add_event_listener_options(
                "ended",
                on_ended.as_js_value().unchecked_ref::<js_sys::Function>(),
                &opts,
            );

            if src.start().is_ok() {
                m.in_flight_voice_closures.insert(voice_id, on_ended);
            } else {
                m.active_voices = m.active_voices.saturating_sub(1);
                let _ = src.disconnect();
                let _ = voice_gain.disconnect();
            }
        }

        if needs_decode {
            Self::decode_pending_buffers(this);
        }
    }

    /// Starts (or updates the gain of) a looping sound keyed by `(owner, stem)` (e.g.
    /// `gatling_motor`), avoiding duplicate stacked loops if already active.
    pub fn start_loop(&mut self, owner: usize, stem: &str, volume_scale: f32) {
        self.gc_retired_closures();
        let norm = normalize_stem(stem);
        if norm.is_empty() {
            return;
        }
        let clean_gain = if volume_scale.is_finite() {
            volume_scale.clamp(0.0, 2.0)
        } else {
            0.0
        };
        if clean_gain <= 0.0 {
            self.stop_loop(owner, &norm);
            return;
        }

        let key = (owner, norm.clone());
        self.desired_loops.insert(key.clone(),clean_gain);
        if self.muted || self.loops_in_background || self.volume<=0.0 {return;}
        if let Some(existing) = self.active_loops.get(&key) {
            existing.gain.gain().set_value(clean_gain);
            return;
        }

        let Some(ctx) = self.ctx.clone() else {
            return;
        };
        if ctx.state() == AudioContextState::Closed {
            return;
        }
        if audio_context_needs_resume(&ctx) {
            let _ = ctx.resume();
        }

        let Some(buffer) = self.resolve_decoded_buffer(&norm).cloned() else {
            return;
        };
        let Some(bus_target) = self.bus_input_node() else {
            return;
        };
        let Ok(src) = ctx.create_buffer_source() else {
            return;
        };
        let Ok(voice_gain) = ctx.create_gain() else {
            return;
        };

        src.set_buffer(Some(&buffer));
        src.set_loop(true);
        voice_gain.gain().set_value(clean_gain);

        let voice_gain_node: &AudioNode = voice_gain.as_ref();
        if src.connect_with_audio_node(voice_gain_node).is_err()
            || voice_gain.connect_with_audio_node(&bus_target).is_err()
        {
            return;
        }

        if src.start().is_ok() {
            self.active_loops.insert(
                key,
                ActiveLoopVoice {
                    source: src,
                    gain: voice_gain,
                },
            );
        } else {
            let _ = src.disconnect();
            let _ = voice_gain.disconnect();
        }
    }

    /// Stops and disconnects a specific `(owner, stem)` looping sound if active.
    pub fn stop_loop(&mut self, owner: usize, stem: &str) {
        let norm = normalize_stem(stem);
        if norm.is_empty() {
            return;
        }
        let key=(owner,norm);
        self.desired_loops.remove(&key);
        if let Some(loop_voice) = self.active_loops.remove(&key) {
            teardown_loop_voice(loop_voice);
        }
    }

    /// Stops and disconnects all active looping sounds across all owners.
    pub fn stop_all_loops(&mut self) {
        self.desired_loops.clear(); self.suspend_voices();
    }
    pub fn pause_for_background(&mut self) { self.loops_in_background=true; self.suspend_voices(); }
    fn restore_loops(&mut self) {
        if self.muted || self.loops_in_background || self.volume<=0.0 {return;}
        let wanted:Vec<_>=self.desired_loops.iter().filter(|(k,_)| !self.active_loops.contains_key(*k))
            .map(|(k,v)|(k.clone(),*v)).collect();
        for ((owner,stem),vol) in wanted {self.start_loop(owner,&stem,vol);}
    }
    fn suspend_voices(&mut self) {
        for (_, loop_voice) in self.active_loops.drain() {
            teardown_loop_voice(loop_voice);
        }
    }

    fn sync_master_gain(&self) {
        if let Some(ref g) = self.master_gain {
            let target = if self.muted { 0.0 } else { self.volume };
            g.gain().set_value(target);
        }
    }

    fn bus_input_node(&self) -> Option<AudioNode> {
        if let Some(ref c) = self.compressor {
            let node: &AudioNode = c.as_ref();
            return Some(node.clone());
        }
        if let Some(ref g) = self.master_gain {
            let node: &AudioNode = g.as_ref();
            return Some(node.clone());
        }
        None
    }

    fn resolve_decoded_buffer(&self, norm_stem: &str) -> Option<&AudioBuffer> {
        if let Some(buf) = self.decoded_buffers.get(norm_stem) {
            return Some(buf);
        }
        if norm_stem == "slider_click" {
            return self.decoded_buffers.get("ui_click");
        }
        None
    }

    fn now_ms(&self) -> f64 {
        self.performance
            .as_ref()
            .map(Performance::now)
            .unwrap_or_else(js_sys::Date::now)
    }

    fn gc_retired_closures(&mut self) {
        self.retired_event_closures.clear();
        self.retired_async_closures.clear();
    }

    fn register_async_closure(&mut self, cb: Closure<dyn FnMut(JsValue)>) -> u64 {
        let id = self.next_async_cb_id;
        self.next_async_cb_id = self.next_async_cb_id.wrapping_add(1);
        self.in_flight_async_closures.insert(id, cb);
        id
    }

    fn retire_async_pair(&mut self, id_a: u64, id_b: u64) {
        if let Some(cb) = self.in_flight_async_closures.remove(&id_a) {
            self.retired_async_closures.push(cb);
        }
        if let Some(cb) = self.in_flight_async_closures.remove(&id_b) {
            self.retired_async_closures.push(cb);
        }
    }

    fn start_default_pack_load(this: &Rc<RefCell<Self>>) {
        let window = {
            let Ok(mut m) = this.try_borrow_mut() else {
                return;
            };
            if m.default_loaded || m.default_loading {
                return;
            }
            m.default_loading = true;
            m.window.clone()
        };

        Self::fetch_default_manifest_from(this, window, PRIMARY_SOUNDS_BASE, true);
    }

    fn fetch_default_manifest_from(
        this: &Rc<RefCell<Self>>,
        window: Window,
        base_url: &'static str,
        allow_fallback: bool,
    ) {
        let url = format!("{base_url}/manifest.json");
        let promise = window.fetch_with_str(&url);

        let weak_ok = Rc::downgrade(this);
        let weak_err = Rc::downgrade(this);
        let win_ok = window.clone();
        let win_err = window;

        let pair_ids: Rc<RefCell<(u64, u64)>> = Rc::new(RefCell::new((0, 0)));
        let pair_ok = pair_ids.clone();
        let pair_err = pair_ids.clone();

        let on_resp = Closure::<dyn FnMut(JsValue)>::own_assert_unwind_safe(move |val: JsValue| {
            let Some(rc) = weak_ok.upgrade() else {
                return;
            };
            let (id_a, id_b) = *pair_ok.borrow();
            if let Ok(mut m) = rc.try_borrow_mut() {
                m.retire_async_pair(id_a, id_b);
            }

            let Some(resp) = val.dyn_into::<Response>().ok().filter(Response::ok) else {
                if allow_fallback {
                    Self::fetch_default_manifest_from(&rc, win_ok.clone(), FALLBACK_SOUNDS_BASE, false);
                } else if let Ok(mut m) = rc.try_borrow_mut() {
                    m.default_loading = false;
                }
                return;
            };

            let Ok(text_promise) = resp.text() else {
                if let Ok(mut m) = rc.try_borrow_mut() {
                    m.default_loading = false;
                }
                return;
            };

            Self::await_default_manifest_text(&rc, win_ok.clone(), base_url, allow_fallback, text_promise);
        });

        let on_err = Closure::<dyn FnMut(JsValue)>::own_assert_unwind_safe(move |_err: JsValue| {
            let Some(rc) = weak_err.upgrade() else {
                return;
            };
            let (id_a, id_b) = *pair_err.borrow();
            if let Ok(mut m) = rc.try_borrow_mut() {
                m.retire_async_pair(id_a, id_b);
            }
            if allow_fallback {
                Self::fetch_default_manifest_from(&rc, win_err.clone(), FALLBACK_SOUNDS_BASE, false);
            } else if let Ok(mut m) = rc.try_borrow_mut() {
                m.default_loading = false;
            }
        });

        let _ = promise.then2(&on_resp, &on_err);
        if let Ok(mut m) = this.try_borrow_mut() {
            let a = m.register_async_closure(on_resp);
            let b = m.register_async_closure(on_err);
            *pair_ids.borrow_mut() = (a, b);
        }
    }

    fn await_default_manifest_text(
        this: &Rc<RefCell<Self>>,
        window: Window,
        base_url: &'static str,
        allow_fallback: bool,
        text_promise: js_sys::Promise,
    ) {
        let weak_ok = Rc::downgrade(this);
        let weak_err = Rc::downgrade(this);
        let win_ok = window.clone();
        let win_err = window;

        let pair_ids: Rc<RefCell<(u64, u64)>> = Rc::new(RefCell::new((0, 0)));
        let pair_ok = pair_ids.clone();
        let pair_err = pair_ids.clone();

        let on_text = Closure::<dyn FnMut(JsValue)>::own_assert_unwind_safe(move |val: JsValue| {
            let Some(rc) = weak_ok.upgrade() else {
                return;
            };
            let (id_a, id_b) = *pair_ok.borrow();
            if let Ok(mut m) = rc.try_borrow_mut() {
                m.retire_async_pair(id_a, id_b);
            }

            let text = val.as_string().unwrap_or_default();
            let entries = parse_sound_manifest(&text);
            if entries.is_empty() && allow_fallback {
                Self::fetch_default_manifest_from(&rc, win_ok.clone(), FALLBACK_SOUNDS_BASE, false);
                return;
            }

            if let Ok(mut m) = rc.try_borrow_mut() {
                m.default_base_url = String::from(base_url);
            }
            Self::fetch_entries_into_map(&rc, win_ok.clone(), base_url, entries, None);
        });

        let on_err = Closure::<dyn FnMut(JsValue)>::own_assert_unwind_safe(move |_err: JsValue| {
            let Some(rc) = weak_err.upgrade() else {
                return;
            };
            let (id_a, id_b) = *pair_err.borrow();
            if let Ok(mut m) = rc.try_borrow_mut() {
                m.retire_async_pair(id_a, id_b);
            }
            if allow_fallback {
                Self::fetch_default_manifest_from(&rc, win_err.clone(), FALLBACK_SOUNDS_BASE, false);
            } else if let Ok(mut m) = rc.try_borrow_mut() {
                m.default_loading = false;
            }
        });

        let _ = text_promise.then2(&on_text, &on_err);
        if let Ok(mut m) = this.try_borrow_mut() {
            let a = m.register_async_closure(on_text);
            let b = m.register_async_closure(on_err);
            *pair_ids.borrow_mut() = (a, b);
        }
    }

    fn fetch_custom_pack(
        this: &Rc<RefCell<Self>>,
        pack_id: String,
        base_url: String,
        expected_gen: u64,
    ) {
        let window = {
            let Ok(m) = this.try_borrow() else {
                return;
            };
            m.window.clone()
        };

        let manifest_url = format!("{base_url}/manifest.json");
        let promise = window.fetch_with_str(&manifest_url);

        let weak_ok = Rc::downgrade(this);
        let weak_err = Rc::downgrade(this);
        let win_ok = window;
        let pair_ids: Rc<RefCell<(u64, u64)>> = Rc::new(RefCell::new((0, 0)));
        let pair_ok = pair_ids.clone();
        let pair_err = pair_ids.clone();
        let pack_err_fallback = pack_id.clone();

        let on_resp = Closure::<dyn FnMut(JsValue)>::own_assert_unwind_safe(move |val: JsValue| {
            let Some(rc) = weak_ok.upgrade() else {
                return;
            };
            let (id_a, id_b) = *pair_ok.borrow();
            if let Ok(mut m) = rc.try_borrow_mut() {
                m.retire_async_pair(id_a, id_b);
                if m.pack_generation != expected_gen {
                    return;
                }
            }

            let Some(resp) = val.dyn_into::<Response>().ok().filter(Response::ok) else {
                Self::apply_fallback_default_on_custom_error(&rc, expected_gen, &pack_id);
                return;
            };
            let Ok(text_promise) = resp.text() else {
                Self::apply_fallback_default_on_custom_error(&rc, expected_gen, &pack_id);
                return;
            };

            let weak_txt_ok = Rc::downgrade(&rc);
            let weak_txt_err = Rc::downgrade(&rc);
            let win_clips = win_ok.clone();
            let base_clips = base_url.clone();
            let id_ok = pack_id.clone();
            let id_err = pack_id.clone();
            let txt_pair: Rc<RefCell<(u64, u64)>> = Rc::new(RefCell::new((0, 0)));
            let txt_pair_ok = txt_pair.clone();
            let txt_pair_err = txt_pair.clone();

            let on_text =
                Closure::<dyn FnMut(JsValue)>::own_assert_unwind_safe(move |txt_val: JsValue| {
                    let Some(rc2) = weak_txt_ok.upgrade() else {
                        return;
                    };
                    let (ta, tb) = *txt_pair_ok.borrow();
                    if let Ok(mut m) = rc2.try_borrow_mut() {
                        m.retire_async_pair(ta, tb);
                        if m.pack_generation != expected_gen {
                            return;
                        }
                    }
                    let text = txt_val.as_string().unwrap_or_default();
                    let entries = parse_sound_manifest(&text);
                    Self::fetch_entries_into_map(
                        &rc2,
                        win_clips.clone(),
                        &base_clips,
                        entries,
                        Some((id_ok.clone(), expected_gen)),
                    );
                });

            let on_txt_err =
                Closure::<dyn FnMut(JsValue)>::own_assert_unwind_safe(move |_e: JsValue| {
                    let Some(rc2) = weak_txt_err.upgrade() else {
                        return;
                    };
                    let (ta, tb) = *txt_pair_err.borrow();
                    if let Ok(mut m) = rc2.try_borrow_mut() {
                        m.retire_async_pair(ta, tb);
                    }
                    Self::apply_fallback_default_on_custom_error(&rc2, expected_gen, &id_err);
                });

            let _ = text_promise.then2(&on_text, &on_txt_err);
            if let Ok(mut m) = rc.try_borrow_mut() {
                let ta = m.register_async_closure(on_text);
                let tb = m.register_async_closure(on_txt_err);
                *txt_pair.borrow_mut() = (ta, tb);
            };
        });

        let on_err = Closure::<dyn FnMut(JsValue)>::own_assert_unwind_safe(move |_err: JsValue| {
            let Some(rc) = weak_err.upgrade() else {
                return;
            };
            let (id_a, id_b) = *pair_err.borrow();
            if let Ok(mut m) = rc.try_borrow_mut() {
                m.retire_async_pair(id_a, id_b);
            }
            Self::apply_fallback_default_on_custom_error(&rc, expected_gen, &pack_err_fallback);
        });

        let _ = promise.then2(&on_resp, &on_err);
        if let Ok(mut m) = this.try_borrow_mut() {
            let a = m.register_async_closure(on_resp);
            let b = m.register_async_closure(on_err);
            *pair_ids.borrow_mut() = (a, b);
        }
    }

    fn apply_fallback_default_on_custom_error(
        this: &Rc<RefCell<Self>>,
        expected_gen: u64,
        _failed_id: &str,
    ) {
        let should_decode = {
            let Ok(mut m) = this.try_borrow_mut() else {
                return;
            };
            if m.pack_generation != expected_gen {
                return;
            }
            m.active_pack_id = String::from(DEFAULT_PACK_ID);
            m.active_raw_buffers = m.default_raw_buffers.clone();
            m.decoded_buffers.clear();
            m.decoding_stems.clear();
            m.ctx.is_some()
        };
        if should_decode {
            Self::decode_pending_buffers(this);
        }
    }

    /// Concurrently fetches a list of `(stem, file)` audio clips under `base_url`.
    /// When `custom_overlay` is `None`, populates `default_raw_buffers`.
    /// When `custom_overlay` is `Some((pack_id, expected_gen))`, clones `default_raw_buffers` as
    /// the base and overlays fetched custom clips on top.
    fn fetch_entries_into_map(
        this: &Rc<RefCell<Self>>,
        window: Window,
        base_url: &str,
        entries: Vec<ManifestClipEntry>,
        custom_overlay: Option<(String, u64)>,
    ) {
        if entries.is_empty() {
            Self::finalize_fetched_pack(this, HashMap::new(), custom_overlay);
            return;
        }

        struct BatchCollector {
            total: usize,
            completed: usize,
            files: HashMap<String, Vec<u8>>,
        }

        let collector = Rc::new(RefCell::new(BatchCollector {
            total: entries.len(),
            completed: 0,
            files: HashMap::with_capacity(entries.len()),
        }));

        for entry in entries {
            let file_url = format!("{}/{}", base_url.trim_end_matches('/'), entry.file.trim_start_matches('/'));
            let fetch_promise = window.fetch_with_str(&file_url);
            let stem = entry.stem;

            let weak_ok = Rc::downgrade(this);
            let weak_err = Rc::downgrade(this);
            let col_ok = collector.clone();
            let col_err = collector.clone();
            let overlay_ok = custom_overlay.clone();
            let overlay_err = custom_overlay.clone();
            let pair_ids: Rc<RefCell<(u64, u64)>> = Rc::new(RefCell::new((0, 0)));
            let pair_ok = pair_ids.clone();
            let pair_err = pair_ids.clone();

            let on_resp =
                Closure::<dyn FnMut(JsValue)>::own_assert_unwind_safe(move |val: JsValue| {
                    let Some(rc) = weak_ok.upgrade() else {
                        return;
                    };
                    let (id_a, id_b) = *pair_ok.borrow();
                    if let Ok(mut m) = rc.try_borrow_mut() {
                        m.retire_async_pair(id_a, id_b);
                    }

                    let Some(resp) = val.dyn_into::<Response>().ok().filter(Response::ok) else {
                        let done = {
                            let mut c = col_ok.borrow_mut();
                            c.completed += 1;
                            if c.completed >= c.total {
                                Some(std::mem::take(&mut c.files))
                            } else {
                                None
                            }
                        };
                        if let Some(files) = done {
                            Self::finalize_fetched_pack(&rc, files, overlay_ok.clone());
                        }
                        return;
                    };

                    let Ok(buf_promise) = resp.array_buffer() else {
                        let done = {
                            let mut c = col_ok.borrow_mut();
                            c.completed += 1;
                            if c.completed >= c.total {
                                Some(std::mem::take(&mut c.files))
                            } else {
                                None
                            }
                        };
                        if let Some(files) = done {
                            Self::finalize_fetched_pack(&rc, files, overlay_ok.clone());
                        }
                        return;
                    };

                    let weak_buf_ok = Rc::downgrade(&rc);
                    let weak_buf_err = Rc::downgrade(&rc);
                    let col_buf_ok = col_ok.clone();
                    let col_buf_err = col_ok.clone();
                    let stem_buf = stem.clone();
                    let ov_buf_ok = overlay_ok.clone();
                    let ov_buf_err = overlay_ok.clone();
                    let buf_pair: Rc<RefCell<(u64, u64)>> = Rc::new(RefCell::new((0, 0)));
                    let buf_pair_ok = buf_pair.clone();
                    let buf_pair_err = buf_pair.clone();

                    let on_buf = Closure::<dyn FnMut(JsValue)>::own_assert_unwind_safe(
                        move |buf_val: JsValue| {
                            let Some(rc2) = weak_buf_ok.upgrade() else {
                                return;
                            };
                            let (ba, bb) = *buf_pair_ok.borrow();
                            if let Ok(mut m) = rc2.try_borrow_mut() {
                                m.retire_async_pair(ba, bb);
                            }
                            let bytes = js_sys::Uint8Array::new(&buf_val).to_vec();
                            let done = {
                                let mut c = col_buf_ok.borrow_mut();
                                if !bytes.is_empty() {
                                    c.files.insert(stem_buf.clone(), bytes);
                                }
                                c.completed += 1;
                                if c.completed >= c.total {
                                    Some(std::mem::take(&mut c.files))
                                } else {
                                    None
                                }
                            };
                            if let Some(files) = done {
                                Self::finalize_fetched_pack(&rc2, files, ov_buf_ok.clone());
                            }
                        },
                    );

                    let on_buf_err = Closure::<dyn FnMut(JsValue)>::own_assert_unwind_safe(
                        move |_e: JsValue| {
                            let Some(rc2) = weak_buf_err.upgrade() else {
                                return;
                            };
                            let (ba, bb) = *buf_pair_err.borrow();
                            if let Ok(mut m) = rc2.try_borrow_mut() {
                                m.retire_async_pair(ba, bb);
                            }
                            let done = {
                                let mut c = col_buf_err.borrow_mut();
                                c.completed += 1;
                                if c.completed >= c.total {
                                    Some(std::mem::take(&mut c.files))
                                } else {
                                    None
                                }
                            };
                            if let Some(files) = done {
                                Self::finalize_fetched_pack(&rc2, files, ov_buf_err.clone());
                            }
                        },
                    );

                    let _ = buf_promise.then2(&on_buf, &on_buf_err);
                    if let Ok(mut m) = rc.try_borrow_mut() {
                        let ba = m.register_async_closure(on_buf);
                        let bb = m.register_async_closure(on_buf_err);
                        *buf_pair.borrow_mut() = (ba, bb);
                    };
                });

            let on_err =
                Closure::<dyn FnMut(JsValue)>::own_assert_unwind_safe(move |_err: JsValue| {
                    let Some(rc) = weak_err.upgrade() else {
                        return;
                    };
                    let (id_a, id_b) = *pair_err.borrow();
                    if let Ok(mut m) = rc.try_borrow_mut() {
                        m.retire_async_pair(id_a, id_b);
                    }
                    let done = {
                        let mut c = col_err.borrow_mut();
                        c.completed += 1;
                        if c.completed >= c.total {
                            Some(std::mem::take(&mut c.files))
                        } else {
                            None
                        }
                    };
                    if let Some(files) = done {
                        Self::finalize_fetched_pack(&rc, files, overlay_err.clone());
                    }
                });

            let _ = fetch_promise.then2(&on_resp, &on_err);
            if let Ok(mut m) = this.try_borrow_mut() {
                let a = m.register_async_closure(on_resp);
                let b = m.register_async_closure(on_err);
                *pair_ids.borrow_mut() = (a, b);
            }
        }
    }

    fn finalize_fetched_pack(
        this: &Rc<RefCell<Self>>,
        fetched_files: HashMap<String, Vec<u8>>,
        custom_overlay: Option<(String, u64)>,
    ) {
        let mut deferred_pack: Option<(String, Option<String>)> = None;
        let mut should_decode = false;

        {
            let Ok(mut m) = this.try_borrow_mut() else {
                return;
            };
            match custom_overlay {
                None => {
                    m.default_raw_buffers = fetched_files;
                    m.default_loaded = true;
                    m.default_loading = false;
                    if let Some(req) = m.pending_pack_request.take() {
                        deferred_pack = Some(req);
                    } else if m.active_pack_id == DEFAULT_PACK_ID {
                        m.active_raw_buffers = m.default_raw_buffers.clone();
                        m.decoded_buffers.clear();
                        m.decoding_stems.clear();
                        should_decode = m.ctx.is_some();
                    }
                }
                Some((pack_id, expected_gen)) => {
                    if m.pack_generation != expected_gen {
                        return;
                    }
                    let mut merged = m.default_raw_buffers.clone();
                    for (stem, bytes) in fetched_files {
                        if !bytes.is_empty() {
                            merged.insert(stem, bytes);
                        }
                    }
                    m.active_pack_id = pack_id;
                    m.active_raw_buffers = merged;
                    m.decoded_buffers.clear();
                    m.decoding_stems.clear();
                    should_decode = m.ctx.is_some();
                }
            }
        }

        if let Some((pack_id, base_url)) = deferred_pack {
            Self::set_sound_pack(this, &pack_id, base_url.as_deref());
        } else if should_decode {
            Self::decode_pending_buffers(this);
        }
    }

    /// Decodes any entries in `active_raw_buffers` not yet in `decoded_buffers` or `decoding_stems`.
    /// Copies raw bytes into a brand-new `js_sys::Uint8Array` so browser `ArrayBuffer` detachment
    /// never touches Rust's cached `Vec<u8>`.
    fn decode_pending_buffers(this: &Rc<RefCell<Self>>) {
        let (ctx, gen, is_custom_pack, jobs) = {
            let Ok(mut m) = this.try_borrow_mut() else {
                return;
            };
            let Some(ctx) = m.ctx.clone() else {
                return;
            };
            if ctx.state() == AudioContextState::Closed {
                return;
            }
            let gen = m.pack_generation;
            let is_custom = m.active_pack_id != DEFAULT_PACK_ID;
            let mut pending: Vec<(String, Vec<u8>)> = Vec::new();
            for (stem, bytes) in &m.active_raw_buffers {
                if !bytes.is_empty()
                    && !m.decoded_buffers.contains_key(stem)
                    && !m.decoding_stems.contains(stem)
                {
                    pending.push((stem.clone(), bytes.clone()));
                }
            }
            for (stem, _) in &pending {
                m.decoding_stems.insert(stem.clone());
            }
            (ctx, gen, is_custom, pending)
        };

        for (stem, bytes) in jobs {
            Self::decode_single_clip(this, &ctx, gen, stem, &bytes, is_custom_pack);
        }
    }

    fn decode_single_clip(
        this: &Rc<RefCell<Self>>,
        ctx: &AudioContext,
        expected_gen: u64,
        stem: String,
        raw_bytes: &[u8],
        allow_default_fallback: bool,
    ) {
        let js_copy = js_sys::Uint8Array::from(raw_bytes);
        let array_buf = js_copy.buffer();
        let Ok(decode_promise) = ctx.decode_audio_data(&array_buf) else {
            if let Ok(mut m) = this.try_borrow_mut() {
                if m.pack_generation == expected_gen {
                    m.decoding_stems.remove(&stem);
                }
            }
            if allow_default_fallback {
                Self::try_decode_default_fallback(this, expected_gen, &stem);
            }
            return;
        };

        let weak_ok = Rc::downgrade(this);
        let weak_err = Rc::downgrade(this);
        let stem_ok = stem.clone();
        let stem_err = stem;
        let pair_ids: Rc<RefCell<(u64, u64)>> = Rc::new(RefCell::new((0, 0)));
        let pair_ok = pair_ids.clone();
        let pair_err = pair_ids.clone();

        let on_decoded =
            Closure::<dyn FnMut(JsValue)>::own_assert_unwind_safe(move |val: JsValue| {
                let Some(rc) = weak_ok.upgrade() else {
                    return;
                };
                let (id_a, id_b) = *pair_ok.borrow();
                if let Ok(audio_buf) = val.dyn_into::<AudioBuffer>() {
                    if let Ok(mut m) = rc.try_borrow_mut() {
                        m.retire_async_pair(id_a, id_b);
                        if m.pack_generation == expected_gen {
                            m.decoding_stems.remove(&stem_ok);
                            m.decoded_buffers.insert(stem_ok.clone(), audio_buf);
                            m.restore_loops();
                        }
                    }
                } else {
                    if let Ok(mut m) = rc.try_borrow_mut() {
                        m.retire_async_pair(id_a, id_b);
                        if m.pack_generation == expected_gen {
                            m.decoding_stems.remove(&stem_ok);
                        }
                    }
                    if allow_default_fallback {
                        Self::try_decode_default_fallback(&rc, expected_gen, &stem_ok);
                    }
                }
            });

        let on_err = Closure::<dyn FnMut(JsValue)>::own_assert_unwind_safe(move |_err: JsValue| {
            let Some(rc) = weak_err.upgrade() else {
                return;
            };
            let (id_a, id_b) = *pair_err.borrow();
            if let Ok(mut m) = rc.try_borrow_mut() {
                m.retire_async_pair(id_a, id_b);
                if m.pack_generation == expected_gen {
                    m.decoding_stems.remove(&stem_err);
                }
            }
            if allow_default_fallback {
                Self::try_decode_default_fallback(&rc, expected_gen, &stem_err);
            }
        });

        let _ = decode_promise.then2(&on_decoded, &on_err);
        if let Ok(mut m) = this.try_borrow_mut() {
            let a = m.register_async_closure(on_decoded);
            let b = m.register_async_closure(on_err);
            *pair_ids.borrow_mut() = (a, b);
        }
    }

    fn try_decode_default_fallback(this: &Rc<RefCell<Self>>, expected_gen: u64, stem: &str) {
        let fallback_job = {
            let Ok(mut m) = this.try_borrow_mut() else {
                return;
            };
            if m.pack_generation != expected_gen {
                return;
            }
            let Some(ctx) = m.ctx.clone() else {
                return;
            };
            let Some(fb_bytes) = m.default_raw_buffers.get(stem).cloned() else {
                return;
            };
            if fb_bytes.is_empty() {
                return;
            }
            m.decoding_stems.insert(stem.to_owned());
            Some((ctx, fb_bytes))
        };

        if let Some((ctx, fb_bytes)) = fallback_job {
            Self::decode_single_clip(this, &ctx, expected_gen, stem.to_owned(), &fb_bytes, false);
        }
    }
}

fn teardown_loop_voice(voice: ActiveLoopVoice) {
    stop_source_node(&voice.source);
    let _ = voice.source.disconnect();
    let _ = voice.gain.disconnect();
}

fn create_audio_context(window: &Window) -> Option<AudioContext> {
    if let Ok(ctx) = AudioContext::new() {
        return Some(ctx);
    }
    let ctor_val =
        js_sys::Reflect::get(window.as_ref(), &JsValue::from_str("webkitAudioContext")).ok()?;
    let ctor_fn = ctor_val.dyn_into::<js_sys::Function>().ok()?;
    let instance = js_sys::Reflect::construct(&ctor_fn, &js_sys::Array::new()).ok()?;
    if instance.is_null() || instance.is_undefined() {
        return None;
    }
    Some(instance.unchecked_into::<AudioContext>())
}

fn audio_context_needs_resume(ctx: &AudioContext) -> bool {
    let state = ctx.state();
    if state == AudioContextState::Running || state == AudioContextState::Closed {
        return false;
    }
    if state == AudioContextState::Suspended {
        return true;
    }
    // iOS Safari reports `"interrupted"` after lock-screen / phone call / app switch,
    // which maps outside standard WebIDL `AudioContextState`.
    let raw_state = js_sys::Reflect::get(ctx.as_ref(), &JsValue::from_str("state"))
        .ok()
        .and_then(|v| v.as_string());
    matches!(
        raw_state.as_deref(),
        Some("suspended" | "interrupted")
    )
}

fn clip_cooldown_ms(norm_stem: &str) -> f64 {
    match norm_stem {
        "bullet" => 35.0,
        s if s.starts_with("fragment_hit") => 55.0,
        "poof" => 45.0,
        s if s.starts_with("explosion") || s == "burst" => 65.0,
        "crate_land" => 55.0,
        "gatling_start" | "gatling_stop" | "gatling_motor" => 110.0,
        "homing_ping" => 110.0,
        "remote_signal" => 150.0,
        _ => 28.0,
    }
}

fn normalize_stem(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return String::new();
    }
    let basename = trimmed
        .rsplit(['/', '\\'])
        .next()
        .unwrap_or(trimmed);
    let without_ext = strip_audio_extension(basename);
    let mut out = String::with_capacity(without_ext.len());
    for ch in without_ext.chars() {
        if ch == '-' || ch == ' ' {
            out.push('_');
        } else {
            out.push(ch.to_ascii_lowercase());
        }
    }
    out
}

fn strip_audio_extension(name: &str) -> &str {
    for ext in [".wav", ".ogg", ".mp3", ".webm", ".m4a", ".flac", ".aac"] {
        if name.len() > ext.len() && name[name.len() - ext.len()..].eq_ignore_ascii_case(ext) {
            return &name[..name.len() - ext.len()];
        }
    }
    name
}

fn encode_uri_segment(s: &str) -> String {
    use core::fmt::Write as _;
    let mut out = String::with_capacity(s.len());
    for &b in s.as_bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(b as char);
        } else {
            let _ = write!(out, "%{b:02X}");
        }
    }
    out
}

// ============================================================================
// Pure-Rust zero-dependency sound `manifest.json` parser (`entries` + `clips`)
// ============================================================================

#[derive(Debug)]
enum MiniJson {
    Null,
    Bool(bool),
    Number,
    Str(String),
    Array(Vec<MiniJson>),
    Object(Vec<(String, MiniJson)>),
}

impl MiniJson {
    fn get(&self, key: &str) -> Option<&MiniJson> {
        match self {
            MiniJson::Object(pairs) => pairs.iter().rev().find(|(k, _)| k == key).map(|(_, v)| v),
            _ => None,
        }
    }

    fn as_str(&self) -> Option<&str> {
        match self {
            MiniJson::Str(s) => Some(s.as_str()),
            _ => None,
        }
    }

    fn as_bool(&self) -> Option<bool> {
        match self {
            MiniJson::Bool(b) => Some(*b),
            _ => None,
        }
    }
}

struct JsonScanner<'a> {
    bytes: &'a [u8],
    pos: usize,
}

impl<'a> JsonScanner<'a> {
    fn new(input: &'a str) -> Self {
        let stripped = input.strip_prefix('\u{feff}').unwrap_or(input);
        Self {
            bytes: stripped.as_bytes(),
            pos: 0,
        }
    }

    fn skip_ws(&mut self) {
        while self.pos < self.bytes.len()
            && matches!(self.bytes[self.pos], b' ' | b'\t' | b'\r' | b'\n')
        {
            self.pos += 1;
        }
    }

    fn peek(&mut self) -> Option<u8> {
        self.skip_ws();
        self.bytes.get(self.pos).copied()
    }

    fn parse_value(&mut self, depth: usize) -> Option<MiniJson> {
        if depth > 32 {
            return None;
        }
        match self.peek()? {
            b'{' => self.parse_object(depth + 1),
            b'[' => self.parse_array(depth + 1),
            b'"' => self.parse_string().map(MiniJson::Str),
            b't' => self.consume_literal(b"true").then_some(MiniJson::Bool(true)),
            b'f' => self
                .consume_literal(b"false")
                .then_some(MiniJson::Bool(false)),
            b'n' => self.consume_literal(b"null").then_some(MiniJson::Null),
            b'-' | b'0'..=b'9' => self.parse_number().then_some(MiniJson::Number),
            _ => None,
        }
    }

    fn consume_literal(&mut self, lit: &[u8]) -> bool {
        self.skip_ws();
        if self.bytes[self.pos..].starts_with(lit) {
            self.pos += lit.len();
            true
        } else {
            false
        }
    }

    fn parse_number(&mut self) -> bool {
        self.skip_ws();
        let start = self.pos;
        if self.pos < self.bytes.len() && self.bytes[self.pos] == b'-' {
            self.pos += 1;
        }
        let digits_start = self.pos;
        while self.pos < self.bytes.len() && self.bytes[self.pos].is_ascii_digit() {
            self.pos += 1;
        }
        if self.pos == digits_start {
            self.pos = start;
            return false;
        }
        if self.pos < self.bytes.len() && self.bytes[self.pos] == b'.' {
            self.pos += 1;
            let frac_start = self.pos;
            while self.pos < self.bytes.len() && self.bytes[self.pos].is_ascii_digit() {
                self.pos += 1;
            }
            if self.pos == frac_start {
                return false;
            }
        }
        if self.pos < self.bytes.len() && matches!(self.bytes[self.pos], b'e' | b'E') {
            self.pos += 1;
            if self.pos < self.bytes.len() && matches!(self.bytes[self.pos], b'+' | b'-') {
                self.pos += 1;
            }
            let exp_start = self.pos;
            while self.pos < self.bytes.len() && self.bytes[self.pos].is_ascii_digit() {
                self.pos += 1;
            }
            if self.pos == exp_start {
                return false;
            }
        }
        true
    }

    fn parse_string(&mut self) -> Option<String> {
        self.skip_ws();
        if self.pos >= self.bytes.len() || self.bytes[self.pos] != b'"' {
            return None;
        }
        self.pos += 1;
        let mut out = Vec::new();
        while self.pos < self.bytes.len() {
            let b = self.bytes[self.pos];
            self.pos += 1;
            match b {
                b'"' => return String::from_utf8(out).ok(),
                b'\\' => {
                    if self.pos >= self.bytes.len() {
                        return None;
                    }
                    let esc = self.bytes[self.pos];
                    self.pos += 1;
                    match esc {
                        b'"' | b'\\' | b'/' => out.push(esc),
                        b'b' => out.push(0x08),
                        b'f' => out.push(0x0C),
                        b'n' => out.push(b'\n'),
                        b'r' => out.push(b'\r'),
                        b't' => out.push(b'\t'),
                        b'u' => {
                            let code = self.parse_hex4()?;
                            let ch = char::from_u32(u32::from(code)).unwrap_or('\u{FFFD}');
                            let mut utf8 = [0u8; 4];
                            out.extend_from_slice(ch.encode_utf8(&mut utf8).as_bytes());
                        }
                        _ => return None,
                    }
                }
                c if c < 0x20 => return None,
                c => out.push(c),
            }
        }
        None
    }

    fn parse_hex4(&mut self) -> Option<u16> {
        if self.pos + 4 > self.bytes.len() {
            return None;
        }
        let mut val = 0u16;
        for _ in 0..4 {
            let b = self.bytes[self.pos];
            self.pos += 1;
            let d = match b {
                b'0'..=b'9' => u16::from(b - b'0'),
                b'a'..=b'f' => u16::from(b - b'a' + 10),
                b'A'..=b'F' => u16::from(b - b'A' + 10),
                _ => return None,
            };
            val = (val << 4) | d;
        }
        Some(val)
    }

    fn parse_array(&mut self, depth: usize) -> Option<MiniJson> {
        self.skip_ws();
        if self.pos >= self.bytes.len() || self.bytes[self.pos] != b'[' {
            return None;
        }
        self.pos += 1;
        let mut items = Vec::new();
        if self.peek()? == b']' {
            self.pos += 1;
            return Some(MiniJson::Array(items));
        }
        loop {
            items.push(self.parse_value(depth)?);
            match self.peek()? {
                b',' => self.pos += 1,
                b']' => {
                    self.pos += 1;
                    return Some(MiniJson::Array(items));
                }
                _ => return None,
            }
        }
    }

    fn parse_object(&mut self, depth: usize) -> Option<MiniJson> {
        self.skip_ws();
        if self.pos >= self.bytes.len() || self.bytes[self.pos] != b'{' {
            return None;
        }
        self.pos += 1;
        let mut pairs = Vec::new();
        if self.peek()? == b'}' {
            self.pos += 1;
            return Some(MiniJson::Object(pairs));
        }
        loop {
            let key = self.parse_string()?;
            if self.peek()? != b':' {
                return None;
            }
            self.pos += 1;
            let val = self.parse_value(depth)?;
            pairs.push((key, val));
            match self.peek()? {
                b',' => self.pos += 1,
                b'}' => {
                    self.pos += 1;
                    return Some(MiniJson::Object(pairs));
                }
                _ => return None,
            }
        }
    }
}

/// Parses both the built-in 4399 `"entries": [ ... ]` manifest format and community sound mod
/// `"clips": { ... }` dictionary format, filtering out `silent: true` and `placeholder: true`.
fn parse_sound_manifest(json_text: &str) -> Vec<ManifestClipEntry> {
    let mut scanner = JsonScanner::new(json_text);
    let Some(root) = scanner.parse_value(0) else {
        return Vec::new();
    };

    let mut out: Vec<ManifestClipEntry> = Vec::new();
    let mut index_by_stem: HashMap<String, usize> = HashMap::new();
    let mut push_or_replace = |stem: String, file: String| {
        if stem.is_empty() || file.is_empty() {
            return;
        }
        if let Some(&idx) = index_by_stem.get(&stem) {
            out[idx].file = file;
        } else {
            index_by_stem.insert(stem.clone(), out.len());
            out.push(ManifestClipEntry { stem, file });
        }
    };

    if let Some(MiniJson::Array(entries)) = root.get("entries") {
        for item in entries {
            let silent = item.get("silent").and_then(MiniJson::as_bool).unwrap_or(false);
            let placeholder = item
                .get("placeholder")
                .and_then(MiniJson::as_bool)
                .unwrap_or(false);
            if silent || placeholder {
                continue;
            }
            let Some(file_raw) = item.get("file").and_then(MiniJson::as_str) else {
                continue;
            };
            let file = file_raw.trim();
            if file.is_empty() {
                continue;
            }
            let stem = item
                .get("stem")
                .and_then(MiniJson::as_str)
                .map(normalize_stem)
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| normalize_stem(file));
            push_or_replace(stem, file.to_owned());
        }
    }

    if let Some(MiniJson::Object(clips)) = root.get("clips") {
        for (key, val) in clips {
            let stem = normalize_stem(key);
            if stem.is_empty() {
                continue;
            }
            match val {
                MiniJson::Str(file_str) => {
                    let file = file_str.trim();
                    if !file.is_empty() {
                        push_or_replace(stem, file.to_owned());
                    }
                }
                obj @ MiniJson::Object(_) => {
                    let silent = obj.get("silent").and_then(MiniJson::as_bool).unwrap_or(false);
                    let placeholder = obj
                        .get("placeholder")
                        .and_then(MiniJson::as_bool)
                        .unwrap_or(false);
                    if silent || placeholder {
                        continue;
                    }
                    if let Some(file) = obj.get("file").and_then(MiniJson::as_str) {
                        let clean_file = file.trim();
                        if !clean_file.is_empty() {
                            push_or_replace(stem, clean_file.to_owned());
                        }
                    }
                }
                _ => {}
            }
        }
    }

    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_real_4399_original_sound_manifest_filtering_silent_and_placeholders() {
        let raw = include_str!("../../../local_assets/sounds/4399_original/manifest.json");
        let entries = parse_sound_manifest(raw);
        let stems: HashMap<&str, &str> = entries
            .iter()
            .map(|e| (e.stem.as_str(), e.file.as_str()))
            .collect();

        // Audible built-in 4399 clips must be extracted accurately.
        assert_eq!(stems.get("bullet"), Some(&"bullet.wav"));
        assert_eq!(stems.get("laser"), Some(&"laser.wav"));
        assert_eq!(stems.get("gatling_motor"), Some(&"gatling_motor.wav"));
        assert_eq!(stems.get("gatling_start"), Some(&"gatling_start.wav"));
        assert_eq!(stems.get("gatling_stop"), Some(&"gatling_stop.wav"));
        assert_eq!(stems.get("explosion"), Some(&"explosion.wav"));
        assert_eq!(stems.get("explosion_layer"), Some(&"explosion_layer.wav"));
        assert_eq!(stems.get("ui_click"), Some(&"ui_click.wav"));
        assert_eq!(entries.len(), 25);

        // Silent / placeholder entries in 4399_original must be skipped.
        assert!(!stems.contains_key("bounce_0"));
        assert!(!stems.contains_key("bounce_1"));
        assert!(!stems.contains_key("empty_stream"));
        assert!(!stems.contains_key("click"));
        assert!(!stems.contains_key("crate_spawn"));
    }

    #[test]
    fn parses_community_mod_clips_dictionary_and_audible_overrides() {
        let mod_json = r#"{
            "name": "Retro Arcade Pack",
            "entries": [
                { "file": "gatling_shot.ogg", "silent": false },
                { "file": "ignored_silent.wav", "silent": true }
            ],
            "clips": {
                "Bullet.WAV": "custom_pew.mp3",
                "bounce_0": { "file": "ping_hi.ogg", "silent": false },
                "muted_clip": { "file": "mute.wav", "silent": true },
                "placeholder_clip": { "file": " stub.wav ", "placeholder": true }
            }
        }"#;

        let entries = parse_sound_manifest(mod_json);
        let stems: HashMap<&str, &str> = entries
            .iter()
            .map(|e| (e.stem.as_str(), e.file.as_str()))
            .collect();

        assert_eq!(stems.get("gatling_shot"), Some(&"gatling_shot.ogg"));
        assert_eq!(stems.get("bullet"), Some(&"custom_pew.mp3"));
        assert_eq!(stems.get("bounce_0"), Some(&"ping_hi.ogg"));
        assert!(!stems.contains_key("ignored_silent"));
        assert!(!stems.contains_key("muted_clip"));
        assert!(!stems.contains_key("placeholder_clip"));
        assert_eq!(normalize_stem("   Gatling-Motor.WAV "), "gatling_motor");
        assert_eq!(clip_cooldown_ms("bullet"), 35.0);
        assert_eq!(clip_cooldown_ms("fragment_hit_1"), 55.0);
        assert_eq!(clip_cooldown_ms("explosion_layer"), 65.0);
    }
}
