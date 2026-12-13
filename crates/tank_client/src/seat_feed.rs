//! What the audience sees of each seat besides the battle itself: bot profile lines,
//! team messages (on the seat's card and in a corner log), overhead thoughts and live keys.
//!
//! Everything here is presentation only. The online room passes in exactly what the
//! server chose to send this client (teammates' messages to a player, everything to a
//! formal spectator), and a replay passes in what was recorded, so this module never
//! widens who sees what. Live keys are only filled in for spectators and replays.

use tank_core::{BotProfile, DisplayBoard, DisplayEvent, RenderSnapshot, ReplayActionKind, TankInput, TtrepReplay};

use crate::assets::Team;
use crate::painter::{Affine2d, Painter, Rgba, TextAlign, TextBaseline, TextStyle, Viewport};
use crate::render::layout::CssRect;
use crate::render::side_panels::SeatExtra;
use crate::render::{arena_origin, arena_stage_view, RenderOptions};

/// A team message stays on its seat's card for 4 s.
pub const SAY_SHOW_TICKS: u64 = 100;
/// The corner log keeps a message for 10 s, fading over the last 2 s.
pub const CHAT_SHOW_TICKS: u64 = 250;
const CHAT_FADE_TICKS: u64 = 50;
/// The corner log shows at most this many lines.
pub const CHAT_MAX_LINES: usize = 4;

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

/// One line of the corner log.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChatLine {
    pub slot: u8,
    pub text: String,
    /// 255 when fresh, falling to 0 as the line expires.
    pub alpha: u8,
}

