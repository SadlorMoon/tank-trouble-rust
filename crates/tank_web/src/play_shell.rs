//! Pure-Rust `web-sys` playable game shell (`play.html` entry) for `tank_client::ClientApp`.
//!
//! Zero handwritten business JS:
//! - Parses URL options (`seed`, `brawl`, `large`, `mouse`, `preset`, `autostart`) in Rust.
//! - Adapts `<canvas>` backing pixels to `devicePixelRatio` on resize/orientation changes.
//! - Attaches keyboard, mouse, focus/blur, and `visibilitychange` listeners via `Closure`.
//! - Renders the first vector frame immediately (`0 ms` blank wait) and asynchronously
//!   fetches all 75 original 4399 PNG skin assets via `window.fetch_with_str` in Rust.

use std::cell::{OnceCell, RefCell};
use std::rc::{Rc, Weak};

use tank_client::painter::Viewport;
use tank_client::{
    default_4399_skin_paths, ClientApp, DuelPreset, MouseMode, PointerCursor, RawAssetPack,
};
use wasm_bindgen::closure::Closure;
use wasm_bindgen::prelude::*;
use wasm_bindgen::JsCast;
use web_sys::{
    Document, Event, EventTarget, HtmlCanvasElement, HtmlInputElement, HtmlTextAreaElement,
    KeyboardEvent, MouseEvent, Response, Window,
};

const DESKTOP_MAX_DPR: f32 = 3.0;
const MOBILE_HIGH_DENSITY_MAX_DPR: f32 = 2.25;
const PRIMARY_SKIN_BASE: &str = "/assets/skins";
const FALLBACK_SKIN_BASE: &str = "/assets/skins/4399_original";

thread_local! {
    static ACTIVE_PLAY_SHELL: RefCell<Weak<RefCell<PlayShellState>>> = const { RefCell::new(Weak::new()) };
}

struct PlayBootConfig {
    seed: u64,
    brawl: bool,
    large_maze: bool,
    mouse_mode: Option<MouseMode>,
    preset: Option<DuelPreset>,
    autostart: bool,
}

impl PlayBootConfig {
    fn from_search(search: &str, default_seed: u64) -> Self {
        let fallback_seed = if default_seed == 0 {
            0x4399_2026_1210_0001
        } else {
            default_seed
        };
        let mut cfg = Self {
            seed: fallback_seed,
            brawl: false,
            large_maze: false,
            mouse_mode: None,
            preset: None,
            autostart: false,
        };

        let query = search.trim().strip_prefix('?').unwrap_or(search.trim());
        if query.is_empty() {
            return cfg;
        }

        for pair in query.split('&') {
            if pair.is_empty() {
                continue;
            }
            let (raw_k, raw_v) = match pair.split_once('=') {
                Some((k, v)) => (k.trim(), v.trim()),
                None => (pair.trim(), "1"),
            };
            if raw_k.eq_ignore_ascii_case("seed") {
                if let Some(parsed) = parse_u64_param(raw_v) {
                    cfg.seed = if parsed == 0 { 1 } else { parsed };
                }
            } else if raw_k.eq_ignore_ascii_case("brawl") {
                cfg.brawl = parse_bool_param(raw_v);
            } else if raw_k.eq_ignore_ascii_case("large") {
                cfg.large_maze = parse_bool_param(raw_v);
            } else if raw_k.eq_ignore_ascii_case("mouse") {
                if raw_v.eq_ignore_ascii_case("classic") || raw_v == "1" {
                    cfg.mouse_mode = Some(MouseMode::Classic);
                } else if raw_v.eq_ignore_ascii_case("new") || raw_v == "2" {
                    cfg.mouse_mode = Some(MouseMode::New);
                } else if raw_v.eq_ignore_ascii_case("off") || raw_v == "0" {
                    cfg.mouse_mode = Some(MouseMode::Off);
                }
            } else if raw_k.eq_ignore_ascii_case("preset") {
                if raw_v.eq_ignore_ascii_case("2p") || raw_v.eq_ignore_ascii_case("local2") {
                    cfg.preset = Some(DuelPreset::LocalTwo);
                } else if raw_v.eq_ignore_ascii_case("3p") || raw_v.eq_ignore_ascii_case("local3") {
                    cfg.preset = Some(DuelPreset::LocalThree);
                } else if raw_v.eq_ignore_ascii_case("watch")
                    || raw_v.eq_ignore_ascii_case("laika_watch")
                {
                    cfg.preset = Some(DuelPreset::LaikaWatch);
                } else if raw_v.eq_ignore_ascii_case("laika") || raw_v.eq_ignore_ascii_case("1p") {
                    cfg.preset = Some(DuelPreset::VsLaika);
                }
            } else if raw_k.eq_ignore_ascii_case("autostart") {
                cfg.autostart = parse_bool_param(raw_v);
            }
        }

        cfg
    }
}

