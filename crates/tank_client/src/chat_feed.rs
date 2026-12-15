//! Team messages over the maze corners, drawn like the kill feed (user 12-15): one
//! corner per team, on the side of that team's cards, top corners first, then the
//! bottom ones (two teams: top left and top right; four: all four corners). In a
//! free-for-all each player's lines go to the top corner on the side of their card.
//!
//! The newest few lines of each corner stay on screen until newer ones push them out.
//! A line turns see-through while a tank, bullet or shot is under or near it, the way
//! the kill feed and the head tags do, so it never hides the fighting.
//!
//! Presentation only: the caller passes exactly the lines this viewer may see (the
//! server's choice online, the recording in a replay).

use tank_core::RenderSnapshot;

use crate::assets::Team;
use crate::painter::{Affine2d, Painter, Rgba, StrokeStyle, TextAlign, TextBaseline, TextStyle, Viewport};
use crate::render::layout::{CssRect, SideLayout};
use crate::render::side_panels::{ellipsize_text, wrap_after};
use crate::render::TRACK;
use crate::seat_feed::{maze_css_rect, Said};
use crate::spectator_hud::{darken_for_light_bg, resolve_tank_name, KILL_FEED_COVERED_ALPHA};

/// The newest line of a corner stays tinted in its team's colour for 3 s.
pub const CHAT_NEW_TICKS: u64 = 75;
/// Lines of text one message may take; a longer one ends in "…".
const MAX_TEXT_LINES: usize = 2;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Corner {
    TopLeft,
    TopRight,
    BottomLeft,
    BottomRight,
}

impl Corner {
    pub const ALL: [Corner; 4] = [Corner::TopLeft, Corner::TopRight, Corner::BottomLeft, Corner::BottomRight];

    fn index(self) -> usize {
        self as usize
    }

    pub fn right(self) -> bool {
        matches!(self, Corner::TopRight | Corner::BottomRight)
    }

    pub fn bottom(self) -> bool {
        matches!(self, Corner::BottomLeft | Corner::BottomRight)
    }

    fn side(right: bool) -> [Corner; 2] {
        if right {
            [Corner::TopRight, Corner::BottomRight]
        } else {
            [Corner::TopLeft, Corner::BottomLeft]
        }
    }
}

/// What the corners show this frame.
#[derive(Clone, Copy, Debug)]
pub struct ChatFeed<'a> {
    /// Lines this viewer may see, in the order they were said. Lines from after
    /// `now_tick` (a replay seeked back) are left out.
    pub said: &'a [Said<'a>],
    pub now_tick: u64,
    /// `Some(team)` for a seated player, who only ever receives their own team's
    /// lines; `None` for spectators and replays.
    pub only_team: Option<u8>,
    pub names: &'a [String],
    pub laika_1v1: bool,
}

/// The corner each seat's lines go to. Teams are taken in the order their first card
/// appears (left column top to bottom, then the right one) and each gets the first
/// free corner on its own side, top before bottom; a fifth team shares a corner on its
/// side. Without side columns, teams alternate left and right.
pub fn seat_corners(snapshot: &RenderSnapshot, layout: Option<&SideLayout>) -> Vec<Corner> {
    let tanks = snapshot.tanks();
    let n = tanks.len();
    let team = |s: usize| snapshot.team_of(tanks[s].id);
    let card = |s: usize| layout.and_then(|l| l.card(s));
    let top_of_side = |s: usize| if card(s).map_or(s % 2 == 1, |c| c.right_side) { Corner::TopRight } else { Corner::TopLeft };
    let mut out: Vec<Corner> = (0..n).map(top_of_side).collect();

    let mut ids: Vec<u8> = (0..n).filter_map(team).collect();
    ids.sort_unstable();
    ids.dedup();
    let mut order: Vec<(u8, bool, f32)> = ids
        .iter()
        .enumerate()
        .map(|(k, &t)| {
            let first = (0..n).filter(|&s| team(s) == Some(t)).filter_map(card).min_by(|a, b| a.rect.y.total_cmp(&b.rect.y));
            match first {
                Some(c) => (t, c.right_side, c.rect.y),
                None => (t, k % 2 == 1, k as f32),
            }
        })
        .collect();
    order.sort_by(|a, b| a.1.cmp(&b.1).then(a.2.total_cmp(&b.2)));

    let mut used = [0usize; 4];
    for (t, right, _) in order {
        let own = Corner::side(right);
        let corner = own
            .into_iter()
            .chain(Corner::side(!right))
            .find(|c| used[c.index()] == 0)
            .unwrap_or_else(|| if used[own[1].index()] < used[own[0].index()] { own[1] } else { own[0] });
        used[corner.index()] += 1;
        for (s, slot) in out.iter_mut().enumerate() {
            if team(s) == Some(t) {
                *slot = corner;
            }
        }
    }
    out
}