/// The newest messages still worth showing, oldest first. Only the last few in the
/// window are kept while scanning, so nothing else's text is copied.
pub fn recent_chat<'a>(messages: impl IntoIterator<Item = Said<'a>>, now_tick: u64) -> Vec<ChatLine> {
    let mut kept: std::collections::VecDeque<Said<'a>> = std::collections::VecDeque::with_capacity(CHAT_MAX_LINES + 1);
    for m in messages {
        if m.tick <= now_tick && now_tick - m.tick < CHAT_SHOW_TICKS {
            if kept.len() == CHAT_MAX_LINES {
                kept.pop_front();
            }
            kept.push_back(m);
        }
    }
    kept.into_iter()
        .map(|m| {
            let left = CHAT_SHOW_TICKS - (now_tick - m.tick);
            let alpha = if left >= CHAT_FADE_TICKS { 255 } else { (255 * left / CHAT_FADE_TICKS) as u8 };
            ChatLine { slot: m.slot, text: m.text.to_owned(), alpha }
        })
        .collect()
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

/// Font size and line height of the corner log for this maze.
fn chat_metrics(maze: CssRect) -> (usize, f32, f32, f32) {
    // A phone-sized maze keeps only the two newest lines so the log covers less of the battle.
    let keep = if maze.h < 500.0 { 2 } else { CHAT_MAX_LINES };
    let font = (maze.h * 0.026).clamp(10.0, 15.0);
    (keep, font, font * 1.55, font * 0.6)
}

/// Where the corner log is drawn with `lines` message rows (plus a header row when the
/// spectator follows one team), or `None` when nothing is shown.
pub fn team_chat_rect(snapshot: &RenderSnapshot, viewport: Viewport, lines: usize, header: bool) -> Option<CssRect> {
    if (lines == 0 && !header) || snapshot.tanks().is_empty() {
        return None;
    }
    let maze = maze_css_rect(snapshot, viewport);
    let (keep, _, line_h, pad) = chat_metrics(maze);
    let rows = lines.min(keep) + usize::from(header);
    let w = (maze.w * 0.42).clamp(150.0, 400.0).min(maze.w - 12.0);
    let h = line_h * rows as f32 + pad;
    Some(CssRect::new(maze.x + 8.0, maze.bottom() - 8.0 - h, w, h))
}

/// Team messages as a small log in the maze's bottom-left corner. It only appears
/// while there are fresh lines, and turns faint when a live tank is under it so the
/// battle stays readable. `header`, when given, is a first row saying whose messages
/// a spectator is following; the log then stays up even with no fresh lines.
pub fn draw_team_chat(
    painter: &mut dyn Painter,
    viewport: Viewport,
    snapshot: &RenderSnapshot,
    options: &RenderOptions<'_>,
    lines: &[ChatLine],
    header: Option<&str>,
) -> Option<CssRect> {
    let panel = team_chat_rect(snapshot, viewport, lines.len(), header.is_some())?;
    let maze = maze_css_rect(snapshot, viewport);
    let (keep, font, line_h, pad) = chat_metrics(maze);
    let lines = &lines[lines.len().saturating_sub(keep)..];
    let (x, y, w, h) = (panel.x, panel.y, panel.w, panel.h);

    let xf = css_xf(snapshot, viewport);
    let origin = arena_origin(snapshot);
    let near = snapshot.tanks().iter().filter(|t| t.alive).any(|t| {
        let (cx, cy) = xf.apply((t.pose.position.x + origin.x) as f32, (t.pose.position.y + origin.y) as f32);
        cx > panel.x - 24.0 && cx < panel.right() + 24.0 && cy > panel.y - 24.0 && cy < panel.bottom() + 24.0
    });
    let dim = if near { 0.35 } else { 1.0 };

    let dpr = viewport.dpr;
    painter.save();
    painter.set_transform(Affine2d::scale(dpr, dpr));
    let newest = if header.is_some() { 1.0 } else { f32::from(lines.iter().map(|l| l.alpha).max().unwrap_or(0)) / 255.0 };
    painter.fill_rounded_rect(x, y, w, h, 6.0, Rgba::rgb(0xFFFFFF).with_alpha((170.0 * newest * dim) as u8));
    let count = snapshot.tanks().len();
    let first = usize::from(header.is_some());
    if let Some(title) = header {
        let baseline = y + pad * 0.5 + line_h - line_h * 0.32;
        let shown = fit(painter, title, w - 2.0 * pad, font);
        painter.draw_text(&shown, x + pad, baseline, style(font, false, Rgba::rgb(0x5A6270).with_alpha((255.0 * dim) as u8)));
    }
    for (i, line) in lines.iter().enumerate() {
        let a = f32::from(line.alpha) / 255.0 * dim;
        let slot = usize::from(line.slot);
        let laika = slot == 1 && count == 2 && options.laika_1v1_appearance;
        let accent = if slot < count { Team::player_for_snapshot(slot, snapshot, laika).rgb_pair().1 } else { 0x666666 };
        let baseline = y + pad * 0.5 + line_h * ((i + first) as f32 + 1.0) - line_h * 0.32;
        let name = format!("{}：", options.resolve_name_cow(slot, count));
        let tx = x + pad;
        painter.fill_circle(tx + font * 0.3, baseline - font * 0.33, font * 0.28, Rgba::rgb(accent).with_alpha((255.0 * a) as u8));
        let nx = tx + font * 0.85;
        let name_w = painter.measure_text(&name, font, true).min(w * 0.4);
        painter.draw_text(&name, nx, baseline, style(font, true, Rgba::rgb(accent).with_alpha((255.0 * a) as u8)));
        let rest = (x + w - pad) - (nx + name_w);
        let shown = fit(painter, &line.text, rest, font);
        painter.draw_text(&shown, nx + name_w, baseline, style(font, false, Rgba::rgb(0x2B2F36).with_alpha((255.0 * a) as u8)));
    }
    painter.restore();
    Some(panel)
}

/// The spectator's chat filter after one press: all → each team in turn → all.
pub fn next_team_filter(teams: &[u8], current: Option<u8>) -> Option<u8> {
    match current.and_then(|t| teams.iter().position(|&x| x == t)) {
        None => teams.first().copied(),
        Some(i) => teams.get(i + 1).copied(),
    }
}

fn style(size: f32, bold: bool, color: Rgba) -> TextStyle {
    TextStyle { size_px: size, weight_bold: bold, color, align: TextAlign::Left, baseline: TextBaseline::Alphabetic }
}

fn fit(painter: &mut dyn Painter, s: &str, max_w: f32, size: f32) -> String {
    if max_w <= 0.0 {
        return String::new();
    }
    if painter.measure_text(s, size, false) <= max_w {
        return s.to_owned();
    }
    let mut out = String::new();
    for ch in s.chars() {
        out.push(ch);
        out.push('…');
        let fits = painter.measure_text(&out, size, false) <= max_w;
        out.pop();
        if !fits {
            out.pop();
            break;
        }
    }
    out.push('…');
    out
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
        let x = seat_extras(2, &board, msgs, 125, &keys);
        assert_eq!(x[0].say.as_deref(), Some("新的"));
        assert_eq!(x[1].say, None, "a message older than 4 s leaves the card");
        assert_eq!(x[1].byline.as_deref(), Some("作者 小明 · v2"));
        assert!(x[0].keys.is_some_and(|k| k.fire));
        assert_eq!(x[1].keys, None, "no keys unless the caller may show them");
    }

    #[test]
    fn corner_log_keeps_four_newest_and_fades_out() {
        let msgs: Vec<_> = (0..6).map(|i| said(100 + i * 10, (i % 3) as u8, "x")).collect();
        let lines = recent_chat(msgs.iter().copied(), 160);
        assert_eq!(lines.len(), CHAT_MAX_LINES);
        assert!(lines.iter().all(|l| l.alpha == 255));
        let fading = recent_chat([said(0, 0, "x")], CHAT_SHOW_TICKS - 10);
        assert!(fading[0].alpha < 255 && fading[0].alpha > 0);
        assert!(recent_chat([said(0, 0, "x")], CHAT_SHOW_TICKS).is_empty());
        assert!(recent_chat([said(50, 0, "x")], 40).is_empty(), "nothing from the future after a seek");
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