#[inline]
fn mouse_mode_name(mode: MouseMode) -> &'static str {
    match mode {
        MouseMode::Off => "off",
        MouseMode::Classic => "classic",
        MouseMode::New => "new",
    }
}

fn parse_u64_param(raw: &str) -> Option<u64> {
    if let Some(hex) = raw.strip_prefix("0x").or_else(|| raw.strip_prefix("0X")) {
        u64::from_str_radix(hex, 16).ok()
    } else {
        raw.parse::<u64>().ok()
    }
}

fn parse_bool_param(raw: &str) -> bool {
    matches!(
        raw.to_ascii_lowercase().as_str(),
        "1" | "true" | "yes" | "on"
    )
}

#[inline]
fn splitmix64_nonzero(seed_bits: u64) -> u64 {
    let mut z = seed_bits.wrapping_add(0x9e37_79b9_7f4a_7c15);
    z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    let out = z ^ (z >> 31);
    if out == 0 {
        0x4399_2026_1210_0001
    } else {
        out
    }
}

#[inline]
fn select_max_dpr(css_w: f32, css_h: f32, raw_dpr: f32) -> f32 {
    if css_w.min(css_h) <= 900.0 && raw_dpr > 2.2 {
        MOBILE_HIGH_DENSITY_MAX_DPR
    } else {
        DESKTOP_MAX_DPR
    }
}

struct PendingSkinLoader {
    pack: RawAssetPack,
    total: usize,
    completed: usize,
    loaded_count: usize,
    finished: bool,
    closures: Vec<Closure<dyn FnMut(JsValue)>>,
}

impl PendingSkinLoader {
    fn new(total: usize) -> Self {
        Self {
            pack: RawAssetPack::new(),
            total,
            completed: 0,
            loaded_count: 0,
            finished: false,
            closures: Vec::with_capacity(total.saturating_mul(4) + 4),
        }
    }
}

struct PlayShellState {
    window: Window,
    canvas: HtmlCanvasElement,
    painter: crate::WebCanvas2dPainter,
    app: ClientApp,
    last_viewport: Viewport,
    last_render_ms: Option<f64>,
    raf_handle: Option<i32>,
    applied_cursor: &'static str,
    ema_dt_ms: f64,
    skin_loaded: bool,
    skin_files_loaded: u32,
    pending_skins: Option<Rc<RefCell<PendingSkinLoader>>>,
}

impl PlayShellState {
    fn compute_current_viewport(&self) -> Viewport {
        let css_w = self
            .window
            .inner_width()
            .ok()
            .and_then(|v| v.as_f64())
            .filter(|&w| w.is_finite() && w > 0.0)
            .unwrap_or_else(|| f64::from(self.canvas.client_width().max(1))) as f32;
        let css_h = self
            .window
            .inner_height()
            .ok()
            .and_then(|v| v.as_f64())
            .filter(|&h| h.is_finite() && h > 0.0)
            .unwrap_or_else(|| f64::from(self.canvas.client_height().max(1))) as f32;
        let raw_dpr_f64 = self.window.device_pixel_ratio();
        let raw_dpr = if raw_dpr_f64.is_finite() && raw_dpr_f64 > 0.0 {
            raw_dpr_f64 as f32
        } else {
            1.0
        };
        let max_dpr = select_max_dpr(css_w, css_h, raw_dpr);
        Viewport::compute(css_w, css_h, raw_dpr, max_dpr)
    }

