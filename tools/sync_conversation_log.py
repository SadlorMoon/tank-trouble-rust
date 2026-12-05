#!/usr/bin/env python3
"""Sync Antigravity conversation transcript into docs/CONVERSATION_PURE_4399.md and docs/raw_transcript/."""

from __future__ import annotations

import json
import os
import re
import shutil
import sys
from pathlib import Path

DEFAULT_CONV_ID = "229e06ff-3ead-4a17-8d0b-a38d4bb696aa"
REPO_ROOT = Path(__file__).resolve().parent.parent
MD_OUT = REPO_ROOT / "docs" / "CONVERSATION_PURE_4399.md"
RAW_OUT = REPO_ROOT / "docs" / "raw_transcript" / "transcript_pure_4399.jsonl"

USER_REQ_RE = re.compile(r"<USER_REQUEST>\s*(.*?)\s*</USER_REQUEST>", re.DOTALL)
META_RE = re.compile(r"\s*<ADDITIONAL_METADATA>.*?</ADDITIONAL_METADATA>\s*", re.DOTALL)


def clean_user_content(raw: str) -> str:
    m = USER_REQ_RE.search(raw)
    text = m.group(1) if m else META_RE.sub("", raw)
    return text.strip()


def find_logs_dir(conv_id: str) -> Path:
    base = Path.home() / ".gemini" / "antigravity" / "brain" / conv_id / ".system_generated" / "logs"
    if not base.exists():
        raise FileNotFoundError(f"Transcript logs dir not found: {base}")
    return base


def sync_conversation(conv_id: str) -> tuple[int, int, int]:
    logs_dir = find_logs_dir(conv_id)
    compact_src = logs_dir / "transcript.jsonl"
    full_src = logs_dir / "transcript_full.jsonl"
    src_for_md = full_src if full_src.exists() else compact_src

    RAW_OUT.parent.mkdir(parents=True, exist_ok=True)
    if compact_src.exists():
        shutil.copy2(compact_src, RAW_OUT)

    total_events = 0
    user_count = 0
    assistant_count = 0
    sections: list[str] = []

    with src_for_md.open("r", encoding="utf-8") as fh:
        for line in fh:
            line = line.strip()
            if not line:
                continue
            total_events += 1
            ev = json.loads(line)
            ev_type = ev.get("type")
            ts = ev.get("created_at", "")
            content = ev.get("content")
            if not isinstance(content, str) or not content.strip():
                continue

            if ev_type == "USER_INPUT":
                cleaned = clean_user_content(content)
                if not cleaned:
                    continue
                user_count += 1
                sections.append(f"## User #{user_count} ({ts})\n\n{cleaned}\n")
            elif ev_type == "PLANNER_RESPONSE":
                cleaned = content.strip()
                if not cleaned:
                    continue
                assistant_count += 1
                sections.append(f"### Assistant #{assistant_count} ({ts})\n\n{cleaned}\n")

    header = (
        "# 纯净 4399 v4.0 完整开发对话记录\n\n"
        f"> 对话 ID：`{conv_id}`\n"
        f"> 原始 JSONL 存档：`docs/raw_transcript/transcript_pure_4399.jsonl`（共 {total_events} 条步骤事件）\n"
        f"> 完整无截断渲染：{user_count} 轮用户输入，{assistant_count} 条助手回复\n"
        "> 终极验收总报告：`docs/OVERNIGHT_PURE_4399_REPORT.md`\n\n"
        "---\n\n"
    )
    MD_OUT.write_text(header + "\n".join(sections), encoding="utf-8", newline="\n")
    return total_events, user_count, assistant_count


def main() -> int:
    conv_id = sys.argv[1] if len(sys.argv) > 1 else os.environ.get("AGY_CONVERSATION_ID", DEFAULT_CONV_ID)
    total_events, user_count, assistant_count = sync_conversation(conv_id)
    print(
        f"Synced conversation {conv_id}: {total_events} events, "
        f"{user_count} user turns, {assistant_count} assistant turns -> {MD_OUT}"
    )
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
