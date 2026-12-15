//! What the audience sees of each seat besides the battle itself: bot profile lines,
//! team messages (in the team's chat box or on the seat's card), overhead thoughts and
//! live keys.
//!
//! Everything here is presentation only. The online room passes in exactly what the
//! server chose to send this client (teammates' messages to a player, everything to a
//! formal spectator), and a replay passes in what was recorded, so this module never
//! widens who sees what. Live keys are only filled in for spectators and replays.

use tank_core::{BotProfile, DisplayBoard, DisplayEvent, RenderSnapshot, ReplayActionKind, TankInput, TtrepReplay};

use crate::painter::{Affine2d, Viewport};
use crate::render::layout::CssRect;
use crate::render::side_panels::SeatExtra;
use crate::render::{arena_origin, arena_stage_view};

/// A team message stays on its seat's card for 8 s (or until the seat says the next
/// one). Teams with a chat box in their column show it there instead.
pub const SAY_SHOW_TICKS: u64 = 200;

/// One team message: the tick it was said on, the seat that said it, and the text.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Said<'a> {
    pub tick: u64,
    pub slot: u8,
    pub text: &'a str,
}

/// "作者 小明 · v2", or the bot's own name when the author is unknown.
pub fn byline(profile: &BotProfile) -> Option<String> {
    let author = profile.author.trim();
    let version = profile.version.trim();
    let mut out = if author.is_empty() {
        profile.name.trim().to_owned()
    } else {
        format!("作者 {author}")
    };
    if !version.is_empty() {
        if !out.is_empty() {
            out.push_str(" · ");
        }
        out.push_str(version);
    }
    (!out.is_empty()).then_some(out)
}

/// Builds the per-seat card extras. `messages` must be in the order they were said.
pub fn seat_extras<'a>(
    count: usize,
    board: &DisplayBoard,
    messages: impl IntoIterator<Item = Said<'a>>,
    now_tick: u64,
    keys: &[TankInput],
) -> Vec<SeatExtra> {
    let mut out: Vec<SeatExtra> = (0..count)
        .map(|slot| SeatExtra {
            byline: board.profile(slot).and_then(byline),
            say: None,
            keys: keys.get(slot).copied(),
        })
        .collect();
    for m in messages {
        if m.tick <= now_tick && now_tick - m.tick < SAY_SHOW_TICKS {
            if let Some(seat) = out.get_mut(usize::from(m.slot)) {
                seat.say = Some(m.text.to_owned());
            }
        }
    }
    out
}

/// A replay's team messages and display changes, pulled out once so a frame does not
/// have to walk every recorded action (mouse aims alone are one per seat per tick).
#[derive(Debug, Default)]
pub struct ReplayFeed {
    /// The load this cache was built from. A replay's address or size says nothing about
    /// its content: a second replay of the same shape can land where the first one was.
    load: Option<u64>,
    displays: Vec<(u32, DisplayEvent)>,
    /// `displays` is in tick order, so playing forward only has to apply the new ones.
    displays_sorted: bool,
    said: Vec<(u64, u8, String)>,
    board_tick: Option<u32>,
    board: DisplayBoard,
}

impl ReplayFeed {
    /// Brings the cache up to `tick` of `replay`. `load` names this load of the replay
    /// (see `ReplayPlayer::load_id`); a new one rebuilds everything.
    pub fn sync(&mut self, replay: &TtrepReplay, load: u64, tick: u32) {
        if self.load != Some(load) {
            self.load = Some(load);
            self.displays.clear();
            self.said.clear();
            self.board_tick = None;
            let end = replay.total_ticks;
            for action in &replay.tick_actions {
                match &action.kind {
                    ReplayActionKind::Display(ev) if action.tick <= end => self.displays.push((action.tick, ev.clone())),
                    ReplayActionKind::TeamSay { slot, text } if action.tick <= end => {
                        self.said.push((u64::from(action.tick), *slot, text.clone()));
                    }
                    _ => {}
                }
            }
            self.displays_sorted = self.displays.windows(2).all(|w| w[0].0 <= w[1].0);
        }
        // Same rule as `TtrepReplay::display_at`, so a backward seek shows the same as playing.
        let tick = tick.min(replay.total_ticks);
        match self.board_tick {
            Some(at) if at == tick => {}
            Some(at) if at < tick && self.displays_sorted => {
                let from = self.displays.partition_point(|(t, _)| *t <= at);
                for (t, ev) in &self.displays[from..] {
                    if *t > tick {
                        break;
                    }
                    self.board.apply(u64::from(*t), ev);
                }
                self.board_tick = Some(tick);
            }
            _ => {
                let mut board = DisplayBoard::default();
                for (t, ev) in &self.displays {
                    if *t <= tick {
                        board.apply(u64::from(*t), ev);
                    }
                }
                self.board = board;
                self.board_tick = Some(tick);
            }
        }
    }

    pub fn board(&self) -> &DisplayBoard {
        &self.board
    }

    pub fn said(&self) -> impl Iterator<Item = Said<'_>> + Clone {
        self.said.iter().map(|(tick, slot, text)| Said { tick: *tick, slot: *slot, text })
    }
}

/// Maze ink bounds in viewport CSS pixels.
pub fn maze_css_rect(snapshot: &RenderSnapshot, viewport: Viewport) -> CssRect {
    let origin = arena_origin(snapshot);
    let (w, h, border) = crate::render::layout::maze_footprint(snapshot);
    let xf = css_xf(snapshot, viewport);
    let (x0, y0) = xf.apply(origin.x as f32 - border, origin.y as f32 - border);
    let (x1, y1) = xf.apply(origin.x as f32 - border + w, origin.y as f32 - border + h);
    CssRect::new(x0, y0, x1 - x0, y1 - y0)
}