    fn sync_cursor(&mut self) {
        let cursor_css = match self.app.desired_cursor() {
            PointerCursor::Default => "default",
            PointerCursor::Pointer => "pointer",
            PointerCursor::Hidden => "none",
        };
        if self.applied_cursor != cursor_css {
            let _ = self.canvas.style().set_property("cursor", cursor_css);
            self.applied_cursor = cursor_css;
        }
    }

    fn handle_blur_or_hidden(&mut self) {
        self.app.on_blur_or_hidden();
        self.last_render_ms = None;
        self.sync_cursor();
    }

    fn render_now(&mut self, now_ms: Option<f64>) {
        // Reclaim temporary fetch closures once async skin loading settles.
        if self
            .pending_skins
            .as_ref()
            .and_then(|rc| rc.try_borrow().ok().map(|l| l.finished))
            .unwrap_or(false)
        {
            self.pending_skins = None;
        }

        let vp = self.compute_current_viewport();
        self.painter
            .ensure_backing_size(vp.backing_width, vp.backing_height);
        self.last_viewport = vp;

        let dt_ms = match (now_ms, self.last_render_ms) {
            (Some(now), Some(prev)) => {
                let raw_dt = (now - prev).max(0.0);
                if raw_dt.is_finite() && raw_dt <= 1000.0 {
                    if raw_dt > 0.0 {
                        self.ema_dt_ms = if self.ema_dt_ms <= 0.0 {
                            raw_dt
                        } else {
                            self.ema_dt_ms * 0.90 + raw_dt * 0.10
                        };
                    }
                    Some(raw_dt)
                } else {
                    None
                }
            }
            _ => None,
        };

        if let Some(now) = now_ms {
            self.last_render_ms = Some(now);
        }

        let _counts = self.app.render_frame(&mut self.painter, vp, dt_ms);
        self.sync_cursor();
    }

    fn status_json(&self) -> String {
        let session = self.app.session();
        let snap = session.snapshot();
        let tanks = snap.tanks();
        let (maze_cols, maze_rows) = snap.dimensions();
        let alive_tanks = tanks.iter().filter(|t| t.alive).count();
        let mut scores_str = String::from("[");
        for (idx, tank) in tanks.iter().enumerate() {
            if idx > 0 {
                scores_str.push(',');
            }
            scores_str.push_str(&tank.score.to_string());
        }
        scores_str.push(']');

        let fps = if self.ema_dt_ms > 0.0 && self.ema_dt_ms.is_finite() {
            1000.0 / self.ema_dt_ms
        } else {
            0.0
        };
        let fps = if fps.is_finite() { fps } else { 0.0 };
        let cursor = if self.applied_cursor.is_empty() {
            "default"
        } else {
            self.applied_cursor
        };
        let mouse_mode = mouse_mode_name(session.mouse().mode());
        let brawl = session.brawl_enabled();
        let large_maze = maze_cols >= 10 || maze_rows >= 7;

        format!(
            "{{\"booted\":true,\"menu_open\":{},\"tick\":{},\"round\":{},\"scores\":{},\
             \"tank_count\":{},\"alive_tanks\":{},\"maze_cols\":{},\"maze_rows\":{},\
             \"backing_width\":{},\"backing_height\":{},\
             \"skin_loaded\":{},\"skin_files_loaded\":{},\"brawl\":{},\"large_maze\":{},\
             \"mouse_mode\":\"{}\",\"cursor\":\"{}\",\"fps\":{:.2}}}",
            self.app.menu_open(),
            snap.tick(),
            snap.round_number(),
            scores_str,
            tanks.len(),
            alive_tanks,
            maze_cols,
            maze_rows,
            self.last_viewport.backing_width,
            self.last_viewport.backing_height,
            self.skin_loaded,
            self.skin_files_loaded,
            brawl,
            large_maze,
            mouse_mode,
            cursor,
            fps,
        )
    }
}

