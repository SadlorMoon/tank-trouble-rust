//! Trusted-tap display controls. Android browsers may lock the screen; portrait
//! webviews without that capability still get the established +90° CSS path.
use super::{apply_force_landscape, PlayShellState};
use js_sys::{Array, Function, Promise, Reflect};
use std::{cell::RefCell, rc::Rc};
use wasm_bindgen::{JsCast, JsValue};
use web_sys::{Document, Window};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Orientation {
    Idle,
    Trying,
    Locked { entered_fullscreen: bool },
}

type State = Rc<RefCell<PlayShellState>>;

fn method(obj: &JsValue, name: &str) -> Option<Function> {
    Reflect::get(obj, &name.into()).ok()?.dyn_into().ok()
}

// web-sys currently types requestFullscreen/exitFullscreen as void. Preserve
// their actual Promise so a denied request never becomes an unhandled rejection.
fn fullscreen(doc: &Document, enter: bool) -> Result<Promise, JsValue> {
    let (receiver, name): (JsValue, _) = if enter {
        (
            doc.document_element().ok_or(JsValue::UNDEFINED)?.into(),
            "requestFullscreen",
        )
    } else {
        (doc.clone().into(), "exitFullscreen")
    };
    let result = method(&receiver, name)
        .ok_or(JsValue::UNDEFINED)?
        .call0(&receiver)?;
    Ok(Promise::resolve(&result))
}

fn orientation_object(window: &Window) -> Option<JsValue> {
    let screen = window.screen().ok()?;
    Reflect::get(screen.as_ref(), &"orientation".into())
        .ok()
        .filter(|v| !v.is_null() && !v.is_undefined())
}

fn unlock(window: &Window) {
    if let Some(o) = orientation_object(window) {
        if let Some(f) = method(&o, "unlock") {
            let _ = f.call0(&o);
        }
    }
}

fn message(state: &State, text: &str) {
    if let Ok(mut st) = state.try_borrow_mut() {
        st.app.show_toast(text);
    }
}

pub(super) fn sync_fullscreen(state: &State) {
    let release = {
        let mut st = state.borrow_mut();
        let full = st.document.fullscreen_element().is_some();
        let was_locked = matches!(st.orientation, Orientation::Locked { .. });
        if was_locked && !full {
            st.orientation = Orientation::Idle;
        }
        st.app.set_display_host_state(was_locked && full, full);
        st.ime_last_rect_bits = None;
        (was_locked && !full).then(|| st.window.clone())
    };
    if let Some(window) = release {
        unlock(&window);
    }
}

pub(super) fn release_soft_on_natural_landscape(state: &State) {
    let should_release = {
        let st = state.borrow();
        let (w, h) = st.raw_window_css_size();
        st.force_landscape && w > h
    };
    if should_release {
        apply_force_landscape(state, false);
    }
}

pub(super) fn toggle_fullscreen(state: &State) {
    let doc = {
        let st = state.borrow();
        if st.orientation == Orientation::Trying {
            return;
        }
        st.document.clone()
    };
    let enter = doc.fullscreen_element().is_none();
    if enter && !doc.fullscreen_enabled() {
        message(state, "这个浏览器不让网页全屏（苹果手机、微信里常见），可以点「横屏」");
        return;
    }
    let request = fullscreen(&doc, enter); // still inside the actual pointerup/keydown
    let state = state.clone();
    js_sys::futures::spawn_local(async move {
        if let Ok(p) = request {
            if p.await.is_ok() {
                sync_fullscreen(&state);
                return;
            }
        }
        message(&state, "浏览器没有同意全屏，可以再点一次，或点「横屏」");
    });
}

fn android_native_candidate(ua: &str) -> bool {
    let ua = ua.to_ascii_lowercase();
    ua.contains("android")
        && ![
            "micromessenger",
            "qq/",
            "weibo",
            "alipay",
            "dingtalk",
            "electron",
        ]
        .iter()
        .any(|s| ua.contains(s))
}

fn timer(window: &Window, ms: i32, fail: bool) -> Promise {
    Promise::new(&mut |resolve, reject| {
        let cb = if fail { &reject } else { &resolve };
        if window
            .set_timeout_with_callback_and_timeout_and_arguments_0(cb, ms)
            .is_err()
        {
            let _ = reject.call0(&JsValue::UNDEFINED);
        }
    })
}

async fn bounded(window: &Window, request: Result<Promise, JsValue>, ms: i32) -> bool {
    let Ok(p) = request else { return false };
    let raced = Array::new();
    raced.push(&p);
    raced.push(&timer(window, ms, true));
    Promise::race(&raced).await.is_ok()
}

pub(super) fn toggle_landscape(state: &State) {
    let (win, doc, mode, soft, portrait) = {
        let st = state.borrow();
        let (w, h) = st.raw_window_css_size();
        (
            st.window.clone(),
            st.document.clone(),
            st.orientation,
            st.force_landscape,
            w < h,
        )
    };
    match mode {
        Orientation::Trying => return,
        Orientation::Locked { entered_fullscreen } => {
            unlock(&win);
            state.borrow_mut().orientation = Orientation::Idle;
            if entered_fullscreen && doc.fullscreen_element().is_some() {
                let exit = fullscreen(&doc, false);
                js_sys::futures::spawn_local(async move {
                    if let Ok(p) = exit {
                        let _ = p.await;
                    }
                });
            }
            sync_fullscreen(state);
            return;
        }
        Orientation::Idle => (),
    }
    if soft {
        apply_force_landscape(state, false);
        return;
    }
    if !portrait {
        message(state, "当前已是横屏视图");
        return;
    }
    let native = orientation_object(&win).and_then(|o| method(&o, "lock").map(|f| (o, f)));
    let Some((obj, lock)) = native.filter(|_| {
        doc.fullscreen_enabled()
            && android_native_candidate(&win.navigator().user_agent().unwrap_or_default())
    }) else {
        apply_force_landscape(state, true);
        return;
    };
    state.borrow_mut().orientation = Orientation::Trying;
    let entered = doc.fullscreen_element().is_none();
    let entry = entered.then(|| fullscreen(&doc, true)); // do not defer past the activation
    let state = state.clone();
    js_sys::futures::spawn_local(async move {
        let in_fullscreen = match entry {
            Some(p) => bounded(&win, p, 280).await,
            None => true,
        };
        let mut native = false;
        if in_fullscreen && doc.fullscreen_element().is_some() {
            let request = lock
                .call1(&obj, &"landscape".into())
                .map(|v| Promise::resolve(&v));
            if bounded(&win, request, 280).await {
                let _ = timer(&win, 120, false).await;
                let (w, h) = state.borrow().raw_window_css_size();
                native = w > h && doc.fullscreen_element().is_some();
            }
        }
        if native {
            state.borrow_mut().orientation = Orientation::Locked {
                entered_fullscreen: entered,
            };
        } else {
            if in_fullscreen {
                unlock(&win);
            }
            if entered && doc.fullscreen_element().is_some() {
                bounded(&win, fullscreen(&doc, false), 200).await;
            }
            state.borrow_mut().orientation = Orientation::Idle;
            let (w, h) = state.borrow().raw_window_css_size();
            apply_force_landscape(&state, w < h);
        }
        sync_fullscreen(&state);
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn native_first_only_for_unrestricted_android() {
        assert!(android_native_candidate("Linux; Android 14 Chrome/131"));
        for ua in [
            "iPhone",
            "Macintosh",
            "Android MicroMessenger/8",
            "Android QQ/8",
            "Android DingTalk",
        ] {
            assert!(!android_native_candidate(ua), "{ua}");
        }
    }
}
