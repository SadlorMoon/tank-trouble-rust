//! Battle screen layout (user 12-15 sketch): a column on the left and on the right,
//! each split into four cells of the same size, eight in all, whatever the player
//! count. Every player keeps one fixed cell; cells nobody sits in are drawn as empty
//! light grey places. The maze is fitted into the space between the columns. There
//! is no permanent strip above or below the battle; the maze may use the full height.
//!
//! The simulation never changes. Only the presentation transform of the maze moves.

use tank_core::{Point, RenderSnapshot};

use crate::painter::{Affine2d, Viewport};

/// Cells per column. Always four, so all eight cells keep one size.
pub const CARDS_PER_SIDE: usize = 4;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CssRect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl CssRect {
    pub const fn new(x: f32, y: f32, w: f32, h: f32) -> Self {
        Self { x, y, w, h }
    }
    pub fn right(self) -> f32 {
        self.x + self.w
    }
    pub fn bottom(self) -> f32 {
        self.y + self.h
    }
    pub fn contains(self, x: f32, y: f32) -> bool {
        x >= self.x && x <= self.right() && y >= self.y && y <= self.bottom()
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SeatCard {
    pub slot: usize,
    pub rect: CssRect,
    pub right_side: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct SideLayout {
    /// Small landscape screens (phones): fewer details per card.
    pub compact: bool,
    pub left: CssRect,
    pub right: CssRect,
    /// Slim row at the top of each column (round info on the left, menu on the right).
    pub left_header: CssRect,
    pub right_header: CssRect,
    /// Space between the columns that the maze is fitted into.
    pub arena: CssRect,
    pub cards: Vec<SeatCard>,
    /// Cells nobody sits in (same size as the cards).
    pub empty: Vec<CssRect>,
}

/// A team's chat log drawn over the empty cells of its own column.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TeamChatBox {
    pub team: u8,
    pub right_side: bool,
    pub rect: CssRect,
}

impl SideLayout {
    pub fn card(&self, slot: usize) -> Option<&SeatCard> {
        self.cards.iter().find(|c| c.slot == slot)
    }

    /// One box per column that holds a single team and has cells nobody sits in: the
    /// box covers all of that column's empty cells, so it grows with the free space
    /// (two cells in 2v2, one in 3v3, none in 4v4 or free-for-all).
    pub fn team_chat_boxes(&self, snapshot: &RenderSnapshot) -> Vec<TeamChatBox> {
        let mut out = Vec::new();
        for (right_side, column) in [(false, self.left), (true, self.right)] {
            let mut teams = self.cards.iter().filter(|c| c.right_side == right_side).map(|c| snapshot.tanks().get(c.slot).and_then(|t| snapshot.team_of(t.id)));
            let Some(Some(team)) = teams.next() else { continue };
            if teams.any(|t| t != Some(team)) {
                continue;
            }
            let cells: Vec<CssRect> = self.empty.iter().copied().filter(|r| r.x >= column.x - 0.5 && r.right() <= column.right() + 0.5).collect();
            let (Some(first), Some(last)) = (cells.first(), cells.last()) else { continue };
            let rect = CssRect::new(first.x, first.y, first.w, last.bottom() - first.y);
            out.push(TeamChatBox { team, right_side, rect });
        }
        out
    }
}

/// Seats in the order they appear: teammates stay together and, where the team sizes
/// allow it, on the same side. Free-for-all keeps slot order.
fn split_sides(snapshot: &RenderSnapshot) -> (Vec<usize>, Vec<usize>) {
    let tanks = snapshot.tanks();
    let n = tanks.len();
    let mut order: Vec<usize> = (0..n).collect();
    let team = |i: usize| snapshot.team_of(tanks[i].id);
    let has_teams = order.iter().any(|&i| team(i).is_some());
    if has_teams {
        order.sort_by_key(|&i| (team(i).map_or(u16::MAX, u16::from), i));
    }
    let target = n.div_ceil(2);
    if has_teams {
        let mut left = Vec::new();
        let mut idx = 0;
        while idx < n {
            let t = team(order[idx]);
            let block_end = (idx..n).find(|&j| team(order[j]) != t).unwrap_or(n);
            if left.len() + (block_end - idx) > target {
                break;
            }
            left.extend_from_slice(&order[idx..block_end]);
            idx = block_end;
        }
        let right: Vec<usize> = order[left.len()..].to_vec();
        if !left.is_empty() && left.len().max(right.len()) <= CARDS_PER_SIDE {
            return (left, right);
        }
    }
    let right = order.split_off(target);
    (order, right)
}

/// `None` when the screen is too narrow for two columns; the caller then keeps the
/// classic letterboxed stage.
pub fn side_layout(viewport: Viewport, snapshot: &RenderSnapshot) -> Option<SideLayout> {
    if !viewport.side_panels || snapshot.tanks().is_empty() {
        return None;
    }
    let w = viewport.css_width;
    let h = viewport.css_height;
    // Portrait screens would squeeze the maze between two columns; keep the classic stage.
    if w < h {
        return None;
    }
    let compact = h < 560.0 || w < 900.0;
    let margin = if compact { 4.0 } else { 10.0 };
    let gap = if compact { 4.0 } else { 8.0 };
    // Narrow columns for upright (portrait-shaped) pictures, so the maze gets the width.
    let panel_w = if compact {
        (w * 0.105).clamp(72.0, 118.0)
    } else {
        (h * 0.135).clamp(124.0, 200.0).min(w * 0.12)
    };
    let mut panel_w = panel_w;
    let mut arena_w = w - 2.0 * (margin + panel_w + gap);
    if arena_w < 200.0 || h < 200.0 {
        return None;
    }
    // Width the maze cannot use (it is height-bound) goes to the cards instead of empty
    // bands beside the maze. The maze keeps its size.
    let (fw, fh, _) = maze_footprint(snapshot);
    let maze_w = (h - 2.0 * margin) * fw / fh.max(1.0);
    let spare = ((arena_w - maze_w) * 0.5).floor();
    if spare > 1.0 {
        let max_panel = if compact { w * 0.17 } else { (w * 0.16).min(h * 0.22) };
        let grow = spare.min((max_panel - panel_w).max(0.0));
        panel_w += grow;
        arena_w -= 2.0 * grow;
    }
    // Tall enough for two lines a 1080p recording can read (round, team totals).
    let header_h = if compact { 30.0 } else { (h * 0.055).clamp(28.0, 72.0) };
    let col_h = h - 2.0 * margin;
    let left = CssRect::new(margin, margin, panel_w, col_h);
    let right = CssRect::new(w - margin - panel_w, margin, panel_w, col_h);
    let arena = CssRect::new(margin + panel_w + gap, margin, arena_w, col_h);

    let (left_slots, right_slots) = split_sides(snapshot);
    let rows = CARDS_PER_SIDE;
    let cards_top = margin + header_h + gap;
    let mut cards_bottom = h - margin;
    // Touch controls over a column push the cells up, if all four still fit.
    for (cx, cy, r) in viewport.touch_controls.into_iter().flatten() {
        let over_column = cx - r < left.right() || cx + r > right.x;
        if over_column && cy > h * 0.35 {
            cards_bottom = cards_bottom.min(cy - r - gap);
        }
    }
    let min_card = if compact { 44.0 } else { 72.0 };
    if cards_bottom - cards_top < rows as f32 * (min_card + gap) {
        cards_bottom = h - margin;
    }
    let avail = (cards_bottom - cards_top).max(40.0);
    let card_h = ((avail - gap * (rows - 1) as f32) / rows as f32).floor();

    let mut cards = Vec::with_capacity(left_slots.len() + right_slots.len());
    let mut empty = Vec::with_capacity(2 * rows - left_slots.len().min(rows) - right_slots.len().min(rows));
    for (side, slots, x) in [(false, &left_slots, left.x), (true, &right_slots, right.x)] {
        for row in 0..rows {
            let rect = CssRect::new(x, cards_top + row as f32 * (card_h + gap), panel_w, card_h);
            match slots.get(row) {
                Some(&slot) => cards.push(SeatCard { slot, rect, right_side: side }),
                None => empty.push(rect),
            }
        }
    }
    Some(SideLayout {
        compact,
        left,
        right,
        left_header: CssRect::new(left.x, left.y, panel_w, header_h),
        right_header: CssRect::new(right.x, right.y, panel_w, header_h),
        arena,
        cards,
        empty,
    })
}

/// Maze footprint in local units: drawn width, drawn height, border.
pub(crate) fn maze_footprint(snapshot: &RenderSnapshot) -> (f32, f32, f32) {
    let (cols, rows) = snapshot.dimensions();
    let cell = snapshot.scale();
    let border = (cell / 16.0).floor() as f32 + 1.0;
    (
        (f64::from(cols) * cell).floor() as f32 + 2.0 * border,
        (f64::from(rows) * cell).floor() as f32 + 2.0 * border,
        border,
    )
}

/// Local (origin-including) coordinates to backing pixels, fitted into `layout.arena`.
pub fn fitted_arena_backing(
    snapshot: &RenderSnapshot,
    origin: Point,
    viewport: Viewport,
    layout: &SideLayout,
) -> Affine2d {
    let (w, h, border) = maze_footprint(snapshot);
    let dpr = viewport.dpr;
    let (rx, ry, rw, rh) = (
        layout.arena.x * dpr,
        layout.arena.y * dpr,
        layout.arena.w * dpr,
        layout.arena.h * dpr,
    );
    let k = (rw / w.max(1.0)).min(rh / h.max(1.0)).max(0.01);
    let tx = (rx + (rw - w * k) * 0.5).floor();
    let ty = (ry + (rh - h * k) * 0.5).floor();
    Affine2d::scale(k, k).post_translate(
        tx - (origin.x as f32 - border) * k,
        ty - (origin.y as f32 - border) * k,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::render::{arena_origin, arena_stage_view};
    use tank_core::{Battle, BattleSettings};

    fn battle(count: usize, teams: Option<&[u8]>) -> RenderSnapshot {
        let mut b = Battle::new_random_round(count, BattleSettings::default(), None, 2026).unwrap();
        if let Some(t) = teams {
            b.set_custom_teams(t).unwrap();
        }
        b.snapshot()
    }

    #[test]
    fn eight_players_get_four_fixed_cards_per_side_clear_of_the_maze() {
        for (w, h) in [(1920.0, 1080.0), (1366.0, 768.0), (844.0, 390.0), (1280.0, 590.0)] {
            for dpr in [1.0, 2.0] {
                let vp = Viewport::compute(w, h, dpr, dpr);
                let snap = battle(8, None);
                let l = side_layout(vp, &snap).expect("landscape screens use player columns");
                assert_eq!(l.cards.len(), 8);
                assert_eq!(l.cards.iter().filter(|c| c.right_side).count(), 4);
                let mut slots: Vec<usize> = l.cards.iter().map(|c| c.slot).collect();
                slots.sort_unstable();
                assert_eq!(slots, (0..8).collect::<Vec<_>>());
                for c in &l.cards {
                    let r = c.rect;
                    assert!(r.x >= 0.0 && r.right() <= w + 0.01 && r.y >= 0.0 && r.bottom() <= h + 0.01, "{w}x{h}");
                    assert!(r.right() <= l.arena.x || r.x >= l.arena.right(), "card overlaps maze {w}x{h}");
                }
                // The fitted maze stays inside its box.
                let origin = arena_origin(&snap);
                let (fw, fh, border) = maze_footprint(&snap);
                let xf = arena_stage_view(&snap, origin, vp).post_concat(vp.stage_to_backing());
                let (x0, y0) = xf.apply(origin.x as f32 - border, origin.y as f32 - border);
                let (x1, y1) = xf.apply(origin.x as f32 - border + fw, origin.y as f32 - border + fh);
                let a = l.arena;
                assert!(x0 / dpr >= a.x - 1.0 && x1 / dpr <= a.right() + 1.0, "{w}x{h}@{dpr}");
                assert!(y0 / dpr >= a.y - 1.0 && y1 / dpr <= a.bottom() + 1.0, "{w}x{h}@{dpr}");
            }
        }
    }

    #[test]
    fn teams_stay_together_and_classic_or_portrait_keep_the_stage() {
        let vp = Viewport::compute(1920.0, 1080.0, 1.0, 1.0);
        let snap = battle(8, Some(&[0, 1, 0, 1, 0, 1, 0, 1]));
        let l = side_layout(vp, &snap).unwrap();
        for c in &l.cards {
            let team = snap.team_of(snap.tanks()[c.slot].id).unwrap();
            assert_eq!(c.right_side, team == 1);
        }
        let snap4 = battle(8, Some(&[0, 0, 1, 1, 2, 2, 3, 3]));
        let l4 = side_layout(vp, &snap4).unwrap();
        for c in &l4.cards {
            let team = snap4.team_of(snap4.tanks()[c.slot].id).unwrap();
            assert_eq!(c.right_side, team >= 2);
        }
        assert!(side_layout(vp.classic(), &snap).is_none());
        assert!(side_layout(Viewport::compute(390.0, 844.0, 2.0, 2.0), &snap).is_none());
    }

    #[test]
    fn a_team_alone_in_its_column_gets_its_empty_cells_as_a_chat_box() {
        for (w, h) in [(1920.0, 1080.0), (844.0, 390.0)] {
            let vp = Viewport::compute(w, h, 1.0, 1.0);
            let snap = battle(4, Some(&[0, 0, 1, 1]));
            let l = side_layout(vp, &snap).unwrap();
            let boxes = l.team_chat_boxes(&snap);
            assert_eq!(boxes.len(), 2, "2v2: one box per side");
            for b in &boxes {
                assert_eq!(b.right_side, b.team == 1);
                let cells: Vec<_> = l.empty.iter().filter(|r| (r.x - b.rect.x).abs() < 0.5).collect();
                assert_eq!(cells.len(), 2);
                assert!((b.rect.y - cells[0].y).abs() < 0.01 && (b.rect.bottom() - cells[1].bottom()).abs() < 0.01, "covers both cells");
            }
            // 3v3: one cell each; 2v2v2: only the column holding one team.
            let l6 = side_layout(vp, &battle(6, Some(&[0, 0, 0, 1, 1, 1]))).unwrap();
            assert!(l6.team_chat_boxes(&battle(6, Some(&[0, 0, 0, 1, 1, 1]))).iter().all(|b| (b.rect.h - l6.empty[0].h).abs() < 0.01));
            let three = battle(6, Some(&[0, 0, 1, 1, 2, 2]));
            let l3 = side_layout(vp, &three).unwrap();
            let b3 = l3.team_chat_boxes(&three);
            assert_eq!(b3.len(), 1);
            assert_eq!((b3[0].team, b3[0].right_side), (0, false));
            // No box without teams or without empty cells.
            let ffa = battle(4, None);
            assert!(side_layout(vp, &ffa).unwrap().team_chat_boxes(&ffa).is_empty());
            let full = battle(8, Some(&[0, 1, 0, 1, 0, 1, 0, 1]));
            assert!(side_layout(vp, &full).unwrap().team_chat_boxes(&full).is_empty());
        }
    }

    #[test]
    fn narrow_upright_cards_leave_most_of_a_1080p_screen_to_the_maze() {
        let vp = Viewport::compute(1920.0, 1080.0, 1.0, 1.0);
        let mut b = Battle::new_random_round(8, BattleSettings::default(), Some(tank_core::MazeOptions::large_for(8)), 7).unwrap();
        b.set_custom_teams(&[0, 0, 1, 1, 2, 2, 3, 3]).unwrap();
        let l = side_layout(vp, &b.snapshot()).unwrap();
        assert!(l.arena.w >= 1560.0, "maze area {:?}", l.arena);
        for c in &l.cards {
            assert!(c.rect.w <= 180.0 && c.rect.h > c.rect.w * 1.4, "upright card {:?}", c.rect);
        }
        // A height-bound maze hands its spare width to the cards; the maze keeps its size.
        let duel = Battle::new_random_round(2, BattleSettings::default(), Some(tank_core::MazeOptions::large_for(2)), 7).unwrap().snapshot();
        let d = side_layout(vp, &duel).unwrap();
        let (fw, fh, _) = maze_footprint(&duel);
        let k = (d.arena.w / fw).min(d.arena.h / fh);
        assert!((d.arena.h / fh - k).abs() < 1e-3, "still height-bound");
        assert!(d.arena.w - fw * k < 4.0, "no empty bands beside the maze");
    }

    #[test]
    fn touch_controls_over_a_column_push_cells_up_only_when_all_four_still_fit() {
        // A tablet: all four cells fit above the controls, cards and empty cells alike.
        let mut vp = Viewport::compute(1280.0, 720.0, 2.0, 2.0);
        let snap = battle(2, None);
        let free = side_layout(vp, &snap).unwrap();
        vp.touch_controls = [Some((90.0, 600.0, 80.0)), Some((1190.0, 590.0, 70.0))];
        let l = side_layout(vp, &snap).unwrap();
        let cells: Vec<CssRect> = l.cards.iter().map(|c| c.rect).chain(l.empty.iter().copied()).collect();
        assert_eq!(cells.len(), 8);
        for r in &cells {
            assert!(r.bottom() <= 512.0 + 0.5, "cell {r:?} under the controls");
        }
        assert_eq!(l.arena, free.arena, "the maze does not move");
        // A small phone cannot fit four cells above the controls: keep the full column.
        let mut phone = Viewport::compute(800.0, 360.0, 3.0, 3.0);
        let full = side_layout(phone, &snap).unwrap();
        phone.touch_controls = [Some((60.0, 270.0, 70.0)), Some((740.0, 250.0, 60.0))];
        let pushed = side_layout(phone, &snap).unwrap();
        assert_eq!(pushed.cards, full.cards);
        assert_eq!(pushed.empty, full.empty);
    }

    #[test]
    fn eight_equal_cells_whatever_the_player_count() {
        for (w, h) in [(1920.0, 1080.0), (844.0, 390.0)] {
            let vp = Viewport::compute(w, h, 2.0, 2.0);
            for n in 2..=8 {
                let snap = battle(n, None);
                let l = side_layout(vp, &snap).unwrap();
                assert_eq!(l.cards.len(), n);
                assert_eq!(l.empty.len(), 8 - n);
                let first = l.cards[0].rect;
                for r in l.cards.iter().map(|c| c.rect).chain(l.empty.iter().copied()) {
                    assert_eq!((r.w, r.h), (first.w, first.h), "{n} players {w}x{h}");
                    assert!(r.y >= l.left_header.bottom(), "cells sit under the header row");
                }
                // Players fill each column from the top; the left column takes the extra one.
                let left: Vec<f32> = l.cards.iter().filter(|c| !c.right_side).map(|c| c.rect.y).collect();
                assert_eq!(left.len(), n.div_ceil(2));
                assert!(left.windows(2).all(|p| p[0] < p[1]));
                assert!((left[0] - (l.left_header.bottom() + if l.compact { 4.0 } else { 8.0 })).abs() < 0.01);
                // The four cells fill the column down to the bottom margin.
                let lowest = l.cards.iter().map(|c| c.rect.bottom()).chain(l.empty.iter().map(|r| r.bottom())).fold(0.0, f32::max);
                assert!(h - lowest <= if l.compact { 4.0 } else { 10.0 } + 4.0, "{lowest} of {h}");
            }
        }
    }
}
