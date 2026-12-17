//! Zero-dependency Rust dynamic loader for the Pure-4399 native simulator (`tank_sim.dll` / `libtank_sim.so`).
//!
//! No external FFI crates required: loads the C-ABI shared library at runtime from the
//! executable's directory, current directory, or `sdk/`. When freezing a Rust bot, place
//! `tank_sim.dll` beside your compiled `.exe`.

#![allow(dead_code)]

use std::ffi::{c_char, c_void, CString};
use std::path::{Path, PathBuf};

type FnAbiVersion = unsafe extern "C" fn() -> u32;
type FnOutPtr = unsafe extern "C" fn() -> *const u8;
type FnOutLen = unsafe extern "C" fn() -> u32;
type FnRulesJson = unsafe extern "C" fn() -> u32;
type FnLoadObs = unsafe extern "C" fn(*const u8, usize) -> u32;
type FnSaveSlot = unsafe extern "C" fn(u32) -> u32;
type FnRestoreSlot = unsafe extern "C" fn(u32) -> u32;
type FnStep = unsafe extern "C" fn(*const u8, usize) -> u32;
type FnStepN = unsafe extern "C" fn(*const u8, usize, u32) -> u32;
type FnStateJson = unsafe extern "C" fn() -> u32;
type FnTraceBullet = unsafe extern "C" fn(f64, f64, f64, f64, i32, u32) -> u32;
type FnTraceBulletAged = unsafe extern "C" fn(f64, f64, f64, f64, i32, u32, u32) -> u32;
type FnProbe = unsafe extern "C" fn(*const u8, usize, u32, u32, i32) -> u32;

#[cfg(windows)]
mod sys {
    use super::*;
    #[link(name = "kernel32")]
    extern "system" {
        fn LoadLibraryA(name: *const c_char) -> *mut c_void;
        fn GetProcAddress(module: *mut c_void, name: *const c_char) -> *const c_void;
        fn FreeLibrary(module: *mut c_void) -> i32;
    }

    pub const LIB_NAME: &str = "tank_sim.dll";

    pub unsafe fn open(path: &Path) -> *mut c_void {
        let Ok(cpath) = CString::new(path.to_string_lossy().as_bytes()) else {
            return std::ptr::null_mut();
        };
        LoadLibraryA(cpath.as_ptr())
    }

    pub unsafe fn sym(handle: *mut c_void, name: &str) -> *const c_void {
        let c = CString::new(name).unwrap();
        GetProcAddress(handle, c.as_ptr())
    }

    pub unsafe fn close(handle: *mut c_void) {
        if !handle.is_null() {
            FreeLibrary(handle);
        }
    }
}

#[cfg(unix)]
mod sys {
    use super::*;
    extern "C" {
        fn dlopen(filename: *const c_char, flag: i32) -> *mut c_void;
        fn dlsym(handle: *mut c_void, symbol: *const c_char) -> *const c_void;
        fn dlclose(handle: *mut c_void) -> i32;
    }

    #[cfg(target_os = "macos")]
    pub const LIB_NAME: &str = "libtank_sim.dylib";
    #[cfg(not(target_os = "macos"))]
    pub const LIB_NAME: &str = "libtank_sim.so";

    pub unsafe fn open(path: &Path) -> *mut c_void {
        let Ok(cpath) = CString::new(path.to_string_lossy().as_bytes()) else {
            return std::ptr::null_mut();
        };
        dlopen(cpath.as_ptr(), 2 /* RTLD_NOW */)
    }

    pub unsafe fn sym(handle: *mut c_void, name: &str) -> *const c_void {
        let c = CString::new(name).unwrap();
        dlsym(handle, c.as_ptr())
    }

    pub unsafe fn close(handle: *mut c_void) {
        if !handle.is_null() {
            dlclose(handle);
        }
    }
}

pub struct SimClient {
    handle: *mut c_void,
    fn_abi_version: FnAbiVersion,
    fn_out_ptr: FnOutPtr,
    fn_out_len: FnOutLen,
    fn_rules_json: FnRulesJson,
    fn_load_obs: FnLoadObs,
    fn_save_slot: FnSaveSlot,
    fn_restore_slot: FnRestoreSlot,
    fn_step: FnStep,
    fn_step_n: FnStepN,
    fn_state_json: FnStateJson,
    fn_trace_bullet: FnTraceBullet,
    fn_trace_bullet_aged: Option<FnTraceBulletAged>,
    fn_trace_bullet_hit: Option<FnTraceBullet>,
    fn_trace_bullet_aged_hit: Option<FnTraceBulletAged>,
    fn_probe: Option<FnProbe>,
}