/// Bootstraps the 100% pure-Rust playable web client on `#<canvas_id>`.
#[wasm_bindgen]
pub fn boot_play_shell(canvas_id: &str) -> Result<(), JsValue> {
    crate::install_panic_hook();

    let window = web_sys::window().ok_or_else(|| JsValue::from_str("Missing global Window"))?;
    let document = window
        .document()
        .ok_or_else(|| JsValue::from_str("Missing window.document"))?;
    let element = document
        .get_element_by_id(canvas_id)
        .ok_or_else(|| JsValue::from_str(&format!("Canvas #{canvas_id} not found")))?;
    let canvas = element
        .dyn_into::<HtmlCanvasElement>()
        .map_err(|_| JsValue::from_str(&format!("#{canvas_id} is not an HtmlCanvasElement")))?;

    let perf_bits = window
        .performance()
        .map(|p| p.now().to_bits())
        .unwrap_or(0);
    let default_seed = splitmix64_nonzero(js_sys::Date::now().to_bits() ^ perf_bits);
    let search = window.location().search().unwrap_or_default();
    let cfg = PlayBootConfig::from_search(&search, default_seed);

    let mut app = ClientApp::new(cfg.seed, None);
    if let Some(preset) = cfg.preset {
        app.select_duel_preset(preset);
    }
    if cfg.brawl {
        app.set_pending_brawl(true);
    }
    if cfg.large_maze {
        app.set_pending_large_maze(true);
    }
    if cfg.autostart {
        app.start_selected_duel();
    }
    if let Some(mode) = cfg.mouse_mode {
        app.session_mut().mouse_mut().set_mode(mode);
    }

    let painter = crate::WebCanvas2dPainter::new(document.clone(), canvas.clone())?;
    let initial_vp = Viewport::compute(960.0, 640.0, 1.0, DESKTOP_MAX_DPR);
    let skin_paths = default_4399_skin_paths();
    let skin_loader = Rc::new(RefCell::new(PendingSkinLoader::new(skin_paths.len())));

    let state = Rc::new(RefCell::new(PlayShellState {
        window: window.clone(),
        canvas: canvas.clone(),
        painter,
        app,
        last_viewport: initial_vp,
        last_render_ms: None,
        raf_handle: None,
        applied_cursor: "",
        ema_dt_ms: 0.0,
        skin_loaded: false,
        skin_files_loaded: 0,
        pending_skins: Some(skin_loader.clone()),
    }));

    ACTIVE_PLAY_SHELL.with(|slot| {
        *slot.borrow_mut() = Rc::downgrade(&state);
    });

    // Immediately paint frame 0 in vector mode (0 ms blank screen wait).
    if !document.hidden() {
        if let Ok(mut st) = state.try_borrow_mut() {
            st.render_now(None);
        }
    }

    let raf_fn: Rc<OnceCell<js_sys::Function>> = Rc::new(OnceCell::new());
    {
        let state_raf = state.clone();
        let win_raf = window.clone();
        let doc_raf = document.clone();
        let raf_fn_self = raf_fn.clone();
        let closure = Closure::<dyn FnMut(f64)>::own_assert_unwind_safe(move |now_ms: f64| {
            if doc_raf.hidden() {
                if let Ok(mut st) = state_raf.try_borrow_mut() {
                    st.raf_handle = None;
                    st.handle_blur_or_hidden();
                }
                return;
            }

            {
                let Ok(mut st) = state_raf.try_borrow_mut() else {
                    return;
                };
                st.raf_handle = None;

                let min_interval = st.app.session().pacing().min_frame_interval_ms();
                let should_render = match (min_interval, st.last_render_ms) {
                    (Some(min_dt), Some(prev_ms)) if now_ms >= prev_ms => {
                        (now_ms - prev_ms) >= min_dt * 0.92
                    }
                    _ => true,
                };

                if should_render {
                    st.render_now(Some(now_ms));
                }
            }

            schedule_next_raf(&win_raf, &doc_raf, &state_raf, &raf_fn_self);
        });
        let js_func: js_sys::Function = closure
            .as_js_value()
            .unchecked_ref::<js_sys::Function>()
            .clone();
        let _ = raf_fn.set(js_func);
        closure.forget();
    }

    install_dom_listeners(&window, &document, &canvas, &state, &raf_fn)?;
    start_pure_rust_skin_loader(window.clone(), Rc::downgrade(&state), skin_loader);
    schedule_next_raf(&window, &document, &state, &raf_fn);

    Ok(())
}