/// One message laid out as a card.
struct ChatCard {
    name: String,
    accent: u32,
    /// Text lines; the first follows the name (empty when the name stands alone).
    lines: Vec<String>,
    w: f32,
    h: f32,
    fresh: bool,
}

/// Draws every corner's newest lines over the maze. `avoid` holds the CSS points where
/// the fighting is (see [`crate::seat_feed::battle_points_css`]).
pub fn draw_chat_feed(
    painter: &mut dyn Painter,
    viewport: Viewport,
    snapshot: &RenderSnapshot,
    layout: Option<&SideLayout>,
    feed: &ChatFeed<'_>,
    avoid: &[(f32, f32)],
) {
    let n = snapshot.tanks().len();
    if n == 0 || feed.said.is_empty() {
        return;
    }
    let maze = maze_css_rect(snapshot, viewport);
    let corners = seat_corners(snapshot, layout);
    let team_of = |slot: usize| snapshot.tanks().get(slot).and_then(|t| snapshot.team_of(t.id));

    // The kill feed's look and size (about 26 px text at 1080p, never under 10.5 px).
    let ui = viewport.video_px(2.6, 0.95);
    let font = (10.0 * ui).max(10.5);
    let small = maze.h < 500.0;
    let per_corner = if small { 2 } else { 4 };
    let inset = (6.0 * ui).max(5.0);
    let pad_x = (7.0 * ui).max(6.0);
    let stripe = (4.0 * ui).max(3.0);
    let gap_name = font * 0.4;
    let line_h = font * 1.3;
    let pad_y = font * 0.3;
    let gap_y = (4.0 * ui).max(3.0);
    let max_w = (maze.w * 0.3).min(font * 22.0).max(font * 8.0);
    let text_w = max_w - 2.0 * pad_x - stripe;
    let max_stack = maze.h * 0.42;
    let margin = 20.0 * ui;

    painter.save();
    painter.set_transform(Affine2d::scale(viewport.dpr, viewport.dpr));
    painter.clip_rect(maze.x, maze.y, maze.w, maze.h);
    for corner in Corner::ALL {
        let mut picked: Vec<&Said<'_>> = feed
            .said
            .iter()
            .rev()
            .filter(|m| m.tick <= feed.now_tick)
            .filter(|m| corners.get(usize::from(m.slot)) == Some(&corner))
            .filter(|m| feed.only_team.is_none_or(|t| team_of(usize::from(m.slot)) == Some(t)))
            .take(per_corner)
            .collect();
        if picked.is_empty() {
            continue;
        }
        picked.reverse();
        let newest_tick = picked.last().map_or(0, |m| m.tick);
        let mut cards: Vec<ChatCard> = picked
            .iter()
            .map(|m| {
                let slot = usize::from(m.slot);
                let laika = feed.laika_1v1 && slot == 1 && n == 2;
                let accent = Team::player_for_snapshot(slot, snapshot, laika).rgb_pair().1;
                let name = ellipsize_text(painter, &resolve_tank_name(slot, n, feed.names, feed.laika_1v1), text_w * 0.5, font, true);
                let name_w = painter.measure_text(&name, font, true);
                let mut lines = wrap_after(painter, m.text, text_w - name_w - gap_name, text_w, font);
                let keep = MAX_TEXT_LINES + usize::from(lines.first().is_some_and(String::is_empty));
                if lines.len() > keep {
                    lines.truncate(keep);
                    let width = if keep == 1 { text_w - name_w - gap_name } else { text_w };
                    if let Some(last) = lines.last_mut() {
                        *last = ellipsize_text(painter, &format!("{last}…"), width, font, false);
                    }
                }
                let w = if lines.len() == 1 {
                    2.0 * pad_x + stripe + name_w + gap_name + painter.measure_text(&lines[0], font, false)
                } else {
                    max_w
                };
                let h = 2.0 * pad_y + line_h * lines.len() as f32;
                let fresh = m.tick == newest_tick && feed.now_tick.saturating_sub(m.tick) < CHAT_NEW_TICKS;
                ChatCard { name, accent, lines, w: w.min(max_w), h, fresh }
            })
            .collect();
        // Oldest lines give way when the stack would cover too much of the maze.
        while cards.len() > 1 && cards.iter().map(|c| c.h + gap_y).sum::<f32>() > max_stack {
            cards.remove(0);
        }
        let stack_h: f32 = cards.iter().map(|c| c.h + gap_y).sum::<f32>() - gap_y;
        let mut y = if corner.bottom() { maze.bottom() - inset - stack_h } else { maze.y + inset };
        for card in &cards {
            let x = if corner.right() { maze.right() - inset - card.w } else { maze.x + inset };
            let r = CssRect::new(x, y, card.w, card.h);
            let covered = avoid.iter().any(|&(px, py)| {
                px > r.x - margin && px < r.right() + margin && py > r.y - margin && py < r.bottom() + margin
            });
            draw_card(painter, r, card, if covered { KILL_FEED_COVERED_ALPHA } else { 1.0 }, ui, font, pad_x, pad_y, stripe, gap_name, line_h);
            y += card.h + gap_y;
        }
    }
    painter.restore();
    painter.set_transform(Affine2d::IDENTITY);
}

