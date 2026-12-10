//! Native desktop shell for Pure 4399 TankTrouble.
//!
//! Embeds `tank_server` in-process on a dedicated Tokio runtime thread and renders
//! the unified `web/` frontend inside a native WebView2 window with zero orphan
//! background processes on close.

#![cfg_attr(
    all(target_os = "windows", not(debug_assertions)),
    windows_subsystem = "windows"
)]

use std::env;
use std::fs;
use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::process;
use std::sync::mpsc as std_mpsc;
use std::thread::{self, JoinHandle};
use std::time::Duration;

use tank_server::{spawn_server, ServerConfig};
use tao::dpi::{LogicalSize, PhysicalPosition};
use tao::event::{ElementState, Event, WindowEvent};
use tao::event_loop::{ControlFlow, EventLoop, EventLoopBuilder};
use tao::keyboard::KeyCode;
use tao::window::{Fullscreen, Window, WindowBuilder};
use tokio::sync::oneshot;
use wry::{WebContext, WebViewBuilder};

const WINDOW_TITLE: &str = "坦克动荡 4399 — TankTrouble Desktop";
const DEFAULT_BIND_ADDR: &str = "127.0.0.1:0";
const DEFAULT_ENTRY_PATH: &str = "/";
const PLAY_ENTRY_PATH: &str = "/play.html";
const LAN_BIND_ADDR: &str = "0.0.0.0:8080";
const DEFAULT_WIDTH: u32 = 1280;
const DEFAULT_HEIGHT: u32 = 820;
const MIN_WIDTH: u32 = 800;
const MIN_HEIGHT: u32 = 560;
const APP_DATA_FOLDER: &str = "TankTrouble4399";

const DESKTOP_INIT_SCRIPT: &str = r#"
(() => {
  window.__TANK_DESKTOP__ = true;
  window.addEventListener('keydown', (e) => {
    if (e.key === 'F11' && !e.repeat) {
      e.preventDefault();
      if (window.ipc && typeof window.ipc.postMessage === 'function') {
        window.ipc.postMessage('toggle_fullscreen');
      }
    }
  }, true);
})();
"#;

#[derive(Clone, Debug, PartialEq, Eq)]
struct DesktopArgs {
    bind_addr: String,
    entry_path: String,
    web_dir: Option<PathBuf>,
    width: u32,
    height: u32,
    devtools: bool,
    console: bool,
}

impl Default for DesktopArgs {
    fn default() -> Self {
        Self {
            bind_addr: DEFAULT_BIND_ADDR.to_string(),
            entry_path: DEFAULT_ENTRY_PATH.to_string(),
            web_dir: None,
            width: DEFAULT_WIDTH,
            height: DEFAULT_HEIGHT,
            devtools: cfg!(debug_assertions),
            console: false,
        }
    }
}

#[derive(Debug, Clone)]
enum UserEvent {
    ToggleFullscreen,
    SetTitle(String),
    Exit,
}

struct EmbeddedServerHandle {
    local_addr: SocketAddr,
    shutdown_tx: Option<oneshot::Sender<()>>,
    thread: Option<JoinHandle<()>>,
}

impl EmbeddedServerHandle {
    fn local_addr(&self) -> SocketAddr {
        self.local_addr
    }

    fn shutdown(&mut self) {
        if let Some(tx) = self.shutdown_tx.take() {
            let _ = tx.send(());
        }
        if let Some(handle) = self.thread.take() {
            let _ = handle.join();
        }
    }
}

impl Drop for EmbeddedServerHandle {
    fn drop(&mut self) {
        self.shutdown();
    }
}

fn print_help() {
    println!(
        "tank_desktop — Native WebView2 desktop shell for TankTrouble 4399\n\n\
         USAGE:\n\
         \ttank_desktop [OPTIONS]\n\n\
         OPTIONS:\n\
         \t--bind <addr>       HTTP & WebSocket bind address (default: {DEFAULT_BIND_ADDR})\n\
         \t--lan               Bind LAN address ({LAN_BIND_ADDR}) so friends can join\n\
         \t--entry <path>      Initial web entry path to open (default: {DEFAULT_ENTRY_PATH})\n\
         \t--play              Shortcut for --entry {PLAY_ENTRY_PATH} (pure-Rust WASM frontend)\n\
         \t--web-dir <path>    Path to web/ frontend directory (auto-detected if omitted)\n\
         \t--width <u32>       Initial window width in logical px (default: {DEFAULT_WIDTH})\n\
         \t--height <u32>      Initial window height in logical px (default: {DEFAULT_HEIGHT})\n\
         \t--devtools          Enable WebView2 developer tools (off by default in release)\n\
         \t--console           Attach or open a console window on Windows release builds\n\
         \t-h, --help          Print this help message"
    );
}