/// Read-only diagnostic summary of the active `play_shell` session (0 cost during normal frames).
#[wasm_bindgen]
pub fn play_shell_status_json() -> String {
    ACTIVE_PLAY_SHELL.with(|slot| {
        if let Some(state_rc) = slot.borrow().upgrade() {
            if let Ok(st) = state_rc.try_borrow() {
                return st.status_json();
            }
        }
        String::from("{\"booted\":false}")
    })
}

fn schedule_next_raf(
    window: &Window,
    document: &Document,
    state: &Rc<RefCell<PlayShellState>>,
    raf_fn: &Rc<OnceCell<js_sys::Function>>,
) {
    if document.hidden() {
        return;
    }
    let already_pending = state
        .try_borrow()
        .map(|st| st.raf_handle.is_some())
        .unwrap_or(true);
    if already_pending {
        return;
    }
    if let Some(func) = raf_fn.get() {
        if let Ok(handle) = window.request_animation_frame(func) {
            if let Ok(mut st) = state.try_borrow_mut() {
                st.raf_handle = Some(handle);
            }
        }
    }
}

fn is_ime_or_text_input_event(event: &KeyboardEvent) -> bool {
    if event.is_composing() || event.key_code() == 229 {
        return true;
    }
    if let Some(target) = event.target() {
        if target.is_instance_of::<HtmlInputElement>()
            || target.is_instance_of::<HtmlTextAreaElement>()
        {
            return true;
        }
    }
    false
}

fn canvas_relative_pointer(canvas: &HtmlCanvasElement, event: &MouseEvent) -> (f32, f32, bool) {
    let rect = canvas.get_bounding_client_rect();
    let css_x = (f64::from(event.client_x()) - rect.x()) as f32;
    let css_y = (f64::from(event.client_y()) - rect.y()) as f32;
    let w = rect.width() as f32;
    let h = rect.height() as f32;
    let inside = w > 0.0 && h > 0.0 && css_x >= 0.0 && css_y >= 0.0 && css_x <= w && css_y <= h;
    (css_x, css_y, inside)
}

fn add_listener<E, F>(target: &EventTarget, event_name: &str, mut handler: F) -> Result<(), JsValue>
where
    E: JsCast + 'static,
    F: FnMut(E) + 'static,
{
    let closure = Closure::<dyn FnMut(Event)>::own_assert_unwind_safe(move |raw_ev: Event| {
        if let Ok(typed_ev) = raw_ev.dyn_into::<E>() {
            handler(typed_ev);
        }
    });
    target.add_event_listener_with_callback(
        event_name,
        closure.as_js_value().unchecked_ref::<js_sys::Function>(),
    )?;
    closure.forget();
    Ok(())
}

