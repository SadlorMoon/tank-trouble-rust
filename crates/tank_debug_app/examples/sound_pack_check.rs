//! 在无窗口环境中校验原版音效包，也可单独探测 WinMM。
#![deny(unsafe_code)]

#[path = "../src/audio.rs"]
mod audio;

use std::path::Path;
use std::process::{Command, ExitCode};

fn check_original(directory: &Path) -> Result<(), String> {
    let verifier = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tools/export_sound_pack.mjs");
    let status = Command::new("node")
        .arg(verifier)
        .arg("--check")
        .arg(directory)
        .status()
        .map_err(|error| format!("无法启动 Node.js 清单校验：{error}"))?;
    if !status.success() {
        return Err(format!("音效包清单校验失败（{status}）"));
    }
    audio::check_original_wavs(directory)
}

fn run() -> Result<(), String> {
    let mut args = std::env::args_os().skip(1);
    match (args.next(), args.next()) {
        (None, None) => {
            check_original(&audio::original_directory())?;
            println!("Rust 已解码全部 31 个 WAV（30 条 SWF 音轨与 1 个空流占位）。");
        }
        #[cfg(windows)]
        (Some(flag), None) if flag == "--probe-device" => match audio::probe_windows_audio() {
            Ok(elapsed) => println!("WinMM 完成 20 ms 静音缓冲，耗时 {elapsed:?}。"),
            Err(error) => println!("WinMM 探测未完成，音频可降级为静音：{error}"),
        },
        _ => return Err("用法：sound_pack_check [--probe-device]".into()),
    }
    Ok(())
}

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("{error}");
            ExitCode::FAILURE
        }
    }
}