fn parse_dimension(flag: &str, raw: &str, min_allowed: u32) -> Result<u32, String> {
    let value: u32 = raw
        .parse()
        .map_err(|_| format!("invalid {flag} value: {raw}"))?;
    if value < min_allowed {
        return Err(format!("{flag} must be >= {min_allowed} (got {value})"));
    }
    Ok(value)
}

fn normalize_entry_path(raw: &str) -> Result<String, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err("--entry path cannot be empty".to_string());
    }
    if trimmed.contains("://")
        || trimmed.starts_with("//")
        || trimmed.contains('\\')
        || trimmed.chars().any(char::is_control)
    {
        return Err(format!("invalid --entry path: {trimmed}"));
    }
    let rest = trimmed.trim_start_matches('/');
    if rest.is_empty() {
        Ok(DEFAULT_ENTRY_PATH.to_string())
    } else {
        Ok(format!("/{rest}"))
    }
}

fn parse_args<I: IntoIterator<Item = String>>(args: I) -> Result<Option<DesktopArgs>, String> {
    let mut parsed = DesktopArgs::default();
    let mut iter = args.into_iter();
    while let Some(arg) = iter.next() {
        match arg.as_str() {
            "-h" | "--help" => return Ok(None),
            "--bind" => {
                let val = iter
                    .next()
                    .ok_or_else(|| "--bind requires an address argument".to_string())?;
                parsed.bind_addr = val;
            }
            "--lan" => {
                parsed.bind_addr = LAN_BIND_ADDR.to_string();
            }
            "--play" => {
                parsed.entry_path = PLAY_ENTRY_PATH.to_string();
            }
            "--entry" => {
                let val = iter
                    .next()
                    .ok_or_else(|| "--entry requires a relative URL path".to_string())?;
                parsed.entry_path = normalize_entry_path(&val)?;
            }
            "--web-dir" => {
                let val = iter
                    .next()
                    .ok_or_else(|| "--web-dir requires a directory path".to_string())?;
                parsed.web_dir = Some(PathBuf::from(val));
            }
            "--width" => {
                let val = iter
                    .next()
                    .ok_or_else(|| "--width requires a pixel value".to_string())?;
                parsed.width = parse_dimension("--width", &val, 320)?;
            }
            "--height" => {
                let val = iter
                    .next()
                    .ok_or_else(|| "--height requires a pixel value".to_string())?;
                parsed.height = parse_dimension("--height", &val, 240)?;
            }
            "--devtools" => {
                parsed.devtools = true;
            }
            "--console" => {
                parsed.console = true;
            }
            other => {
                return Err(format!("unknown argument: {other} (use --help for usage)"));
            }
        }
    }
    Ok(Some(parsed))
}

fn has_web_entry(dir: &Path) -> bool {
    dir.join("index.html").is_file()
}

fn resolve_web_dir(
    explicit: Option<&Path>,
    exe_path: Option<&Path>,
    cwd: Option<&Path>,
) -> Result<PathBuf, String> {
    if let Some(dir) = explicit {
        if has_web_entry(dir) {
            return Ok(fs::canonicalize(dir).unwrap_or_else(|_| dir.to_path_buf()));
        }
        return Err(format!(
            "Specified --web-dir does not contain index.html: {}",
            dir.display()
        ));
    }

    let mut candidates = Vec::new();
    if let Some(exe_dir) = exe_path.and_then(Path::parent) {
        candidates.push(exe_dir.join("web"));
        if let Some(parent) = exe_dir.parent() {
            candidates.push(parent.join("web"));
            if let Some(grandparent) = parent.parent() {
                candidates.push(grandparent.join("web"));
                if let Some(great_grandparent) = grandparent.parent() {
                    candidates.push(great_grandparent.join("web"));
                }
            }
        }
    }
    if let Some(dir) = cwd {
        candidates.push(dir.join("web"));
        candidates.push(dir.join("tank-trouble-rust").join("web"));
    }

    for candidate in &candidates {
        if has_web_entry(candidate) {
            return Ok(fs::canonicalize(candidate).unwrap_or_else(|_| candidate.clone()));
        }
    }

    let searched = candidates
        .iter()
        .map(|p| format!("  - {}", p.display()))
        .collect::<Vec<_>>()
        .join("\n");
    Err(format!(
        "Could not locate web/index.html.\nPass --web-dir <path> or place the web/ folder next to tank_desktop.exe.\nSearched:\n{searched}"
    ))
}