fn install_dom_listeners(
    window: &Window,
    document: &Document,
    canvas: &HtmlCanvasElement,
    state: &Rc<RefCell<PlayShellState>>,
    raf_fn: &Rc<OnceCell<js_sys::Function>>,
) -> Result<(), JsValue> {
    let win_target: &EventTarget = window.as_ref();
    let doc_target: &EventTarget = document.as_ref();
    let canvas_target: &EventTarget = canvas.as_ref();

    // Keydown: skip IME composition / text input focus and browser modifier combos.
    {
        let st_rc = state.clone();
        add_listener(win_target, "keydown", move |event: KeyboardEvent| {
            if is_ime_or_text_input_event(&event) {
                return;
            }
            if event.ctrl_key() || event.meta_key() || event.alt_key() {
                return;
            }
            if let Ok(mut st) = st_rc.try_borrow_mut() {
                let handled = st.app.on_key_event(&event.code(), true);
                if handled {
                    event.prevent_default();
                }
                st.sync_cursor();
            }
        })?;
    }

    // Keyup: release held keys cleanly while still skipping active IME composition / text inputs.
    {
        let st_rc = state.clone();
        add_listener(win_target, "keyup", move |event: KeyboardEvent| {
            if is_ime_or_text_input_event(&event) {
                return;
            }
            if let Ok(mut st) = st_rc.try_borrow_mut() {
                let handled = st.app.on_key_event(&event.code(), false);
                if handled && !event.ctrl_key() && !event.meta_key() && !event.alt_key() {
                    event.prevent_default();
                }
                st.sync_cursor();
            }
        })?;
    }

    // Window blur: clear latched inputs and reset rAF delta baseline.
    {
        let st_rc = state.clone();
        add_listener(win_target, "blur", move |_event: Event| {
            if let Ok(mut st) = st_rc.try_borrow_mut() {
                st.handle_blur_or_hidden();
            }
        })?;
    }

    // Document visibilitychange: stop rAF loop when hidden (ROADMAP #6), resume cleanly on return.
    {
        let st_rc = state.clone();
        let win_vis = window.clone();
        let doc_vis = document.clone();
        let raf_vis = raf_fn.clone();
        add_listener(doc_target, "visibilitychange", move |_event: Event| {
            if doc_vis.hidden() {
                let pending_id = if let Ok(mut st) = st_rc.try_borrow_mut() {
                    st.handle_blur_or_hidden();
                    st.raf_handle.take()
                } else {
                    None
                };
                if let Some(id) = pending_id {
                    let _ = win_vis.cancel_animation_frame(id);
                }
            } else {
                if let Ok(mut st) = st_rc.try_borrow_mut() {
                    st.last_render_ms = None;
                }
                schedule_next_raf(&win_vis, &doc_vis, &st_rc, &raf_vis);
            }
        })?;
    }

    // Window mousemove: track pointer across canvas and margins for classic/new mouse aim & menu hover.
    {
        let st_rc = state.clone();
        let canvas_mv = canvas.clone();
        add_listener(win_target, "mousemove", move |event: MouseEvent| {
            let (css_x, css_y, inside) = canvas_relative_pointer(&canvas_mv, &event);
            if let Ok(mut st) = st_rc.try_borrow_mut() {
                let vp = st.compute_current_viewport();
                st.last_viewport = vp;
                st.app.on_pointer_move(css_x, css_y, inside, vp);
                st.sync_cursor();
            }
        })?;
    }

    // Canvas mousedown: menu hit-test & mouse fire.
    {
        let st_rc = state.clone();
        let canvas_dn = canvas.clone();
        add_listener(canvas_target, "mousedown", move |event: MouseEvent| {
            let (css_x, css_y, _inside) = canvas_relative_pointer(&canvas_dn, &event);
            if let Ok(mut st) = st_rc.try_borrow_mut() {
                let vp = st.compute_current_viewport();
                st.last_viewport = vp;
                st.app.on_pointer_down(css_x, css_y, event.button(), vp);
                st.sync_cursor();
            }
        })?;
    }

    // Window mouseup: release mouse fire trigger even if pointer drifted outside canvas.
    {
        let st_rc = state.clone();
        add_listener(win_target, "mouseup", move |event: MouseEvent| {
            if let Ok(mut st) = st_rc.try_borrow_mut() {
                st.app.on_pointer_up(event.button());
                st.sync_cursor();
            }
        })?;
    }

    // Canvas mouseleave: clear hover/inside flag.
    {
        let st_rc = state.clone();
        add_listener(canvas_target, "mouseleave", move |_event: MouseEvent| {
            if let Ok(mut st) = st_rc.try_borrow_mut() {
                st.app.on_pointer_leave();
                st.sync_cursor();
            }
        })?;
    }

    // Canvas contextmenu: suppress browser context menu during combat/menu clicks.
    add_listener(canvas_target, "contextmenu", move |event: MouseEvent| {
        event.prevent_default();
    })?;

    Ok(())
}