impl Drop for SimClient {
    fn drop(&mut self) {
        unsafe { sys::close(self.handle) };
    }
}

impl SimClient {
    pub fn new(explicit_path: Option<&Path>) -> Result<Self, String> {
        let mut candidates: Vec<PathBuf> = Vec::new();
        if let Some(p) = explicit_path {
            candidates.push(p.to_path_buf());
        } else {
            if let Ok(exe) = std::env::current_exe() {
                if let Some(dir) = exe.parent() {
                    candidates.push(dir.join(sys::LIB_NAME));
                    candidates.push(dir.join("sdk").join(sys::LIB_NAME));
                    candidates.push(dir.join("..").join("..").join("sdk").join(sys::LIB_NAME));
                    candidates.push(
                        dir.join("..").join("..").join("..").join("..").join("sdk").join(sys::LIB_NAME),
                    );
                }
            }
            candidates.push(PathBuf::from(sys::LIB_NAME));
            candidates.push(PathBuf::from("sdk").join(sys::LIB_NAME));
            candidates.push(PathBuf::from("..").join("..").join("sdk").join(sys::LIB_NAME));
        }

        let mut handle = std::ptr::null_mut();
        for cand in &candidates {
            if cand.is_file() {
                let h = unsafe { sys::open(cand) };
                if !h.is_null() {
                    handle = h;
                    break;
                }
            }
        }
        if handle.is_null() {
            return Err(format!(
                "cannot load {} (copy {} beside your bot executable or into sdk/)",
                sys::LIB_NAME,
                sys::LIB_NAME
            ));
        }

        unsafe {
            let load_req = |name: &str| -> Result<*const c_void, String> {
                let p = sys::sym(handle, name);
                if p.is_null() {
                    Err(format!("missing symbol {name} in {}", sys::LIB_NAME))
                } else {
                    Ok(p)
                }
            };
            let load_opt = |name: &str| -> Option<*const c_void> {
                let p = sys::sym(handle, name);
                if p.is_null() { None } else { Some(p) }
            };
            let res = (|| -> Result<Self, String> {
                Ok(Self {
                    handle,
                    fn_abi_version: std::mem::transmute(load_req("sim_abi_version")?),
                    fn_out_ptr: std::mem::transmute(load_req("sim_out_ptr")?),
                    fn_out_len: std::mem::transmute(load_req("sim_out_len")?),
                    fn_rules_json: std::mem::transmute(load_req("sim_rules_json")?),
                    fn_load_obs: std::mem::transmute(load_req("sim_load_obs")?),
                    fn_save_slot: std::mem::transmute(load_req("sim_save_slot")?),
                    fn_restore_slot: std::mem::transmute(load_req("sim_restore_slot")?),
                    fn_step: std::mem::transmute(load_req("sim_step")?),
                    fn_step_n: std::mem::transmute(load_req("sim_step_n")?),
                    fn_state_json: std::mem::transmute(load_req("sim_state_json")?),
                    fn_trace_bullet: std::mem::transmute(load_req("sim_trace_bullet")?),
                    fn_trace_bullet_aged: load_opt("sim_trace_bullet_aged")
                        .map(|p| std::mem::transmute(p)),
                    fn_trace_bullet_hit: load_opt("sim_trace_bullet_hit")
                        .map(|p| std::mem::transmute(p)),
                    fn_trace_bullet_aged_hit: load_opt("sim_trace_bullet_aged_hit")
                        .map(|p| std::mem::transmute(p)),
                    fn_probe: load_opt("sim_probe").map(|p| std::mem::transmute(p)),
                })
            })();
            if res.is_err() {
                sys::close(handle);
            }
            res
        }
    }

    fn read_out(&self) -> String {
        unsafe {
            let len = (self.fn_out_len)() as usize;
            if len == 0 {
                return "{}".to_string();
            }
            let ptr = (self.fn_out_ptr)();
            if ptr.is_null() {
                return "{}".to_string();
            }
            let slice = std::slice::from_raw_parts(ptr, len);
            String::from_utf8_lossy(slice).into_owned()
        }
    }

