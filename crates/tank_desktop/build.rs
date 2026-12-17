use std::env;
use std::fs;
use std::path::{Path, PathBuf};

fn main() {
    // 仅在 Windows GNU 目标下需要随 exe 放置 WebView2Loader.dll（MSVC 默认静态链接）
    let target_os = env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();
    let target_env = env::var("CARGO_CFG_TARGET_ENV").unwrap_or_default();
    if target_os != "windows" || target_env != "gnu" {
        return;
    }

    let arch_dir = match env::var("CARGO_CFG_TARGET_ARCH").as_deref() {
        Ok("x86_64") => "x64",
        Ok("x86") => "x86",
        Ok("aarch64") => "arm64",
        _ => return,
    };

    let Ok(out_dir) = env::var("OUT_DIR") else {
        return;
    };
    let Some(profile_dir) = find_profile_dir(Path::new(&out_dir)) else {
        return;
    };

    let build_dir = profile_dir.join("build");
    let Some(dll_src) = find_webview2_loader_dll(&build_dir, arch_dir) else {
        println!(
            "cargo:warning=WebView2Loader.dll ({arch_dir}) not found under {}",
            build_dir.display()
        );
        return;
    };

    let dll_dst = profile_dir.join("WebView2Loader.dll");
    let need_copy = match (fs::metadata(&dll_src), fs::metadata(&dll_dst)) {
        (Ok(src_m), Ok(dst_m)) => src_m.len() != dst_m.len(),
        (Ok(_), Err(_)) => true,
        _ => false,
    };
    if need_copy {
        if let Err(err) = fs::copy(&dll_src, &dll_dst) {
            println!(
                "cargo:warning=Failed to copy {} -> {}: {err}",
                dll_src.display(),
                dll_dst.display()
            );
            return;
        }
    }

    println!("cargo:rerun-if-changed={}", dll_src.display());
    println!("cargo:rerun-if-changed=build.rs");
}

/// 从 OUT_DIR（形如 target/<profile>/build/<crate>/<hash>/out 或 target/<profile>/build/<crate>-<hash>/out）
/// 向上定位到 target/<profile> 目录。
fn find_profile_dir(out_dir: &Path) -> Option<PathBuf> {
    for anc in out_dir.ancestors() {
        if anc.file_name().and_then(|s| s.to_str()) == Some("build") {
            return anc.parent().map(Path::to_path_buf);
        }
    }
    None
}

/// 兼容 Cargo 新旧两种 build 目录布局：
/// - 新布局：build/webview2-com-sys/<hash>/out/<arch>/WebView2Loader.dll
/// - 旧布局：build/webview2-com-sys-<hash>/out/<arch>/WebView2Loader.dll
fn find_webview2_loader_dll(build_dir: &Path, arch_dir: &str) -> Option<PathBuf> {
    let entries = fs::read_dir(build_dir).ok()?;
    for entry in entries.flatten() {
        let name = entry.file_name();
        let Some(name_str) = name.to_str() else {
            continue;
        };
        let path = entry.path();
        if name_str == "webview2-com-sys" && path.is_dir() {
            if let Ok(sub_entries) = fs::read_dir(&path) {
                for sub in sub_entries.flatten() {
                    let cand = sub.path().join("out").join(arch_dir).join("WebView2Loader.dll");
                    if cand.is_file() {
                        return Some(cand);
                    }
                }
            }
        } else if name_str.starts_with("webview2-com-sys-") && path.is_dir() {
            let cand = path.join("out").join(arch_dir).join("WebView2Loader.dll");
            if cand.is_file() {
                return Some(cand);
            }
        }
    }
    None
}