/// Centres of the live tanks in viewport CSS pixels, for overlays that make way for them.
pub fn live_tank_css(snapshot: &RenderSnapshot, viewport: Viewport) -> Vec<(f32, f32)> {
    let xf = css_xf(snapshot, viewport);
    let origin = arena_origin(snapshot);
    snapshot
        .tanks()
        .iter()
        .filter(|t| t.alive)
        .map(|t| xf.apply((t.pose.position.x + origin.x) as f32, (t.pose.position.y + origin.y) as f32))
        .collect()
}

fn css_xf(snapshot: &RenderSnapshot, viewport: Viewport) -> Affine2d {
    let origin = arena_origin(snapshot);
    let inv = 1.0 / viewport.dpr.max(0.01);
    arena_stage_view(snapshot, origin, viewport)
        .post_concat(viewport.stage_to_backing())
        .post_concat(Affine2d::scale(inv, inv))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn said(tick: u64, slot: u8, text: &str) -> Said<'_> {
        Said { tick, slot, text }
    }

    #[test]
    fn card_keeps_only_the_latest_fresh_message_and_profile_line() {
        let mut board = DisplayBoard::default();
        board.register(1, BotProfile { name: "Foo".into(), author: "小明".into(), version: "v2".into(), color: String::new() });
        let msgs = [said(10, 0, "旧的"), said(60, 0, "新的"), said(20, 1, "太早")];
        let keys = [TankInput { fire: true, ..TankInput::default() }];
        let x = seat_extras(2, &board, msgs, 230, &keys);
        assert_eq!(x[0].say.as_deref(), Some("新的"));
        assert_eq!(x[1].say, None, "a message older than 8 s leaves the card");
        assert_eq!(x[1].byline.as_deref(), Some("作者 小明 · v2"));
        assert!(x[0].keys.is_some_and(|k| k.fire));
        assert_eq!(x[1].keys, None, "no keys unless the caller may show them");
    }

    fn replay_with(text: &str, thoughts: &[(u32, &str)]) -> TtrepReplay {
        use tank_core::ReplayTickAction;
        let mut tick_actions = vec![ReplayTickAction { tick: 5, kind: ReplayActionKind::TeamSay { slot: 0, text: text.into() } }];
        for (tick, t) in thoughts {
            tick_actions.push(ReplayTickAction {
                tick: *tick,
                kind: ReplayActionKind::Display(DisplayEvent::Thought { slot: 1, text: (*t).into(), remaining: 200 }),
            });
        }
        TtrepReplay {
            seed: 1,
            tank_count: 2,
            fixed_maze: None,
            max_bullets: 5,
            use_smooth_collision: false,
            crate_max: 0,
            crate_interval_mult: 1.0,
            names: vec!["A".into(), "B".into()],
            total_ticks: 100,
            inputs: vec![0; 200],
            initial_state: None,
            tick_actions,
            portraits: Vec::new(),
            round: None,
        }
    }

    #[test]
    fn a_second_replay_of_the_same_shape_is_not_mixed_up_with_the_first() {
        let mut feed = ReplayFeed::default();
        let first = Box::new(replay_with("第一份", &[(3, "一")]));
        feed.sync(&first, 1, 50);
        assert_eq!(feed.said().next().map(|s| s.text), Some("第一份"));
        drop(first);
        // Same size, same length, quite possibly the same address: only the load tells them apart.
        let second = Box::new(replay_with("第二份", &[(3, "二")]));
        feed.sync(&second, 2, 50);
        assert_eq!(feed.said().next().map(|s| s.text), Some("第二份"));
        assert_eq!(feed.board().thought(1, 50), Some("二"));
    }

    #[test]
    fn playing_forward_matches_a_fresh_build_at_every_tick() {
        let thoughts = [(3, "a"), (10, "b"), (10, "c"), (40, "d"), (99, "e"), (150, "too late")];
        let replay = replay_with("x", &thoughts);
        let mut playing = ReplayFeed::default();
        for tick in (0..=110).chain([20, 0, 120]) {
            playing.sync(&replay, 7, tick);
            let fresh = replay.display_at(tick);
            for slot in 0..2 {
                for at in [u64::from(tick), u64::from(tick) + 150] {
                    assert_eq!(playing.board().thought(slot, at), fresh.thought(slot, at), "tick {tick}");
                }
            }
        }
        // Out-of-order actions (old hand-made files) still follow `display_at`.
        let mut shuffled = replay_with("x", &[(40, "late"), (3, "early")]);
        shuffled.tick_actions.swap(1, 2);
        let mut feed = ReplayFeed::default();
        for tick in [2, 3, 39, 40, 60] {
            feed.sync(&shuffled, 8, tick);
            assert_eq!(feed.board().thought(1, u64::from(tick)), shuffled.display_at(tick).thought(1, u64::from(tick)));
        }
    }

    #[test]
    fn byline_falls_back_to_the_bot_name() {
        let p = BotProfile { name: "Laika+".into(), author: " ".into(), version: String::new(), color: String::new() };
        assert_eq!(byline(&p).as_deref(), Some("Laika+"));
        assert_eq!(byline(&BotProfile::default()), None);
    }
}