#[allow(clippy::too_many_arguments)]
fn draw_card(
    painter: &mut dyn Painter,
    r: CssRect,
    card: &ChatCard,
    alpha: f32,
    ui: f32,
    font: f32,
    pad_x: f32,
    pad_y: f32,
    stripe: f32,
    gap_name: f32,
    line_h: f32,
) {
    let a = |v: f32| (v * alpha).round().clamp(0.0, 255.0) as u8;
    let radius = 4.5 * ui;
    painter.fill_rounded_rect(r.x, r.y, r.w, r.h, radius, Rgba::rgba(0xF9FAFC, a(238.0)));
    if card.fresh {
        painter.fill_rounded_rect(r.x, r.y, r.w, r.h, radius, Rgba::rgba(card.accent, a(34.0)));
    }
    painter.stroke_rounded_rect(r.x, r.y, r.w, r.h, radius, Rgba::rgba(0xA9B2C0, a(220.0)), StrokeStyle::solid(1.5));
    painter.fill_rounded_rect(r.x + 1.5 * ui, r.y + 2.5 * ui, stripe, r.h - 5.0 * ui, 2.0 * ui, Rgba::rgba(card.accent, a(252.0)));

    let text_x = r.x + pad_x + stripe;
    let style = |bold: bool, color: u32| TextStyle {
        size_px: font,
        weight_bold: bold,
        color: Rgba::rgba(color, a(252.0)),
        align: TextAlign::Left,
        baseline: TextBaseline::Middle,
    };
    for (i, line) in card.lines.iter().enumerate() {
        let mid = r.y + pad_y + line_h * (i as f32 + 0.5);
        let mut x = text_x;
        if i == 0 {
            painter.draw_text(&card.name, x, mid, style(true, darken_for_light_bg(card.accent)));
            x += painter.measure_text(&card.name, font, true) + gap_name;
        }
        if !line.is_empty() {
            painter.draw_text(line, x, mid, style(false, TRACK));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::render::layout::side_layout;
    use crate::spectator_hud::tests::RecordingPainter;
    use tank_core::{Battle, BattleSettings};

    fn snap(n: usize, teams: Option<&[u8]>) -> RenderSnapshot {
        let mut b = Battle::new_random_round(n, BattleSettings::default(), None, 2026).unwrap();
        if let Some(t) = teams {
            b.set_custom_teams(t).unwrap();
        }
        b.snapshot()
    }

    #[test]
    fn each_team_gets_a_corner_on_the_side_of_its_cards_top_first() {
        use Corner::*;
        let vp = Viewport::compute(1920.0, 1080.0, 1.0, 1.0);
        let corners = |n: usize, teams: Option<&[u8]>| {
            let s = snap(n, teams);
            seat_corners(&s, side_layout(vp, &s).as_ref())
        };
        assert_eq!(corners(4, Some(&[0, 0, 1, 1])), [TopLeft, TopLeft, TopRight, TopRight]);
        // Four teams of two: the left column's two teams take its corners, the right's theirs.
        assert_eq!(
            corners(8, Some(&[0, 0, 1, 1, 2, 2, 3, 3])),
            [TopLeft, TopLeft, BottomLeft, BottomLeft, TopRight, TopRight, BottomRight, BottomRight]
        );
        // Free-for-all: everyone's lines go to the top corner on their card's side.
        let s = snap(5, None);
        let l = side_layout(vp, &s).unwrap();
        for (slot, c) in seat_corners(&s, Some(&l)).iter().enumerate() {
            assert_eq!(c.right(), l.card(slot).unwrap().right_side, "seat {slot}");
            assert!(!c.bottom());
        }
        // No side columns: teams alternate left and right, top corners first.
        let s = snap(6, Some(&[0, 0, 1, 1, 2, 2]));
        assert_eq!(seat_corners(&s, None), [TopLeft, TopLeft, TopRight, TopRight, BottomLeft, BottomLeft]);
    }

    #[test]
    fn lines_stay_in_their_corner_newest_last_and_turn_faint_over_the_fighting() {
        let vp = Viewport::compute(1920.0, 1080.0, 1.0, 1.0);
        let s = snap(4, Some(&[0, 0, 1, 1]));
        let layout = side_layout(vp, &s);
        let maze = maze_css_rect(&s, vp);
        let names: Vec<String> = ["红一", "红二", "蓝一", "蓝二"].map(String::from).to_vec();
        let long = "长".repeat(60);
        let said = [
            Said { tick: 5, slot: 0, text: "红队进攻" },
            Said { tick: 6, slot: 2, text: "蓝队防守" },
            Said { tick: 7, slot: 1, text: "我去左边" },
            Said { tick: 8, slot: 3, text: &long },
            Said { tick: 99, slot: 3, text: "以后才说" },
        ];
        let feed = |only_team| ChatFeed { said: &said, now_tick: 50, only_team, names: &names, laika_1v1: false };
        let draw = |feed: ChatFeed<'_>, avoid: &[(f32, f32)]| {
            let mut p = RecordingPainter::default();
            draw_chat_feed(&mut p, vp, &s, layout.as_ref(), &feed, avoid);
            p
        };
        let at = |p: &RecordingPainter, t: &str| p.text_at.iter().find(|x| x.0 == t).map(|x| (x.1, x.2));

        let p = draw(feed(None), &[]);
        let (rx, ry) = at(&p, "红队进攻").unwrap();
        let (bx, by) = at(&p, "蓝队防守").unwrap();
        let (_, r2y) = at(&p, "我去左边").unwrap();
        assert!(rx < maze.x + maze.w * 0.3 && ry < maze.y + maze.h * 0.2, "red: top left");
        assert!(bx > maze.x + maze.w * 0.6 && by < maze.y + maze.h * 0.2, "blue: top right");
        assert!(r2y > ry, "the newer line sits under the older one");
        assert!(at(&p, "以后才说").is_none(), "nothing said after now");
        let parts: Vec<&String> = p.texts.iter().filter(|t| t.contains('长')).collect();
        assert_eq!(parts.len(), 2, "a long line takes two lines: {parts:?}");
        assert!(parts[1].ends_with('…'));

        // A seated red player only ever gets red lines.
        let p = draw(feed(Some(0)), &[]);
        assert!(at(&p, "红队进攻").is_some() && at(&p, "蓝队防守").is_none());

        // Something under a card turns it faint; the other corner stays as it was.
        let cards = |p: &RecordingPainter| -> Vec<(f32, f32, f32, f32, u8)> {
            p.rounded_rects.iter().filter(|r| (r.4.r, r.4.g, r.4.b) == (0xF9, 0xFA, 0xFC)).map(|r| (r.0, r.1, r.2, r.3, r.4.a)).collect()
        };
        let clear = cards(&draw(feed(None), &[]));
        assert_eq!(clear.len(), 4);
        let (x, y, w, h, _) = clear[0];
        let shaded = cards(&draw(feed(None), &[(x + w / 2.0, y + h / 2.0)]));
        assert!(shaded[0].4 < clear[0].4 / 2, "the card over the fighting turns faint");
        assert_eq!(shaded[2].4, clear[2].4, "the other corner keeps its look");
    }
}