fn resolve_webview_data_dir() -> PathBuf {
    let base = env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .or_else(|| env::var_os("XDG_DATA_HOME").map(PathBuf::from))
        .or_else(|| {
            env::var_os("HOME").map(|home| PathBuf::from(home).join(".local").join("share"))
        })
        .unwrap_or_else(env::temp_dir);
    let data_dir = base.join(APP_DATA_FOLDER).join("webview2");
    let _ = fs::create_dir_all(&data_dir);
    data_dir
}

fn webview_url_for(local_addr: SocketAddr) -> String {
    if local_addr.ip().is_unspecified() {
        if local_addr.is_ipv6() {
            format!("http://[::1]:{}", local_addr.port())
        } else {
            format!("http://127.0.0.1:{}", local_addr.port())
        }
    } else {
        format!("http://{local_addr}")
    }
}

fn start_embedded_server(config: ServerConfig) -> Result<EmbeddedServerHandle, String> {
    let (ready_tx, ready_rx) = std_mpsc::sync_channel::<Result<SocketAddr, String>>(1);
    let (shutdown_tx, shutdown_rx) = oneshot::channel::<()>();

    let thread = thread::Builder::new()
        .name("tank-server-rt".to_string())
        .spawn(move || {
            let runtime = match tokio::runtime::Builder::new_multi_thread()
                .enable_all()
                .build()
            {
                Ok(rt) => rt,
                Err(err) => {
                    let _ = ready_tx.send(Err(format!("Failed to start Tokio runtime: {err}")));
                    return;
                }
            };

            runtime.block_on(async move {
                match spawn_server(config).await {
                    Ok(server) => {
                        let addr = server.local_addr();
                        let _ = ready_tx.send(Ok(addr));
                        let _ = shutdown_rx.await;
                        server.shutdown().await;
                    }
                    Err(err) => {
                        let _ = ready_tx
                            .send(Err(format!("Failed to start embedded tank_server: {err}")));
                    }
                }
            });

            runtime.shutdown_timeout(Duration::from_millis(500));
        })
        .map_err(|err| format!("Failed to spawn server thread: {err}"))?;

    match ready_rx.recv() {
        Ok(Ok(local_addr)) => Ok(EmbeddedServerHandle {
            local_addr,
            shutdown_tx: Some(shutdown_tx),
            thread: Some(thread),
        }),
        Ok(Err(err)) => {
            let _ = thread.join();
            Err(err)
        }
        Err(_) => {
            let _ = thread.join();
            Err("Embedded tank_server thread exited unexpectedly during startup".to_string())
        }
    }
}

fn center_window(window: &Window) {
    let Some(monitor) = window
        .current_monitor()
        .or_else(|| window.primary_monitor())
    else {
        return;
    };
    let mon_pos = monitor.position();
    let mon_size = monitor.size();
    let win_size = window.outer_size();
    let x = mon_pos.x + (mon_size.width as i32 - win_size.width as i32) / 2;
    let y = mon_pos.y + (mon_size.height as i32 - win_size.height as i32) / 2;
    window.set_outer_position(PhysicalPosition::new(x.max(mon_pos.x), y.max(mon_pos.y)));
}

fn toggle_fullscreen(window: &Window) {
    if window.fullscreen().is_some() {
        window.set_fullscreen(None);
    } else {
        window.set_fullscreen(Some(Fullscreen::Borderless(None)));
    }
}

#[cfg(target_os = "windows")]
mod win_platform {
    use std::ffi::OsStr;
    use std::iter;
    use std::os::windows::ffi::OsStrExt;

    const ATTACH_PARENT_PROCESS: u32 = u32::MAX;
    const MB_OK: u32 = 0x0000_0000;
    const MB_ICONERROR: u32 = 0x0000_0010;

