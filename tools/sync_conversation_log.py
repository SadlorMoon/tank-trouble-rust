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
SECRET_CAPTURE_PATTERNS = [
    re.compile(r"密码\s*[:：]?\s*([^\s，,。;；\"'<>\\]+)"),
    re.compile(r'\$env:SSH_PW\s*=\s*\\?"([^"\\]+)\\?"'),
    re.compile(r"password\s*=\s*\\?['\"]([^'\"\\]+)\\?['\"]", re.IGNORECASE),
]

HOST_PRIVACY_REPLACEMENTS: list[tuple[re.Pattern[str], str]] = [
    # Private LAN RFC1918 IPv4 addresses
    (
        re.compile(
            r"(?<![0-9.])(?:192\.168\.\d{1,3}\.\d{1,3}|10\.\d{1,3}\.\d{1,3}\.\d{1,3}|172\.(?:1[6-9]|2\d|3[01])\.\d{1,3}\.\d{1,3})(?![0-9.])"
        ),
        "[LAN_IP]",
    ),
    # Local proxy TUN IPv4 range (198.18.0.0/15)
    (
        re.compile(r"(?<![0-9.])198\.1[89]\.\d{1,3}\.\d{1,3}(?![0-9.])"),
        "[PROXY_IP]",
    ),
    # Non-loopback public IPv4 addresses
    (
        re.compile(
            r"(?<![0-9.])(?!127\.0\.0\.1|0\.0\.0\.0|255\.255\.255\.255)(?:(?:[1-9]\d?|1\d\d|2[0-4]\d|25[0-5])\.){3}(?:[0-9]|[1-9]\d|1\d\d|2[0-4]\d|25[0-5])(?![0-9.])"
        ),
        "[SERVER_IP]",
    ),
    # Generic SSH tunnel hostnames (e.g. ssh.<domain>.xyz)
    (
        re.compile(r"\bssh\.[A-Za-z0-9-]+\.[A-Za-z]{2,}\b", re.IGNORECASE),
        "[SSH_TUNNEL_HOST]",
    ),
    # Generic Windows default machine names
    (re.compile(r"\bDESKTOP-[A-Z0-9]{4,12}\b", re.IGNORECASE), "[LOCAL_HOST]"),
    # Generic Windows user home paths (C:\Users\<name>, c:/Users/<name>, file:///c%3a/Users/<name>)
    (
        re.compile(
            r"c(?:%3a|:)(?:\\\\|\\|/)users(?:\\\\|\\|/)[A-Za-z0-9._-]+(?=(?:\\\\|\\|/|\b|[^A-Za-z0-9_]))",
            re.IGNORECASE,
        ),
        "<USER_HOME>",
    ),
]


def load_local_redact_rules() -> list[tuple[str, str]]:
    """Optionally load user-local literal redaction pairs from ~/.tank_redact.json (outside repo)."""
    cfg_path = Path.home() / ".tank_redact.json"
    if not cfg_path.is_file():
        return []
    try:
        data = json.loads(cfg_path.read_text(encoding="utf-8"))
        pairs = data.get("literal_replacements", [])
        return [(str(a), str(b)) for a, b in pairs if a]
    except Exception:
        return []


LOCAL_LITERAL_REPLACEMENTS = load_local_redact_rules()


def extract_secrets(text: str) -> set[str]:
    found: set[str] = set()
    for pat in SECRET_CAPTURE_PATTERNS:
        for m in pat.finditer(text):
            val = m.group(1)
            if len(val) >= 4 and val != "[REDACTED]":
                found.add(val)
    return found


def redact_secrets(text: str, extra_secrets: set[str] | None = None) -> str:
    secrets = extract_secrets(text)
    if extra_secrets:
        secrets |= extra_secrets
    for secret in sorted(secrets, key=len, reverse=True):
        text = text.replace(secret, "[REDACTED]")
    for literal, replacement in LOCAL_LITERAL_REPLACEMENTS:
        text = text.replace(literal, replacement)
    for pattern, replacement in HOST_PRIVACY_REPLACEMENTS:
        text = pattern.sub(replacement, text)
    return text


def clean_user_content(raw: str, extra_secrets: set[str] | None = None) -> str:
    m = USER_REQ_RE.search(raw)
    text = m.group(1) if m else META_RE.sub("", raw)
    return redact_secrets(text.strip(), extra_secrets)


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
    known_secrets: set[str] = set()
    if compact_src.exists():
        raw_text = compact_src.read_text(encoding="utf-8", errors="replace")
        known_secrets |= extract_secrets(raw_text)
    full_text = src_for_md.read_text(encoding="utf-8", errors="replace")
    known_secrets |= extract_secrets(full_text)

    if compact_src.exists():
        RAW_OUT.write_text(redact_secrets(raw_text, known_secrets), encoding="utf-8", newline="\n")

    total_events = 0
    user_count = 0
    assistant_count = 0
    sections: list[str] = []

    for line in full_text.splitlines():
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
            cleaned = clean_user_content(content, known_secrets)
            if not cleaned:
                continue
            user_count += 1
            sections.append(f"## User #{user_count} ({ts})\n\n{cleaned}\n")
        elif ev_type == "PLANNER_RESPONSE":
            cleaned = redact_secrets(content.strip(), known_secrets)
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