    pub fn abi_version(&self) -> u32 {
        unsafe { (self.fn_abi_version)() }
    }

    pub fn rules(&self) -> String {
        unsafe { (self.fn_rules_json)() };
        self.read_out()
    }

    pub fn load_obs(&self, obs_json: &str) -> Result<String, String> {
        let bytes = obs_json.as_bytes();
        let ok = unsafe { (self.fn_load_obs)(bytes.as_ptr(), bytes.len()) };
        let out = self.read_out();
        if ok != 1 {
            return Err(format!("sim_load_obs failed: {out}"));
        }
        Ok(out)
    }

    pub fn save_slot(&self, slot: u32) -> bool {
        unsafe { (self.fn_save_slot)(slot) == 1 }
    }

    pub fn restore_slot(&self, slot: u32) -> bool {
        unsafe { (self.fn_restore_slot)(slot) == 1 }
    }

    /// Advance 1 tick. IMPORTANT: `keys[i]` controls `obs.tanks[i]` (list index, NOT `tank.id`).
    pub fn step(&self, keys: &[u8]) -> String {
        let masked: Vec<u8> = keys.iter().map(|&k| k & 0x1F).collect();
        let ptr = if masked.is_empty() { std::ptr::null() } else { masked.as_ptr() };
        unsafe { (self.fn_step)(ptr, masked.len()) };
        self.read_out()
    }

    /// Advance `ticks` ticks holding `keys` (indexed by `obs.tanks` list order, NOT `tank.id`).
    pub fn step_n(&self, keys: &[u8], ticks: u32) -> String {
        let masked: Vec<u8> = keys.iter().map(|&k| k & 0x1F).collect();
        let ptr = if masked.is_empty() { std::ptr::null() } else { masked.as_ptr() };
        unsafe { (self.fn_step_n)(ptr, masked.len(), ticks) };
        self.read_out()
    }

    pub fn state(&self) -> String {
        unsafe { (self.fn_state_json)() };
        self.read_out()
    }

    pub fn trace_bullet(
        &self,
        x: f64,
        y: f64,
        vx: f64,
        vy: f64,
        owner: i32,
        max_ticks: u32,
        ticks_left: u32,
    ) -> Result<String, String> {
        if ticks_left == 250 {
            unsafe { (self.fn_trace_bullet)(x, y, vx, vy, owner, max_ticks) };
        } else {
            let f = self
                .fn_trace_bullet_aged
                .ok_or_else(|| "sim_trace_bullet_aged unavailable (needs ABI >= 3)".to_string())?;
            unsafe { f(x, y, vx, vy, owner, max_ticks, ticks_left) };
        }
        Ok(self.read_out())
    }

    /// Lightweight variant of `trace_bullet`: omits `points` for fast multi-angle sweeps.
    pub fn trace_bullet_hit(
        &self,
        x: f64,
        y: f64,
        vx: f64,
        vy: f64,
        owner: i32,
        max_ticks: u32,
        ticks_left: u32,
    ) -> Result<String, String> {
        if ticks_left == 250 {
            if let Some(f) = self.fn_trace_bullet_hit {
                unsafe { f(x, y, vx, vy, owner, max_ticks) };
                return Ok(self.read_out());
            }
        } else if let Some(f) = self.fn_trace_bullet_aged_hit {
            unsafe { f(x, y, vx, vy, owner, max_ticks, ticks_left) };
            return Ok(self.read_out());
        }
        self.trace_bullet(x, y, vx, vy, owner, max_ticks, ticks_left)
    }

    /// Raw packed plans: `num_plans * ticks * stride` bytes indexed by `obs.tanks` list order
    /// (NOT `tank.id`); `watch` is a `tank.id`.
    pub fn probe_raw(
        &self,
        packed_plans: &[u8],
        stride: u32,
        ticks: u32,
        watch: i32,
    ) -> Result<String, String> {
        let f = self
            .fn_probe
            .ok_or_else(|| "sim_probe unavailable (needs ABI >= 2)".to_string())?;
        let masked: Vec<u8> = packed_plans.iter().map(|&k| k & 0x1F).collect();
        let ptr = if masked.is_empty() { std::ptr::null() } else { masked.as_ptr() };
        unsafe { f(ptr, masked.len(), stride, ticks, watch) };
        Ok(self.read_out())
    }
}