    #[link(name = "kernel32")]
    extern "system" {
        fn AttachConsole(dw_process_id: u32) -> i32;
        fn AllocConsole() -> i32;
    }

    #[link(name = "user32")]
    extern "system" {
        fn MessageBoxW(
            hwnd: isize,
            lp_text: *const u16,
            lp_caption: *const u16,
            u_type: u32,
        ) -> i32;
    }

    fn to_wide(text: &str) -> Vec<u16> {
        OsStr::new(text)
            .encode_wide()
            .chain(iter::once(0))
            .collect()
    }

    pub fn attach_parent_console() {
        unsafe {
            let _ = AttachConsole(ATTACH_PARENT_PROCESS);
        }
    }

    pub fn ensure_console() {
        unsafe {
            if AttachConsole(ATTACH_PARENT_PROCESS) == 0 {
                let _ = AllocConsole();
            }
        }
    }

    pub fn show_error_dialog(title: &str, message: &str) {
        let caption = to_wide(title);
        let body = to_wide(message);
        unsafe {
            let _ = MessageBoxW(0, body.as_ptr(), caption.as_ptr(), MB_OK | MB_ICONERROR);
        }
    }
}

fn report_fatal(message: &str) -> ! {
    eprintln!("tank_desktop error: {message}");
    #[cfg(target_os = "windows")]
    win_platform::show_error_dialog(WINDOW_TITLE, message);
    process::exit(1);
}

