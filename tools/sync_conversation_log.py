#!/usr/bin/env python3
"""Sync Antigravity conversation transcript into docs/CONVERSATION_PURE_4399.md and docs/raw_transcript/."""

from __future__ import annotations

import argparse
import json
import os
import re
import sys
from pathlib import Path

ARCHIVE_CONV_ID = "229e06ff-3ead-4a17-8d0b-a38d4bb696aa"
ARCHIVE_P2_CONV_ID = "6cb9daeb-737e-4690-8066-ec796cfd7be8"
ARCHIVE_P3_CONV_ID = "a4494c8a-e4a8-4b83-b0a7-19225b2d42a5"
DEFAULT_CONV_ID = ARCHIVE_CONV_ID
REPO_ROOT = Path(__file__).resolve().parent.parent
DOCS_DIR = REPO_ROOT / "docs"
RAW_DIR = DOCS_DIR / "raw_transcript"
MD_OUT = DOCS_DIR / "CONVERSATION_PURE_4399.md"
RAW_OUT = RAW_DIR / "transcript_pure_4399.jsonl"
P2_MD_OUT = DOCS_DIR / "CONVERSATION_PURE_4399_p2.md"
P2_RAW_OUT = RAW_DIR / "transcript_pure_4399_p2.jsonl"
P3_MD_OUT = DOCS_DIR / "CONVERSATION_PURE_4399_p3.md"
P3_RAW_OUT = RAW_DIR / "transcript_pure_4399_p3.jsonl"
SAFE_SUFFIX_RE = re.compile(r"^[A-Za-z0-9_-]{1,32}$")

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
    # Generic Windows user home paths (C:\Users\<name>, c:/Users/<name>, C:\\\\Users\\\\<name>, file:///c%3a/Users/<name>)
    (
        re.compile(
            r"c(?:%3a|:)(?:\\+|/)users(?:\\+|/)[A-Za-z0-9._-]+(?![A-Za-z0-9._-])",
            re.IGNORECASE,
        ),
        "<USER_HOME>",
    ),
    (
        re.compile(
            r"\busers(?:\\+|/)cue(?![A-Za-z0-9._-])",
            re.IGNORECASE,
        ),
        "users/<USER>",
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


def resolve_output_paths(conv_id: str, suffix: str | None = None) -> tuple[Path, Path]:
    """Resolve output paths while physically preventing non-archive conversations from overwriting Part 1 or Part 2."""
    if suffix:
        clean = suffix.strip()
        if not SAFE_SUFFIX_RE.match(clean):
            raise ValueError(f"Invalid --suffix `{suffix}` (only [A-Za-z0-9_-] allowed, max 32 chars)")
        if clean.lower() == "p2" and conv_id != ARCHIVE_P2_CONV_ID:
            raise RuntimeError(
                f"Refusing to overwrite archived Part 2 (6cb9daeb) transcript with conversation {conv_id}; use a new --suffix (e.g. p4)"
            )
        if clean.lower() == "p3" and conv_id != ARCHIVE_P3_CONV_ID:
            raise RuntimeError(
                f"Refusing to overwrite archived Part 3 (a4494c8a) transcript with conversation {conv_id}; use a new --suffix (e.g. p4)"
            )
        return (
            DOCS_DIR / f"CONVERSATION_PURE_4399_{clean}.md",
            RAW_DIR / f"transcript_pure_4399_{clean}.jsonl",
        )
    if conv_id == ARCHIVE_CONV_ID:
        return MD_OUT, RAW_OUT
    if conv_id == ARCHIVE_P2_CONV_ID:
        return P2_MD_OUT, P2_RAW_OUT
    if conv_id == ARCHIVE_P3_CONV_ID:
        return P3_MD_OUT, P3_RAW_OUT
    # Safety guard: any conversation other than archived ones MUST NEVER overwrite archived files.
    short = re.sub(r"[^A-Za-z0-9]", "", conv_id)[:8] or "new"
    return (
        DOCS_DIR / f"CONVERSATION_PURE_4399_conv_{short}.md",
        RAW_DIR / f"transcript_pure_4399_conv_{short}.jsonl",
    )


def sync_conversation(conv_id: str, suffix: str | None = None) -> tuple[int, int, int, Path]:
    md_out, raw_out = resolve_output_paths(conv_id, suffix)
    if conv_id != ARCHIVE_CONV_ID and (md_out == MD_OUT or raw_out == RAW_OUT):
        raise RuntimeError(
            f"Refusing to overwrite archived 229e06ff transcript with conversation {conv_id}"
        )
    if conv_id != ARCHIVE_P2_CONV_ID and (md_out == P2_MD_OUT or raw_out == P2_RAW_OUT):
        raise RuntimeError(
            f"Refusing to overwrite archived Part 2 (6cb9daeb) transcript with conversation {conv_id}"
        )
    if conv_id != ARCHIVE_P3_CONV_ID and (md_out == P3_MD_OUT or raw_out == P3_RAW_OUT):
        raise RuntimeError(
            f"Refusing to overwrite archived Part 3 (a4494c8a) transcript with conversation {conv_id}"
        )

    logs_dir = find_logs_dir(conv_id)
    compact_src = logs_dir / "transcript.jsonl"
    full_src = logs_dir / "transcript_full.jsonl"
    src_for_md = full_src if full_src.exists() else compact_src

    raw_out.parent.mkdir(parents=True, exist_ok=True)
    known_secrets: set[str] = set()
    if compact_src.exists():
        raw_text = compact_src.read_text(encoding="utf-8", errors="replace")
        known_secrets |= extract_secrets(raw_text)
    full_text = src_for_md.read_text(encoding="utf-8", errors="replace")
    known_secrets |= extract_secrets(full_text)

    if compact_src.exists():
        raw_out.write_text(redact_secrets(raw_text, known_secrets), encoding="utf-8", newline="\n")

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

    raw_rel = raw_out.relative_to(REPO_ROOT).as_posix()
    title_suffix = f"（{suffix}）" if suffix else ""
    header = (
        f"# 纯净 4399 v4.0 完整开发对话记录{title_suffix}\n\n"
        f"> 对话 ID：`{conv_id}`\n"
        f"> 原始 JSONL 存档：`{raw_rel}`（共 {total_events} 条步骤事件）\n"
        f"> 完整无截断渲染：{user_count} 轮用户输入，{assistant_count} 条助手回复\n"
        "> 历史 Part 1 归档：`docs/CONVERSATION_PURE_4399.md`（`229e06ff`，只读封存）\n\n"
        "---\n\n"
    )
    md_out.write_text(header + "\n".join(sections), encoding="utf-8", newline="\n")
    return total_events, user_count, assistant_count, md_out


def main() -> int:
    parser = argparse.ArgumentParser(
        description="Sync Antigravity conversation transcript without overwriting archived 229e06ff logs."
    )
    parser.add_argument(
        "conv_id",
        nargs="?",
        default=os.environ.get("AGY_CONVERSATION_ID", DEFAULT_CONV_ID),
        help="Conversation UUID to sync",
    )
    parser.add_argument(
        "--suffix",
        default=None,
        help="Output filename suffix (e.g. `p2` -> CONVERSATION_PURE_4399_p2.md). Required for clean Part 2+ logs.",
    )
    args = parser.parse_args()
    total_events, user_count, assistant_count, md_out = sync_conversation(args.conv_id, args.suffix)
    print(
        f"Synced conversation {args.conv_id}: {total_events} events, "
        f"{user_count} user turns, {assistant_count} assistant turns -> {md_out}"
    )
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
