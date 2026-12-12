//! Presentation-only, never part of Battle, TickObservation, inputs or team tactics.
//! Profile carries no command field. Clock keys are completed frame boundaries (not milliseconds).
use crate::{MAX_TANKS, TEAM_MSG_COOLDOWN_TICKS};
pub const THOUGHT_CHARS: usize = 8;
pub const THOUGHT_TTL: u8 = 50;
pub const PROFILE_CHARS: usize = 32;
pub const MAX_DISPLAY_BYTES: usize = MAX_TANKS * 600;

pub fn clean_label(s: &str, limit: usize) -> String {
    s.trim()
        .chars()
        .filter(|c| !c.is_control())
        .take(limit)
        .collect::<String>()
        .trim()
        .to_owned()
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct BotProfile {
    pub name: String,
    pub author: String,
    pub version: String,
    pub color: String,
}
impl BotProfile {
    pub fn new(name: &str, author: &str, version: &str, color: &str) -> Self {
        Self {
            name: clean_label(name, PROFILE_CHARS),
            author: clean_label(author, PROFILE_CHARS),
            version: clean_label(version, PROFILE_CHARS),
            color: clean_label(color, PROFILE_CHARS),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DisplayEvent {
    Profile {
        slot: u8,
        info: BotProfile,
    },
    Thought {
        slot: u8,
        text: String,
        remaining: u8,
    },
}
impl DisplayEvent {
    pub fn slot(&self) -> usize {
        match self {
            Self::Profile { slot, .. } | Self::Thought { slot, .. } => usize::from(*slot),
        }
    }
    pub fn encoded_len(&self) -> usize {
        match self {
            Self::Profile { info, .. } => {
                6 + info.name.len() + info.author.len() + info.version.len() + info.color.len()
            }
            Self::Thought { text, .. } => 4 + text.len(),
        }
    }
    pub fn encode(&self, out: &mut Vec<u8>) {
        let put = |out: &mut Vec<u8>, s: &str, n| {
            let label = clean_label(s, n);
            out.push(label.len() as u8);
            out.extend_from_slice(label.as_bytes());
        };
        match self {
            Self::Profile { slot, info } => {
                out.extend_from_slice(&[1, *slot]);
                for s in [&info.name, &info.author, &info.version, &info.color] {
                    put(out, s, PROFILE_CHARS);
                }
            }
            Self::Thought {
                slot,
                text,
                remaining,
            } => {
                out.extend_from_slice(&[2, *slot, (*remaining).min(THOUGHT_TTL)]);
                put(out, text, THOUGHT_CHARS);
            }
        }
    }
    pub fn decode(raw: &mut &[u8]) -> Option<Self> {
        fn byte(input: &mut &[u8]) -> Option<u8> {
            let (&v, tail) = input.split_first()?;
            *input = tail;
            Some(v)
        }
        fn label(input: &mut &[u8], n: usize) -> Option<String> {
            let length = usize::from(byte(input)?);
            let (data, tail) = input.split_at_checked(length)?;
            let text = std::str::from_utf8(data).ok()?;
            if text.chars().count() > n {
                return None;
            }
            *input = tail;
            Some(clean_label(text, n))
        }
        let tag = byte(raw)?;
        let slot = byte(raw)?;
        if usize::from(slot) >= MAX_TANKS {
            return None;
        }
        match tag {
            1 => Some(Self::Profile {
                slot,
                info: BotProfile {
                    name: label(raw, PROFILE_CHARS)?,
                    author: label(raw, PROFILE_CHARS)?,
                    version: label(raw, PROFILE_CHARS)?,
                    color: label(raw, PROFILE_CHARS)?,
                },
            }),
            2 => {
                let remaining = byte(raw)?;
                let text = label(raw, THOUGHT_CHARS)?;
                if remaining > THOUGHT_TTL || (remaining == 0) != text.is_empty() {
                    return None;
                }
                Some(Self::Thought {
                    slot,
                    text,
                    remaining,
                })
            }
            _ => None,
        }
    }
}

#[derive(Debug, Default, Clone, PartialEq, Eq)]
struct DisplaySlot {
    profile: Option<BotProfile>,
    thought: Option<(String, u64)>,
    last_update: Option<u64>,
}
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct DisplayBoard {
    slots: [DisplaySlot; MAX_TANKS],
}
impl DisplayBoard {
    pub fn profile(&self, slot: usize) -> Option<&BotProfile> {
        self.slots.get(slot)?.profile.as_ref()
    }
    pub fn thought(&self, slot: usize, tick: u64) -> Option<&str> {
        let (text, end) = self.slots.get(slot)?.thought.as_ref()?;
        (tick < *end).then_some(text.as_str())
    }
    pub fn clear_round(&mut self) {
        for s in &mut self.slots {
            s.thought = None;
            s.last_update = None;
        }
    }
    pub fn register(&mut self, slot: usize, info: BotProfile) -> Option<DisplayEvent> {
        let entry = self.slots.get_mut(slot)?;
        if entry.profile.is_some() || info == BotProfile::default() {
            return None;
        }
        entry.profile = Some(info.clone());
        Some(DisplayEvent::Profile {
            slot: slot as u8,
            info,
        })
    }
    pub fn clear(&mut self, slot: usize) -> Option<DisplayEvent> {
        let s = self.slots.get_mut(slot)?;
        s.last_update = None;
        s.thought.take().map(|_| DisplayEvent::Thought {
            slot: slot as u8,
            text: String::new(),
            remaining: 0,
        })
    }
    /// Missing field = leave alone; explicit empty/null = clear immediately.
    /// Unchanged text is not a refresh. An expiry is implicit and needs no new replay entry.
    pub fn submit(&mut self, slot: usize, tick: u64, raw: &str) -> Option<DisplayEvent> {
        let text = clean_label(raw, THOUGHT_CHARS);
        let s = self.slots.get_mut(slot)?;
        if text.is_empty() {
            s.thought.take()?;
            return Some(DisplayEvent::Thought {
                slot: slot as u8,
                text,
                remaining: 0,
            });
        }
        if s.last_update
            .is_some_and(|last| tick < last.saturating_add(TEAM_MSG_COOLDOWN_TICKS))
            || s.thought
                .as_ref()
                .is_some_and(|(shown, end)| tick < *end && shown == &text)
        {
            return None;
        }
        s.last_update = Some(tick);
        s.thought = Some((text.clone(), tick.saturating_add(u64::from(THOUGHT_TTL))));
        Some(DisplayEvent::Thought {
            slot: slot as u8,
            text,
            remaining: THOUGHT_TTL,
        })
    }
    pub fn apply(&mut self, tick: u64, event: &DisplayEvent) {
        let Some(s) = self.slots.get_mut(event.slot()) else {
            return;
        };
        match event {
            DisplayEvent::Profile { info, .. } => s.profile = Some(info.clone()),
            DisplayEvent::Thought {
                text, remaining, ..
            } => {
                s.thought = (*remaining > 0 && !text.is_empty())
                    .then(|| (text.clone(), tick.saturating_add(u64::from(*remaining))));
            }
        }
    }
    pub fn snapshot(&self, tick: u64) -> Vec<DisplayEvent> {
        let mut events = vec![];
        for (i, s) in self.slots.iter().enumerate() {
            let slot = i as u8;
            if let Some(info) = &s.profile {
                events.push(DisplayEvent::Profile {
                    slot,
                    info: info.clone(),
                });
            }
            if let Some((text, end)) = &s.thought {
                if tick < *end {
                    events.push(DisplayEvent::Thought {
                        slot,
                        text: text.clone(),
                        remaining: (*end - tick).min(u64::from(THOUGHT_TTL)) as u8,
                    });
                }
            }
        }
        events
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn t13_caption_limits_no_implicit_refresh_and_round_reset() {
        let mut b = DisplayBoard::default();
        let info = BotProfile::new("sample", "a", "v1", "#123456");
        b.register(0, info.clone()).unwrap();
        b.submit(0, 1, "一二三四五六七🍎九").unwrap();
        assert_eq!(b.thought(0, 1), Some("一二三四五六七🍎"));
        assert!(b.submit(0, 5, "other").is_none());
        assert!(b.submit(0, 6, "一二三四五六七🍎").is_none());
        assert!(b.thought(0, 50).is_some());
        assert!(b.thought(0, 51).is_none());
        assert!(b.submit(0, 51, "new").is_some());
        assert!(b.submit(0, 52, "").is_some());
        assert!(b.thought(0, 52).is_none());
        assert!(b.submit(0, 53, "too soon").is_none());
        b.submit(0, 56, "changed").unwrap();
        b.clear_round();
        assert_eq!(b.profile(0), Some(&info));
        assert!(b.thought(0, 56).is_none());
    }
}
