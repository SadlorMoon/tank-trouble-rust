//! Pin the public CLI contract, including what an evaluator can see in results.
use std::process::Command;

#[test]
fn actual_result_labels_standard_looser_and_tighter_budgets() {
    for (arg, expected, mode, label) in [
        (None, 25, "standard", "标准"),
        (Some("25"), 25, "standard", "标准"),
        (Some("100"), 100, "relaxed", "放宽"),
        (Some("12"), 12, "tightened", "收紧"),
        (Some("0"), 1, "tightened", "收紧"),
    ] {
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_tank_arena"));
        cmd.args(["--bot", "dummy", "--bot", "dummy", "--max-ticks", "1"]);
        if let Some(ms) = arg {
            cmd.args(["--timeout-ms", ms]);
        }
        let text = cmd.output().unwrap();
        assert!(text.status.success());
        let line = String::from_utf8(text.stdout).unwrap();
        assert!(
            line.contains(&format!("思考时间：{expected} ms，{label}")),
            "{line}"
        );
        let out = cmd.arg("--json").output().unwrap();
        assert!(out.status.success());
        let json: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
        assert_eq!(json["thinking_budget"]["timeout_ms"], expected);
        assert_eq!(json["thinking_budget"]["mode"], mode);
    }
}