/// Pure-Rust asynchronous loader for all 75 original 4399 PNG textures.
/// Probes `/assets/skins/4399_original/<first>` first and falls back to `/assets/skins/<path>`
/// (matching `tank_server`'s static skin mount) so zero 404 storms occur on either server layout.
fn start_pure_rust_skin_loader(
    window: Window,
    state_weak: Weak<RefCell<PlayShellState>>,
    loader_rc: Rc<RefCell<PendingSkinLoader>>,
) {
    let paths = default_4399_skin_paths();
    if paths.is_empty() {
        if let Ok(mut loader) = loader_rc.try_borrow_mut() {
            loader.finished = true;
        }
        return;
    }

    let first_path = paths[0];
    let probe_url = format!("{PRIMARY_SKIN_BASE}/{first_path}");
    let probe_promise = window.fetch_with_str(&probe_url);

    let win_ok = window.clone();
    let weak_ok = state_weak.clone();
    let loader_ok = loader_rc.clone();
    let on_probe_ok = Closure::<dyn FnMut(JsValue)>::own_assert_unwind_safe(move |val: JsValue| {
        let use_primary = val
            .dyn_into::<Response>()
            .map(|resp| resp.ok())
            .unwrap_or(false);
        let base = if use_primary {
            PRIMARY_SKIN_BASE
        } else {
            FALLBACK_SKIN_BASE
        };
        fetch_all_skins_from_base(win_ok.clone(), base, weak_ok.clone(), loader_ok.clone());
    });

    let win_err = window;
    let weak_err = state_weak;
    let loader_err = loader_rc.clone();
    let on_probe_err =
        Closure::<dyn FnMut(JsValue)>::own_assert_unwind_safe(move |_err: JsValue| {
            fetch_all_skins_from_base(
                win_err.clone(),
                FALLBACK_SKIN_BASE,
                weak_err.clone(),
                loader_err.clone(),
            );
        });

    let _ = probe_promise.then2(&on_probe_ok, &on_probe_err);
    if let Ok(mut loader) = loader_rc.try_borrow_mut() {
        loader.closures.push(on_probe_ok);
        loader.closures.push(on_probe_err);
    }
}

fn fetch_all_skins_from_base(
    window: Window,
    base_prefix: &'static str,
    state_weak: Weak<RefCell<PlayShellState>>,
    loader_rc: Rc<RefCell<PendingSkinLoader>>,
) {
    let paths = default_4399_skin_paths();
    for &rel_path in paths {
        let url = format!("{base_prefix}/{rel_path}");
        let fetch_promise = window.fetch_with_str(&url);

        let loader_resp = loader_rc.clone();
        let weak_resp = state_weak.clone();
        let on_resp =
            Closure::<dyn FnMut(JsValue)>::own_assert_unwind_safe(move |resp_val: JsValue| {
                let Ok(resp) = resp_val.dyn_into::<Response>() else {
                    finish_one_skin(&loader_resp, &weak_resp, None);
                    return;
                };
                if !resp.ok() {
                    finish_one_skin(&loader_resp, &weak_resp, None);
                    return;
                }
                let Ok(buf_promise) = resp.array_buffer() else {
                    finish_one_skin(&loader_resp, &weak_resp, None);
                    return;
                };

                let loader_buf_ok = loader_resp.clone();
                let weak_buf_ok = weak_resp.clone();
                let on_buf_ok = Closure::<dyn FnMut(JsValue)>::own_assert_unwind_safe(
                    move |buf_val: JsValue| {
                        let bytes = js_sys::Uint8Array::new(&buf_val).to_vec();
                        finish_one_skin(&loader_buf_ok, &weak_buf_ok, Some((rel_path, bytes)));
                    },
                );

                let loader_buf_err = loader_resp.clone();
                let weak_buf_err = weak_resp.clone();
                let on_buf_err =
                    Closure::<dyn FnMut(JsValue)>::own_assert_unwind_safe(move |_err: JsValue| {
                        finish_one_skin(&loader_buf_err, &weak_buf_err, None);
                    });

                let _ = buf_promise.then2(&on_buf_ok, &on_buf_err);
                if let Ok(mut loader) = loader_resp.try_borrow_mut() {
                    loader.closures.push(on_buf_ok);
                    loader.closures.push(on_buf_err);
                }
            });

        let loader_err = loader_rc.clone();
        let weak_err = state_weak.clone();
        let on_err = Closure::<dyn FnMut(JsValue)>::own_assert_unwind_safe(move |_err: JsValue| {
            finish_one_skin(&loader_err, &weak_err, None);
        });

        let _ = fetch_promise.then2(&on_resp, &on_err);
        if let Ok(mut loader) = loader_rc.try_borrow_mut() {
            loader.closures.push(on_resp);
            loader.closures.push(on_err);
        }
    }
}

