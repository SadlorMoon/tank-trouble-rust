# Tank Trouble Rust — Claude Code / AI Agent Entry Guide

Before making any code or documentation changes, read these files in order:

1. [`docs/DECISIONS.md`](./docs/DECISIONS.md) — Single-page authoritative product decisions, explicit non-goals, and intentional deviations from original 4399 v4.0. If any request conflicts with `DECISIONS.md`, stop and confirm with the user first.
2. [`docs/HANDOFF.md`](./docs/HANDOFF.md) — Universal multi-agent handoff manual: full 10-crate architecture map, completed baseline (`T0`–`T6.11`, `T8`–`T13`, and the 12-13 side-card / portrait / T7 display work), must-not-break invariants (golden physics checksum lock in `crates/tank_core/tests/classic_physics.rs`, 0 handwritten JS in `web/`, settled Flash VFX style, **do not restore Laika timeline micro-expressions**), exact build/test/WASM commands, and next tasks.
3. [`docs/ROADMAP.md`](./docs/ROADMAP.md) — Current status, task board, `T1` blind-test prompt (appendix A) and the latest progress notes (section 六). Finished task sections and older records live in [`docs/ROADMAP_历史.md`](./docs/ROADMAP_历史.md); read them only to trace history.
4. [`AGENTS.md`](./AGENTS.md) — Single-trunk (`main`) workflow, archive protection (`CONVERSATION_PURE_4399*.md` & `docs/raw_transcript/*` are read-only sealed archives — never overwrite), and the gates: `-D warnings` tests plus clippy at 0 warnings.
5. [`docs/audits/README.md`](./docs/audits/README.md) — Index of independent full-repo audits, Adobe Flash Player 32 SWF visual dissections, side-by-side contact sheets, and `T6.11` post-commit re-audit reports.