fn main() {
    let raw_args: Vec<String> = env::args().skip(1).collect();
    if raw_args.iter().any(|a| a == "--console") {
        #[cfg(target_os = "windows")]
        win_platform::ensure_console();
    } else if raw_args.iter().any(|a| a == "-h" || a == "--help") {
        #[cfg(target_os = "windows")]
        win_platform::attach_parent_console();
    }

    let args = match parse_args(raw_args) {
        Ok(Some(parsed)) => parsed,
        Ok(None) => {
            print_help();
            return;
        }
        Err(err) => {
            eprintln!("error: {err}");
            #[cfg(target_os = "windows")]
            win_platform::show_error_dialog(WINDOW_TITLE, &err);
            process::exit(2);
        }
    };

    let exe_path = env::current_exe().ok();
    let cwd = env::current_dir().ok();
    let web_dir =
        match resolve_web_dir(args.web_dir.as_deref(), exe_path.as_deref(), cwd.as_deref()) {
            Ok(dir) => dir,
            Err(err) => report_fatal(&err),
        };

    let server_config = ServerConfig {
        bind_addr: args.bind_addr.clone(),
        web_dir: Some(web_dir.clone()),
        auto_record_replays: true,
        ..Default::default()
    };

    let mut server = match start_embedded_server(server_config) {
        Ok(handle) => handle,
        Err(err) => report_fatal(&err),
    };

    let local_addr = server.local_addr();
    let webview_url = format!("{}{}", webview_url_for(local_addr), args.entry_path);
    let window_title = if local_addr.ip().is_unspecified() {
        format!("{WINDOW_TITLE} (LAN :{})", local_addr.port())
    } else {
        WINDOW_TITLE.to_string()
    };

    println!(
        "tank_desktop started: url={webview_url} bind={local_addr} web_dir={}",
        web_dir.display()
    );

    let event_loop: EventLoop<UserEvent> = EventLoopBuilder::with_user_event().build();
    let ipc_proxy = event_loop.create_proxy();

    let window = match WindowBuilder::new()
        .with_title(&window_title)
        .with_inner_size(LogicalSize::new(
            f64::from(args.width),
            f64::from(args.height),
        ))
        .with_min_inner_size(LogicalSize::new(
            f64::from(args.width.min(MIN_WIDTH)),
            f64::from(args.height.min(MIN_HEIGHT)),
        ))
        .with_resizable(true)
        .build(&event_loop)
    {
        Ok(win) => win,
        Err(err) => {
            server.shutdown();
            report_fatal(&format!("Failed to create native window: {err}"));
        }
    };
    center_window(&window);

    let data_dir = resolve_webview_data_dir();
    let mut web_context = WebContext::new(Some(data_dir));
    let webview = match WebViewBuilder::with_web_context(&mut web_context)
        .with_url(&webview_url)
        .with_autoplay(true)
        .with_devtools(args.devtools)
        .with_focused(true)
        .with_background_color((255, 255, 255, 255))
        .with_initialization_script(DESKTOP_INIT_SCRIPT)
        .with_ipc_handler(move |req| {
            let msg = req.body().trim();
            if msg == "toggle_fullscreen" {
                let _ = ipc_proxy.send_event(UserEvent::ToggleFullscreen);
            } else if msg == "exit" {
                let _ = ipc_proxy.send_event(UserEvent::Exit);
            } else if let Some(title) = msg.strip_prefix("set_title:") {
                let trimmed = title.trim();
                if !trimmed.is_empty() {
                    let _ = ipc_proxy.send_event(UserEvent::SetTitle(trimmed.to_string()));
                }
            }
        })
        .build(&window)
    {
        Ok(wv) => wv,
        Err(err) => {
            server.shutdown();
            report_fatal(&format!(
                "Failed to initialize WebView2 (ensure Microsoft Edge WebView2 Runtime is installed): {err}"
            ));
        }
    };

    // Tuple drop order guarantees WebView drops strictly before WebContext.
    let mut web_state = Some((webview, web_context));

    event_loop.run(move |event, _, control_flow| {
        *control_flow = ControlFlow::Wait;

        match event {
            Event::WindowEvent {
                event: WindowEvent::CloseRequested,
                ..
            }
            | Event::UserEvent(UserEvent::Exit) => {
                // Drop WebView (+ WebContext) first so WebView2 flushes storage and closes sockets
                // cleanly, then gracefully shut down the in-process tank_server before exiting.
                web_state.take();
                server.shutdown();
                *control_flow = ControlFlow::Exit;
            }
            Event::UserEvent(UserEvent::ToggleFullscreen) => {
                toggle_fullscreen(&window);
            }
            Event::UserEvent(UserEvent::SetTitle(title)) => {
                window.set_title(&title);
            }
            Event::WindowEvent {
                event:
                    WindowEvent::KeyboardInput {
                        event: key_event, ..
                    },
                ..
            } => {
                if key_event.state == ElementState::Pressed
                    && !key_event.repeat
                    && key_event.physical_key == KeyCode::F11
                {
                    toggle_fullscreen(&window);
                }
            }
            Event::LoopDestroyed => {
                web_state.take();
                server.shutdown();
            }
            _ => {}
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::{Ipv4Addr, Ipv6Addr};

    fn make_temp_root(tag: &str) -> PathBuf {
        let dir = env::temp_dir().join(format!("tank_desktop_test_{}_{}", process::id(), tag));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).expect("create temp test dir");
        dir
    }

    #[test]
    fn cli_args_parse_defaults_flags_and_errors() {
        let defaults = parse_args(Vec::<String>::new()).unwrap().unwrap();
        assert_eq!(defaults.bind_addr, DEFAULT_BIND_ADDR);
        assert_eq!(defaults.entry_path, "/");
        assert_eq!(defaults.web_dir, None);
        assert_eq!(defaults.width, DEFAULT_WIDTH);
        assert_eq!(defaults.height, DEFAULT_HEIGHT);
        assert_eq!(defaults.devtools, cfg!(debug_assertions));
        assert!(!defaults.console);

        let lan = parse_args(
            [
                "--lan",
                "--web-dir",
                "custom_web",
                "--width",
                "1600",
                "--height",
                "900",
                "--devtools",
                "--console",
            ]
            .into_iter()
            .map(String::from),
        )
        .unwrap()
        .unwrap();
        assert_eq!(lan.bind_addr, LAN_BIND_ADDR);
        assert_eq!(lan.web_dir, Some(PathBuf::from("custom_web")));
        assert_eq!(lan.width, 1600);
        assert_eq!(lan.height, 900);
        assert!(lan.devtools);
        assert!(lan.console);

        let custom_bind = parse_args(["--bind", "127.0.0.1:18080"].into_iter().map(String::from))
            .unwrap()
            .unwrap();
        assert_eq!(custom_bind.bind_addr, "127.0.0.1:18080");

        assert_eq!(parse_args(["--help".to_string()]).unwrap(), None);
        assert_eq!(parse_args(["-h".to_string()]).unwrap(), None);
        assert!(parse_args(["--bind".to_string()]).is_err());
        assert!(parse_args(["--web-dir".to_string()]).is_err());
        assert!(parse_args(["--width".to_string(), "100".to_string()]).is_err());
        assert!(parse_args(["--height".to_string(), "abc".to_string()]).is_err());
        assert!(parse_args(["--unknown".to_string()]).is_err());
    }

    #[test]
    fn resolve_web_dir_checks_explicit_exe_and_cwd_layouts() {
        let root = make_temp_root("resolve");

        // 1. Packaged layout: <exe_dir>/web/index.html
        let pkg_exe = root.join("pkg").join("tank_desktop.exe");
        let pkg_web = root.join("pkg").join("web");
        fs::create_dir_all(&pkg_web).unwrap();
        fs::write(pkg_web.join("index.html"), "<!doctype html>").unwrap();
        let found_pkg = resolve_web_dir(None, Some(&pkg_exe), None).unwrap();
        assert_eq!(
            found_pkg,
            fs::canonicalize(&pkg_web).unwrap_or(pkg_web.clone())
        );

        // 2. Cargo build layout: <repo>/target/release/tank_desktop.exe -> <repo>/web/index.html
        let repo_root = root.join("repo");
        let cargo_exe = repo_root
            .join("target")
            .join("release")
            .join("tank_desktop.exe");
        let repo_web = repo_root.join("web");
        fs::create_dir_all(&repo_web).unwrap();
        fs::write(repo_web.join("index.html"), "<!doctype html>").unwrap();
        let found_cargo = resolve_web_dir(None, Some(&cargo_exe), None).unwrap();
        assert_eq!(
            found_cargo,
            fs::canonicalize(&repo_web).unwrap_or(repo_web.clone())
        );

        // 3. Explicit --web-dir overrides search and validates index.html presence
        let found_explicit = resolve_web_dir(Some(&pkg_web), Some(&cargo_exe), None).unwrap();
        assert_eq!(
            found_explicit,
            fs::canonicalize(&pkg_web).unwrap_or(pkg_web.clone())
        );
        let empty_dir = root.join("empty");
        fs::create_dir_all(&empty_dir).unwrap();
        assert!(resolve_web_dir(Some(&empty_dir), None, None).is_err());

        // 4. CWD fallback: <cwd>/web/index.html
        let found_cwd = resolve_web_dir(None, None, Some(&repo_root)).unwrap();
        assert_eq!(
            found_cwd,
            fs::canonicalize(&repo_web).unwrap_or(repo_web.clone())
        );

        // 5. Missing everywhere returns descriptive error
        assert!(resolve_web_dir(None, None, Some(&empty_dir)).is_err());

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn webview_url_rewrites_unspecified_bind_to_loopback() {
        assert_eq!(
            webview_url_for(SocketAddr::from((Ipv4Addr::UNSPECIFIED, 8080))),
            "http://127.0.0.1:8080"
        );
        assert_eq!(
            webview_url_for(SocketAddr::from((Ipv6Addr::UNSPECIFIED, 8080))),
            "http://[::1]:8080"
        );
        assert_eq!(
            webview_url_for(SocketAddr::from((Ipv4Addr::LOCALHOST, 54321))),
            "http://127.0.0.1:54321"
        );
    }

    #[test]
    fn cli_entry_and_play_flags_normalize_leading_slash() {
        let default_args = parse_args(Vec::<String>::new()).unwrap().unwrap();
        assert_eq!(default_args.entry_path, "/");

        let play_args = parse_args(["--play".to_string()]).unwrap().unwrap();
        assert_eq!(play_args.entry_path, "/play.html");

        let bare_entry = parse_args(["--entry", "play.html"].into_iter().map(String::from))
            .unwrap()
            .unwrap();
        assert_eq!(bare_entry.entry_path, "/play.html");

        let slash_entry = parse_args(
            ["--entry", "/play.html?autostart=1"]
                .into_iter()
                .map(String::from),
        )
        .unwrap()
        .unwrap();
        assert_eq!(slash_entry.entry_path, "/play.html?autostart=1");

        let root_entry = parse_args(["--entry", "/"].into_iter().map(String::from))
            .unwrap()
            .unwrap();
        assert_eq!(root_entry.entry_path, "/");

        assert!(parse_args(["--entry".to_string()]).is_err());
        assert!(parse_args(["--entry", ""].into_iter().map(String::from)).is_err());
        assert!(parse_args(
            ["--entry", "http://example.com"]
                .into_iter()
                .map(String::from)
        )
        .is_err());
    }
}