fn finish_one_skin(
    loader_rc: &Rc<RefCell<PendingSkinLoader>>,
    state_weak: &Weak<RefCell<PlayShellState>>,
    loaded: Option<(&'static str, Vec<u8>)>,
) {
    let should_apply = {
        let Ok(mut loader) = loader_rc.try_borrow_mut() else {
            return;
        };
        if loader.finished {
            return;
        }
        if let Some((rel_path, bytes)) = loaded {
            if !bytes.is_empty() {
                loader.pack.insert(rel_path, bytes);
                loader.loaded_count += 1;
            }
        }
        loader.completed += 1;
        if loader.completed >= loader.total {
            loader.finished = true;
            loader.loaded_count > 0
        } else {
            false
        }
    };

    if should_apply {
        if let (Some(state_rc), Ok(loader)) = (state_weak.upgrade(), loader_rc.try_borrow()) {
            if let Ok(mut st) = state_rc.try_borrow_mut() {
                st.painter.clear_sprites();
                st.painter.clear_cached_layers();
                st.app.set_skin_pack(Some(&loader.pack));
                st.skin_loaded = true;
                st.skin_files_loaded = loader.loaded_count as u32;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn url_search_parser_handles_seed_brawl_large_mouse_and_autostart() {
        let cfg = PlayBootConfig::from_search(
            "?seed=4399&brawl=1&large=true&mouse=classic&preset=2p&autostart=1",
            12345,
        );
        assert_eq!(cfg.seed, 4399);
        assert!(cfg.brawl);
        assert!(cfg.large_maze);
        assert!(matches!(cfg.mouse_mode, Some(MouseMode::Classic)));
        assert!(matches!(cfg.preset, Some(DuelPreset::LocalTwo)));
        assert!(cfg.autostart);
        assert_eq!(
            cfg.mouse_mode.map(mouse_mode_name),
            Some("classic")
        );

        let def = PlayBootConfig::from_search("", 0);
        assert_ne!(def.seed, 0);
        assert!(!def.brawl);
        assert!(!def.large_maze);
        assert!(def.mouse_mode.is_none());
        assert!(!def.autostart);

        let hex_new = PlayBootConfig::from_search("?seed=0x10&mouse=new", 99);
        assert_eq!(hex_new.seed, 16);
        assert_eq!(hex_new.mouse_mode.map(mouse_mode_name), Some("new"));
    }

    #[test]
    fn dpr_cap_adapts_between_desktop_and_high_density_mobile() {
        assert_eq!(select_max_dpr(1920.0, 1080.0, 2.5), DESKTOP_MAX_DPR);
        assert_eq!(
            select_max_dpr(844.0, 390.0, 3.0),
            MOBILE_HIGH_DENSITY_MAX_DPR
        );
        assert_eq!(select_max_dpr(844.0, 390.0, 2.0), DESKTOP_MAX_DPR);
        assert_ne!(splitmix64_nonzero(0), 0);
    }
}
