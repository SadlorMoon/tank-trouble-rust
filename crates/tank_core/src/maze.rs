//! 矩形迷宫拓扑、加权寻路及方形线帽墙体碰撞。

use std::cmp::Reverse;
use std::collections::BinaryHeap;
use std::fmt;
use std::sync::Arc;

use crate::config::{scale_for_grid, MazeOptions};
use crate::math::{Aabb, Point, SegmentEntry};
use crate::rng::GameRng;

const CARDINAL_STEPS: [(i32, i32); 4] = [(0, -1), (1, 0), (0, 1), (-1, 0)];
const REACHABLE_DFS_STEPS: [(i32, i32); 4] = [(-1, 0), (1, 0), (0, -1), (0, 1)];
const DIAGONAL_STEPS: [(i32, i32); 4] = [(1, -1), (1, 1), (-1, 1), (-1, -1)];
const AS1_CARDINAL_STEPS: [(i32, i32); 4] = [(-1, 0), (1, 0), (0, -1), (0, 1)];
const AS1_DIAGONAL_STEPS: [(i32, i32); 4] = [(-1, 1), (1, 1), (-1, -1), (1, -1)];
const AS1_DIAGONAL_DISTANCE: f64 = 1_414_214.0 / 1_000_000.0;

/// 从左上角数起的零基网格坐标。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Cell {
    pub x: u32,
    pub y: u32,
}

impl Cell {
    pub const fn new(x: u32, y: u32) -> Self {
        Self { x, y }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MazeError {
    EmptyGrid,
    GridTooLarge,
    InvalidDimensions { width: u32, height: u32 },
    InvalidCell(Cell),
    InvalidPassage { from: Cell, to: Cell },
}

impl fmt::Display for MazeError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::EmptyGrid => write!(formatter, "迷宫宽度和高度都必须大于零"),
            Self::GridTooLarge => write!(formatter, "无法为该迷宫尺寸分配网格"),
            Self::InvalidDimensions { width, height } => write!(
                formatter,
                "自定义迷宫尺寸 {width}x{height} 必须在 {CUSTOM_MAP_MIN_DIM}..={CUSTOM_MAP_MAX_DIM} 范围内"
            ),
            Self::InvalidCell(cell) => write!(formatter, "网格坐标 {cell:?} 超出迷宫边界"),
            Self::InvalidPassage { from, to } => write!(
                formatter,
                "通道端点 {from:?} 和 {to:?} 必须位于网格内且正交相邻"
            ),
        }
    }
}

/// 自定义迷宫最小允许边长（格）。
pub const CUSTOM_MAP_MIN_DIM: u32 = 2;
/// 自定义迷宫最大允许边长（格）。
pub const CUSTOM_MAP_MAX_DIM: u32 = 32;

/// 纯 4399 物理下的自定义迷宫规格（零外部依赖，不包含任何特殊地形类型）。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CustomMapSpec {
    pub width: u32,
    pub height: u32,
    /// 相邻格子之间的开放通道列表（复用于 `Maze::from_passages`）。
    pub passages: Vec<(Cell, Cell)>,
    /// 可选固定出生格；为空或数量少于坦克数时，其余坦克按标准逻辑在有效格上随机出生。
    pub spawns: Vec<Cell>,
    /// 可选禁止刷新道具箱的格子；若场上存在其他可用格，刷箱器将跳过这些格子。
    pub no_crate_cells: Vec<Cell>,
}

impl CustomMapSpec {
    /// 校验尺寸、通道、出生点与禁箱格并构建确定性纯 4399 [`Maze`]。
    pub fn build_maze(&self) -> Result<Maze, MazeError> {
        if self.width == 0 || self.height == 0 {
            return Err(MazeError::EmptyGrid);
        }
        if self.width > CUSTOM_MAP_MAX_DIM || self.height > CUSTOM_MAP_MAX_DIM {
            return Err(MazeError::GridTooLarge);
        }
        if self.width < CUSTOM_MAP_MIN_DIM || self.height < CUSTOM_MAP_MIN_DIM {
            return Err(MazeError::InvalidDimensions {
                width: self.width,
                height: self.height,
            });
        }
        for &cell in self.spawns.iter().chain(self.no_crate_cells.iter()) {
            if cell.x >= self.width || cell.y >= self.height {
                return Err(MazeError::InvalidCell(cell));
            }
        }
        Maze::from_passages(self.width, self.height, &self.passages)
    }

    /// 解析标准 `map.json` 文本并校验迷宫拓扑：
    /// `{ "width": 8, "height": 6, "passages": [[x1,y1,x2,y2], ...], "spawns": [[x,y], ...], "no_crate_cells": [[x,y], ...] }`
    /// 会自动忽略额外元数据字段（如 `id`/`name`/`author`/`description`/`version` 等）。
    pub fn from_json_str(json: &str) -> Result<Self, String> {
        let mut p = JsonMapParser::new(json);
        let spec = p.parse_root()?;
        p.skip_ws();
        if !p.is_eof() {
            return Err("map.json 末尾存在多余字符".to_string());
        }
        spec.build_maze().map_err(|e| e.to_string())?;
        Ok(spec)
    }

    /// 序列化为紧凑的 `map.json` 字符串。
    pub fn to_json_string(&self) -> String {
        use std::fmt::Write as _;
        let mut out = String::with_capacity(128 + self.passages.len() * 12);
        let _ = write!(
            out,
            "{{\"width\":{},\"height\":{},\"passages\":[",
            self.width, self.height
        );
        for (i, &(a, b)) in self.passages.iter().enumerate() {
            if i > 0 {
                out.push(',');
            }
            let _ = write!(out, "[{},{},{},{}]", a.x, a.y, b.x, b.y);
        }
        out.push_str("],\"spawns\":[");
        for (i, &c) in self.spawns.iter().enumerate() {
            if i > 0 {
                out.push(',');
            }
            let _ = write!(out, "[{},{}]", c.x, c.y);
        }
        out.push_str("],\"no_crate_cells\":[");
        for (i, &c) in self.no_crate_cells.iter().enumerate() {
            if i > 0 {
                out.push(',');
            }
            let _ = write!(out, "[{},{}]", c.x, c.y);
        }
        out.push_str("]}");
        out
    }

    pub(crate) fn encode_state(&self, w: &mut crate::state_codec::BinWriter) {
        w.write_u32(self.width);
        w.write_u32(self.height);
        w.write_u32(self.passages.len() as u32);
        for &(a, b) in &self.passages {
            w.write_cell(a);
            w.write_cell(b);
        }
        w.write_u32(self.spawns.len() as u32);
        for &c in &self.spawns {
            w.write_cell(c);
        }
        w.write_u32(self.no_crate_cells.len() as u32);
        for &c in &self.no_crate_cells {
            w.write_cell(c);
        }
    }

    pub(crate) fn decode_state(r: &mut crate::state_codec::BinReader<'_>) -> Result<Self, String> {
        let width = r.read_u32()?;
        let height = r.read_u32()?;
        let p_len = r.read_len(4096)?;
        let mut passages = Vec::with_capacity(p_len);
        for _ in 0..p_len {
            let a = r.read_cell()?;
            let b = r.read_cell()?;
            passages.push((a, b));
        }
        let s_len = r.read_len(1024)?;
        let mut spawns = Vec::with_capacity(s_len);
        for _ in 0..s_len {
            spawns.push(r.read_cell()?);
        }
        let nc_len = r.read_len(1024)?;
        let mut no_crate_cells = Vec::with_capacity(nc_len);
        for _ in 0..nc_len {
            no_crate_cells.push(r.read_cell()?);
        }
        let spec = Self {
            width,
            height,
            passages,
            spawns,
            no_crate_cells,
        };
        spec.build_maze().map_err(|e| e.to_string())?;
        Ok(spec)
    }
}

struct JsonMapParser<'a> {
    bytes: &'a [u8],
    pos: usize,
}

impl<'a> JsonMapParser<'a> {
    fn new(input: &'a str) -> Self {
        Self {
            bytes: input.as_bytes(),
            pos: 0,
        }
    }

    fn is_eof(&self) -> bool {
        self.pos >= self.bytes.len()
    }

    fn peek(&self) -> Option<u8> {
        self.bytes.get(self.pos).copied()
    }

    fn skip_ws(&mut self) {
        while let Some(b) = self.peek() {
            if matches!(b, b' ' | b'\t' | b'\r' | b'\n') {
                self.pos += 1;
            } else {
                break;
            }
        }
    }

    fn expect_byte(&mut self, expected: u8) -> Result<(), String> {
        self.skip_ws();
        match self.peek() {
            Some(b) if b == expected => {
                self.pos += 1;
                Ok(())
            }
            Some(b) => Err(format!(
                "map.json 语法错误: 位置 {} 期望 '{}'，实际为 '{}'",
                self.pos, expected as char, b as char
            )),
            None => Err(format!("map.json 意外截断: 期望 '{}'", expected as char)),
        }
    }

    fn parse_root(&mut self) -> Result<CustomMapSpec, String> {
        self.expect_byte(b'{')?;
        let mut width: Option<u32> = None;
        let mut height: Option<u32> = None;
        let mut passages: Vec<(Cell, Cell)> = Vec::new();
        let mut spawns: Vec<Cell> = Vec::new();
        let mut no_crate_cells: Vec<Cell> = Vec::new();

        self.skip_ws();
        if self.peek() == Some(b'}') {
            self.pos += 1;
        } else {
            loop {
                let key = self.parse_string()?;
                self.expect_byte(b':')?;
                match key.as_str() {
                    "width" => width = Some(self.parse_u32()?),
                    "height" => height = Some(self.parse_u32()?),
                    "passages" => passages = self.parse_opt_passages()?,
                    "spawns" => spawns = self.parse_opt_cells()?,
                    "no_crate_cells" => no_crate_cells = self.parse_opt_cells()?,
                    _ => self.skip_value(0)?,
                }
                self.skip_ws();
                match self.peek() {
                    Some(b',') => {
                        self.pos += 1;
                    }
                    Some(b'}') => {
                        self.pos += 1;
                        break;
                    }
                    _ => return Err(format!("map.json 对象缺少 ',' 或 '}}' (位置 {})", self.pos)),
                }
            }
        }

        let width = width.ok_or_else(|| "map.json 缺少必填字段 width".to_string())?;
        let height = height.ok_or_else(|| "map.json 缺少必填字段 height".to_string())?;
        Ok(CustomMapSpec {
            width,
            height,
            passages,
            spawns,
            no_crate_cells,
        })
    }

    fn try_consume_null(&mut self) -> bool {
        self.skip_ws();
        if self.bytes[self.pos..].starts_with(b"null") {
            let after = self.bytes.get(self.pos + 4).copied();
            if after.is_none_or(|b| !b.is_ascii_alphanumeric() && b != b'_') {
                self.pos += 4;
                return true;
            }
        }
        false
    }

    fn parse_opt_passages(&mut self) -> Result<Vec<(Cell, Cell)>, String> {
        if self.try_consume_null() {
            return Ok(Vec::new());
        }
        self.expect_byte(b'[')?;
        let mut out = Vec::new();
        self.skip_ws();
        if self.peek() == Some(b']') {
            self.pos += 1;
            return Ok(out);
        }
        loop {
            if out.len() >= 4096 {
                return Err("map.json passages 数量超过上限 (4096)".to_string());
            }
            self.expect_byte(b'[')?;
            self.skip_ws();
            let pair = if self.peek() == Some(b'[') {
                // 兼容 [[x1,y1],[x2,y2]] 写法
                let a = self.parse_cell()?;
                self.expect_byte(b',')?;
                let b = self.parse_cell()?;
                self.expect_byte(b']')?;
                (a, b)
            } else {
                // 标准 [x1,y1,x2,y2] 写法
                let x1 = self.parse_u32()?;
                self.expect_byte(b',')?;
                let y1 = self.parse_u32()?;
                self.expect_byte(b',')?;
                let x2 = self.parse_u32()?;
                self.expect_byte(b',')?;
                let y2 = self.parse_u32()?;
                self.expect_byte(b']')?;
                (Cell::new(x1, y1), Cell::new(x2, y2))
            };
            out.push(pair);
            self.skip_ws();
            match self.peek() {
                Some(b',') => self.pos += 1,
                Some(b']') => {
                    self.pos += 1;
                    break;
                }
                _ => return Err(format!("map.json passages 数组语法错误 (位置 {})", self.pos)),
            }
        }
        Ok(out)
    }

    fn parse_opt_cells(&mut self) -> Result<Vec<Cell>, String> {
        if self.try_consume_null() {
            return Ok(Vec::new());
        }
        self.expect_byte(b'[')?;
        let mut out = Vec::new();
        self.skip_ws();
        if self.peek() == Some(b']') {
            self.pos += 1;
            return Ok(out);
        }
        loop {
            if out.len() >= 1024 {
                return Err("map.json 坐标列表数量超过上限 (1024)".to_string());
            }
            out.push(self.parse_cell()?);
            self.skip_ws();
            match self.peek() {
                Some(b',') => self.pos += 1,
                Some(b']') => {
                    self.pos += 1;
                    break;
                }
                _ => return Err(format!("map.json 坐标数组语法错误 (位置 {})", self.pos)),
            }
        }
        Ok(out)
    }

    fn parse_cell(&mut self) -> Result<Cell, String> {
        self.expect_byte(b'[')?;
        let x = self.parse_u32()?;
        self.expect_byte(b',')?;
        let y = self.parse_u32()?;
        self.expect_byte(b']')?;
        Ok(Cell::new(x, y))
    }

    fn parse_u32(&mut self) -> Result<u32, String> {
        self.skip_ws();
        let start = self.pos;
        while let Some(b) = self.peek() {
            if b.is_ascii_digit() {
                self.pos += 1;
            } else {
                break;
            }
        }
        if self.pos == start {
            return Err(format!("map.json 期望非负整数 (位置 {})", self.pos));
        }
        let s = std::str::from_utf8(&self.bytes[start..self.pos])
            .map_err(|_| "map.json 无效 UTF-8".to_string())?;
        s.parse::<u32>()
            .map_err(|_| format!("map.json 整数溢出或无效: {s}"))
    }

    fn parse_string(&mut self) -> Result<String, String> {
        self.expect_byte(b'"')?;
        let mut out = String::new();
        while self.pos < self.bytes.len() {
            let b = self.bytes[self.pos];
            self.pos += 1;
            match b {
                b'"' => return Ok(out),
                b'\\' => {
                    let esc = *self
                        .bytes
                        .get(self.pos)
                        .ok_or_else(|| "map.json 字符串转义截断".to_string())?;
                    self.pos += 1;
                    match esc {
                        b'"' => out.push('"'),
                        b'\\' => out.push('\\'),
                        b'/' => out.push('/'),
                        b'b' => out.push('\u{0008}'),
                        b'f' => out.push('\u{000C}'),
                        b'n' => out.push('\n'),
                        b'r' => out.push('\r'),
                        b't' => out.push('\t'),
                        b'u' => {
                            if self.pos + 4 > self.bytes.len() {
                                return Err("map.json \\u 转义截断".to_string());
                            }
                            let hex = std::str::from_utf8(&self.bytes[self.pos..self.pos + 4])
                                .map_err(|_| "map.json 无效 \\u 转义".to_string())?;
                            let code = u32::from_str_radix(hex, 16)
                                .map_err(|_| format!("map.json 无效 \\u{hex}"))?;
                            self.pos += 4;
                            if let Some(ch) = char::from_u32(code) {
                                out.push(ch);
                            }
                        }
                        other => return Err(format!("map.json 未知转义字符: \\{}", other as char)),
                    }
                }
                c if c < 0x20 => {
                    return Err(format!("map.json 字符串含未转义控制字符 (位置 {})", self.pos));
                }
                _ => {
                    // 收集完整 UTF-8 字符
                    let start = self.pos - 1;
                    let tail = std::str::from_utf8(&self.bytes[start..])
                        .map_err(|_| "map.json 字符串含无效 UTF-8".to_string())?;
                    let ch = tail.chars().next().ok_or_else(|| "map.json 截断".to_string())?;
                    out.push(ch);
                    self.pos = start + ch.len_utf8();
                }
            }
        }
        Err("map.json 未闭合的字符串".to_string())
    }

    fn skip_value(&mut self, depth: u8) -> Result<(), String> {
        if depth > 32 {
            return Err("map.json 嵌套层级过深".to_string());
        }
        self.skip_ws();
        match self.peek() {
            Some(b'"') => {
                let _ = self.parse_string()?;
                Ok(())
            }
            Some(b'{') => {
                self.pos += 1;
                self.skip_ws();
                if self.peek() == Some(b'}') {
                    self.pos += 1;
                    return Ok(());
                }
                loop {
                    let _ = self.parse_string()?;
                    self.expect_byte(b':')?;
                    self.skip_value(depth + 1)?;
                    self.skip_ws();
                    match self.peek() {
                        Some(b',') => self.pos += 1,
                        Some(b'}') => {
                            self.pos += 1;
                            return Ok(());
                        }
                        _ => return Err(format!("map.json 跳过对象时语法错误 (位置 {})", self.pos)),
                    }
                }
            }
            Some(b'[') => {
                self.pos += 1;
                self.skip_ws();
                if self.peek() == Some(b']') {
                    self.pos += 1;
                    return Ok(());
                }
                loop {
                    self.skip_value(depth + 1)?;
                    self.skip_ws();
                    match self.peek() {
                        Some(b',') => self.pos += 1,
                        Some(b']') => {
                            self.pos += 1;
                            return Ok(());
                        }
                        _ => return Err(format!("map.json 跳过数组时语法错误 (位置 {})", self.pos)),
                    }
                }
            }
            Some(b't') if self.bytes[self.pos..].starts_with(b"true") => {
                self.pos += 4;
                Ok(())
            }
            Some(b'f') if self.bytes[self.pos..].starts_with(b"false") => {
                self.pos += 5;
                Ok(())
            }
            Some(b'n') if self.bytes[self.pos..].starts_with(b"null") => {
                self.pos += 4;
                Ok(())
            }
            Some(b'-' | b'0'..=b'9') => {
                if self.peek() == Some(b'-') {
                    self.pos += 1;
                }
                let start = self.pos;
                while let Some(b) = self.peek() {
                    if b.is_ascii_digit() || matches!(b, b'.' | b'e' | b'E' | b'+' | b'-') {
                        self.pos += 1;
                    } else {
                        break;
                    }
                }
                if self.pos == start {
                    return Err(format!("map.json 无效数字 (位置 {})", self.pos));
                }
                Ok(())
            }
            _ => Err(format!("map.json 无效值 (位置 {})", self.pos)),
        }
    }
}

impl std::error::Error for MazeError {}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct GridSize {
    width: u32,
    height: u32,
    len: usize,
}

impl GridSize {
    fn offset(self, cell: Cell) -> usize {
        cell.y as usize * self.width as usize + cell.x as usize
    }

    fn index(self, cell: Cell) -> Option<usize> {
        (cell.x < self.width && cell.y < self.height).then(|| self.offset(cell))
    }

    fn cell(self, index: usize) -> Cell {
        let width = self.width as usize;
        Cell::new((index % width) as u32, (index / width) as u32)
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Passages {
    east: bool,
    south: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Grid {
    size: GridSize,
    passages: Vec<Passages>,
}

impl Grid {
    fn closed(width: u32, height: u32) -> Result<Self, MazeError> {
        if width == 0 || height == 0 {
            return Err(MazeError::EmptyGrid);
        }
        let len = (width as usize)
            .checked_mul(height as usize)
            .ok_or(MazeError::GridTooLarge)?;
        let mut passages = Vec::new();
        passages
            .try_reserve_exact(len)
            .map_err(|_| MazeError::GridTooLarge)?;
        passages.resize(len, Passages::default());
        Ok(Self {
            size: GridSize { width, height, len },
            passages,
        })
    }

    fn neighbor(&self, cell: Cell, dx: i32, dy: i32) -> Option<Cell> {
        let next = Cell::new(
            cell.x.checked_add_signed(dx)?,
            cell.y.checked_add_signed(dy)?,
        );
        self.size.index(next).map(|_| next)
    }

    fn cardinal_neighbors(&self, cell: Cell) -> impl Iterator<Item = Cell> + '_ {
        CARDINAL_STEPS
            .into_iter()
            .filter_map(move |(dx, dy)| self.neighbor(cell, dx, dy))
    }

    // 一个共享边只存一次。第二个返回值为真时表示东西方向的通道。
    fn passage_key(&self, from: Cell, to: Cell) -> Option<(usize, bool)> {
        let a = self.size.index(from)?;
        let b = self.size.index(to)?;
        if from.y == to.y && from.x.abs_diff(to.x) == 1 {
            Some((a.min(b), true))
        } else if from.x == to.x && from.y.abs_diff(to.y) == 1 {
            Some((a.min(b), false))
        } else {
            None
        }
    }

    fn open(&mut self, from: Cell, to: Cell) -> Result<(), MazeError> {
        let (index, east) = self
            .passage_key(from, to)
            .ok_or(MazeError::InvalidPassage { from, to })?;
        if east {
            self.passages[index].east = true;
        } else {
            self.passages[index].south = true;
        }
        Ok(())
    }

    fn is_open(&self, from: Cell, to: Cell) -> bool {
        let Some((index, east)) = self.passage_key(from, to) else {
            return false;
        };
        let passages = self.passages[index];
        if east {
            passages.east
        } else {
            passages.south
        }
    }

    fn open_neighbors(&self, cell: Cell) -> impl Iterator<Item = Cell> + '_ {
        self.cardinal_neighbors(cell)
            .filter(move |&next| self.is_open(cell, next))
    }

    fn push_unseen_neighbors(&self, cell: Cell, seen: &mut [bool], search: &mut Vec<Cell>) {
        for (dx, dy) in REACHABLE_DFS_STEPS {
            let Some(next) = self.neighbor(cell, dx, dy) else {
                continue;
            };
            let index = self.size.offset(next);
            if self.is_open(cell, next) && !seen[index] {
                seen[index] = true;
                search.push(next);
            }
        }
    }

    fn choose_neighbor(
        &self,
        cell: Cell,
        rng: &mut (impl GameRng + ?Sized),
        mut eligible: impl FnMut(Cell) -> bool,
    ) -> Option<Cell> {
        let mut candidates = [cell; 4];
        let mut count = 0;
        for next in self.cardinal_neighbors(cell) {
            if eligible(next) {
                candidates[count] = next;
                count += 1;
            }
        }
        (count != 0).then(|| candidates[rng.rand_int(count as u32) as usize])
    }

    fn step_cost(&self, from: Cell, to: Cell) -> Option<f64> {
        if from.x == to.x || from.y == to.y {
            return self.is_open(from, to).then_some(1.0);
        }

        // 斜向跨越需要两条正交绕行路线均开放，共检查四条边。
        let across_x = Cell::new(to.x, from.y);
        let across_y = Cell::new(from.x, to.y);
        (self.is_open(from, across_x)
            && self.is_open(across_x, to)
            && self.is_open(from, across_y)
            && self.is_open(across_y, to))
        .then_some(std::f64::consts::SQRT_2)
    }
}

/// 一段轴对齐墙的有序中心线。线宽由所属迷宫提供。
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WallSegment {
    start: Point,
    end: Point,
}

impl WallSegment {
    pub const fn start(&self) -> Point {
        self.start
    }

    pub const fn end(&self) -> Point {
        self.end
    }

    fn bounds(&self, half_width: f64) -> Aabb {
        // 每端沿切向外伸半宽，法向也各占半宽。矩形的边和角属于墙。
        Aabb::new(
            self.start.offset(Point::new(-1.0, -1.0), half_width),
            self.end.offset(Point::new(1.0, 1.0), half_width),
        )
    }
}

/// 迷宫局部屏幕坐标中的点碰撞查询。
pub trait WallHitQuery {
    fn hit_wall(&self, x: f64, y: f64) -> bool;
}

#[derive(Clone, Debug, PartialEq)]
struct SpatialWalls {
    width: usize,
    height: usize,
    inv_scale: f64,
    // 每个格子的墙体 AABB 在 `entries` 中的切片范围 (start, len)。
    cells: Vec<(u32, u16)>,
    entries: Vec<Aabb>,
}

impl SpatialWalls {
    fn build(
        width: u32,
        height: u32,
        scale: f64,
        segments: &[WallSegment],
        half_width: f64,
    ) -> Self {
        let w = width as usize;
        let h = height as usize;
        let inv_scale = 1.0 / scale;
        let cell_count = w * h;
        let max_cx = (w - 1) as isize;
        let max_cy = (h - 1) as isize;

        let mut counts = vec![0u32; cell_count];
        for wall in segments {
            let aabb = wall.bounds(half_width);
            let cx0 = ((aabb.min.x * inv_scale - 1e-9).floor() as isize).clamp(0, max_cx) as usize;
            let cx1 = ((aabb.max.x * inv_scale + 1e-9).floor() as isize).clamp(0, max_cx) as usize;
            let cy0 = ((aabb.min.y * inv_scale - 1e-9).floor() as isize).clamp(0, max_cy) as usize;
            let cy1 = ((aabb.max.y * inv_scale + 1e-9).floor() as isize).clamp(0, max_cy) as usize;
            for cy in cy0..=cy1 {
                let row = cy * w;
                for cx in cx0..=cx1 {
                    counts[row + cx] += 1;
                }
            }
        }

        let mut cells = Vec::with_capacity(cell_count);
        let mut cursor = 0u32;
        for &len in &counts {
            cells.push((cursor, len as u16));
            cursor += len;
        }
        let mut offsets: Vec<u32> = cells.iter().map(|&(start, _)| start).collect();
        let zero = Aabb::new(Point::new(0.0, 0.0), Point::new(0.0, 0.0));
        let mut entries = vec![zero; cursor as usize];

        for wall in segments {
            let aabb = wall.bounds(half_width);
            let cx0 = ((aabb.min.x * inv_scale - 1e-9).floor() as isize).clamp(0, max_cx) as usize;
            let cx1 = ((aabb.max.x * inv_scale + 1e-9).floor() as isize).clamp(0, max_cx) as usize;
            let cy0 = ((aabb.min.y * inv_scale - 1e-9).floor() as isize).clamp(0, max_cy) as usize;
            let cy1 = ((aabb.max.y * inv_scale + 1e-9).floor() as isize).clamp(0, max_cy) as usize;
            for cy in cy0..=cy1 {
                let row = cy * w;
                for cx in cx0..=cx1 {
                    let slot = offsets[row + cx] as usize;
                    entries[slot] = aabb;
                    offsets[row + cx] += 1;
                }
            }
        }

        Self {
            width: w,
            height: h,
            inv_scale,
            cells,
            entries,
        }
    }

    #[inline]
    fn cell_coord(&self, value: f64, limit: usize) -> usize {
        ((value * self.inv_scale).floor() as isize).clamp(0, (limit - 1) as isize) as usize
    }

    #[inline]
    fn cell_aabbs(&self, cx: usize, cy: usize) -> &[Aabb] {
        let (start, len) = self.cells[cy * self.width + cx];
        let start = start as usize;
        &self.entries[start..start + usize::from(len)]
    }

    #[inline]
    fn hit_wall(&self, x: f64, y: f64) -> bool {
        if !x.is_finite() || !y.is_finite() {
            return false;
        }
        let point = Point::new(x, y);
        let cx = self.cell_coord(x, self.width);
        let cy = self.cell_coord(y, self.height);
        self.cell_aabbs(cx, cy)
            .iter()
            .any(|aabb| aabb.contains(point))
    }

    #[inline]
    fn box_clear(&self, center: Point, half_extent: f64) -> bool {
        if !center.x.is_finite() || !center.y.is_finite() {
            return false;
        }
        let min_x = center.x - half_extent;
        let max_x = center.x + half_extent;
        let min_y = center.y - half_extent;
        let max_y = center.y + half_extent;
        let cx0 = self.cell_coord(min_x, self.width);
        let cx1 = self.cell_coord(max_x, self.width);
        let cy0 = self.cell_coord(min_y, self.height);
        let cy1 = self.cell_coord(max_y, self.height);
        for cy in cy0..=cy1 {
            for cx in cx0..=cx1 {
                for aabb in self.cell_aabbs(cx, cy) {
                    if max_x >= aabb.min.x
                        && min_x <= aabb.max.x
                        && max_y >= aabb.min.y
                        && min_y <= aabb.max.y
                    {
                        return false;
                    }
                }
            }
        }
        true
    }

    fn first_entry(&self, from: Point, delta: Point) -> Option<SegmentEntry> {
        let to = from.offset(delta, 1.0);
        if !from.x.is_finite() || !from.y.is_finite() || !to.x.is_finite() || !to.y.is_finite() {
            return None;
        }
        let min_x = from.x.min(to.x);
        let max_x = from.x.max(to.x);
        let min_y = from.y.min(to.y);
        let max_y = from.y.max(to.y);
        let cx0 = self.cell_coord(min_x, self.width);
        let cx1 = self.cell_coord(max_x, self.width);
        let cy0 = self.cell_coord(min_y, self.height);
        let cy1 = self.cell_coord(max_y, self.height);
        let mut first: Option<SegmentEntry> = None;
        for cy in cy0..=cy1 {
            for cx in cx0..=cx1 {
                for aabb in self.cell_aabbs(cx, cy) {
                    let Some(entry) = aabb.segment_entry(from, delta) else {
                        continue;
                    };
                    // 从墙面向外移动时，进入点在轨迹起点之前。
                    if entry.time < 0.0 {
                        continue;
                    }
                    first = Some(match first {
                        Some(previous) if (entry.time - previous.time).abs() <= 1e-12 => {
                            SegmentEntry {
                                time: entry.time.min(previous.time),
                                x: entry.x || previous.x,
                                y: entry.y || previous.y,
                            }
                        }
                        Some(previous) if previous.time < entry.time => previous,
                        _ => entry,
                    });
                }
            }
        }
        first
    }

    fn overlaps_rotated(&self, center: Point, half: Point, right: Point) -> bool {
        if !center.x.is_finite() || !center.y.is_finite() {
            return false;
        }
        let extent_x = right.x.abs() * half.x + right.y.abs() * half.y;
        let extent_y = right.y.abs() * half.x + right.x.abs() * half.y;
        let cx0 = self.cell_coord(center.x - extent_x, self.width);
        let cx1 = self.cell_coord(center.x + extent_x, self.width);
        let cy0 = self.cell_coord(center.y - extent_y, self.height);
        let cy1 = self.cell_coord(center.y + extent_y, self.height);
        for cy in cy0..=cy1 {
            for cx in cx0..=cx1 {
                if self
                    .cell_aabbs(cx, cy)
                    .iter()
                    .any(|aabb| aabb.overlaps_rotated(center, half, right))
                {
                    return true;
                }
            }
        }
        false
    }
}

pub(crate) struct WallGeometry<'a> {
    spatial: &'a SpatialWalls,
}

impl WallHitQuery for WallGeometry<'_> {
    #[inline]
    fn hit_wall(&self, x: f64, y: f64) -> bool {
        self.spatial.hit_wall(x, y)
    }
}

impl WallGeometry<'_> {
    #[inline]
    pub(crate) fn first_entry(&self, from: Point, delta: Point) -> Option<SegmentEntry> {
        self.spatial.first_entry(from, delta)
    }
}

/// 从一个起点计算的加权最短距离网格。
#[derive(Clone, Debug, PartialEq)]
pub struct DistanceField {
    size: GridSize,
    distances: Vec<f64>,
}

impl DistanceField {
    pub fn dimensions(&self) -> (u32, u32) {
        (self.size.width, self.size.height)
    }

    /// 距离以格为单位。不可达或越界的目标返回 `None`。
    #[inline]
    pub fn distance_to(&self, cell: Cell) -> Option<f64> {
        let distance = self.distances[self.size.index(cell)?];
        distance.is_finite().then_some(distance)
    }
}

/// 从叶端逐层向内剥离得到的死胡同惩罚表。
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DeadEndPenalties {
    size: GridSize,
    penalties: Vec<u32>,
}

impl DeadEndPenalties {
    /// 未被剥离的格子为零，越界返回 `None`。
    pub fn penalty_at(&self, cell: Cell) -> Option<u32> {
        Some(self.penalties[self.size.index(cell)?])
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Maze {
    grid: Grid,
    scale: f64,
    wall_thickness: f64,
    walls: Arc<[WallSegment]>,
    drawn_walls: Arc<[WallSegment]>,
    logical_spatial: Arc<SpatialWalls>,
    drawn_spatial: Arc<SpatialWalls>,
}

impl Maze {
    /// 每个格点独立取 0 到 3，由共享格点决定两条内墙。
    pub fn generate(
        options: MazeOptions,
        rng: &mut (impl GameRng + ?Sized),
    ) -> Result<Self, MazeError> {
        let MazeOptions { width, height, .. } = options;
        let mut grid = Grid::closed(width, height)?;
        let node_width = (width as usize)
            .checked_add(1)
            .ok_or(MazeError::GridTooLarge)?;
        let node_height = (height as usize)
            .checked_add(1)
            .ok_or(MazeError::GridTooLarge)?;
        let node_count = node_width
            .checked_mul(node_height)
            .ok_or(MazeError::GridTooLarge)?;
        let mut nodes = Vec::new();
        nodes
            .try_reserve_exact(node_count)
            .map_err(|_| MazeError::GridTooLarge)?;
        nodes.extend((0..node_count).map(|_| rng.rand_int(4) as u8));
        let node = |x: u32, y: u32| nodes[x as usize * node_height + y as usize];
        for x in 0..width {
            for y in 0..height {
                let cell = Cell::new(x, y);
                if y + 1 < height && node(x, y + 1) != 2 && node(x + 1, y + 1) != 0 {
                    grid.open(cell, Cell::new(x, y + 1))?;
                }
                if x > 0 && node(x, y) != 1 && node(x, y + 1) != 3 {
                    grid.open(cell, Cell::new(x - 1, y))?;
                }
            }
        }

        if options.open_dead_ends {
            for index in 0..grid.size.len {
                let cell = grid.size.cell(index);
                while grid.open_neighbors(cell).count() < 2 {
                    let Some(next) =
                        grid.choose_neighbor(cell, rng, |next| !grid.is_open(cell, next))
                    else {
                        break;
                    };
                    grid.open(cell, next)?;
                }
            }
        }

        Ok(Self::from_grid(grid))
    }

    /// 以封闭网格为起点，依次开通给定的无向边。允许互不连通的区域。
    pub fn from_passages(
        width: u32,
        height: u32,
        passages: &[(Cell, Cell)],
    ) -> Result<Self, MazeError> {
        let mut grid = Grid::closed(width, height)?;
        for &(from, to) in passages {
            grid.open(from, to)?;
        }
        Ok(Self::from_grid(grid))
    }

    pub(crate) fn encode_state(&self, w: &mut crate::state_codec::BinWriter) {
        w.write_u32(self.grid.size.width);
        w.write_u32(self.grid.size.height);
        for p in &self.grid.passages {
            let bits = u8::from(p.east) | (u8::from(p.south) << 1);
            w.write_u8(bits);
        }
    }

    pub(crate) fn decode_state(r: &mut crate::state_codec::BinReader<'_>) -> Result<Self, String> {
        let width = r.read_u32()?;
        let height = r.read_u32()?;
        let total = u64::from(width) * u64::from(height);
        if width == 0 || height == 0 || width > 256 || height > 256 || total > 4096 {
            return Err(format!("无效迷宫尺寸: {width}x{height}"));
        }
        let mut grid = Grid::closed(width, height).map_err(|e| e.to_string())?;
        for slot in &mut grid.passages {
            let bits = r.read_u8()?;
            slot.east = (bits & 1) != 0;
            slot.south = (bits & 2) != 0;
        }
        Ok(Self::from_grid(grid))
    }

    fn from_grid(grid: Grid) -> Self {
        let GridSize { width, height, .. } = grid.size;
        let scale = scale_for_grid(width, height).expect("网格尺寸已验证");
        let wall_thickness = 2.0 * (scale / 16.0).floor();
        let mut walls = Vec::new();
        for (index, passages) in grid.passages.iter().enumerate() {
            let cell = grid.size.cell(index);
            let x0 = f64::from(cell.x) * scale;
            let y0 = f64::from(cell.y) * scale;
            let x1 = f64::from(cell.x + 1) * scale;
            let y1 = f64::from(cell.y + 1) * scale;
            let top_left = Point::new(x0, y0);
            let top_right = Point::new(x1, y0);
            let bottom_left = Point::new(x0, y1);
            let bottom_right = Point::new(x1, y1);

            // 东边和南边各由一格持有。补上最上排与最左列的外框。
            if !passages.east {
                walls.push(WallSegment {
                    start: top_right,
                    end: bottom_right,
                });
            }
            if !passages.south {
                walls.push(WallSegment {
                    start: bottom_left,
                    end: bottom_right,
                });
            }
            if cell.y == 0 {
                walls.push(WallSegment {
                    start: top_left,
                    end: top_right,
                });
            }
            if cell.x == 0 {
                walls.push(WallSegment {
                    start: top_left,
                    end: bottom_left,
                });
            }
        }
        let walls: Arc<[_]> = walls.into();
        let drawn_walls = if wall_thickness == 0.0 {
            Arc::clone(&walls)
        } else {
            let floor = |p: Point| Point::new(p.x.floor(), p.y.floor());
            walls
                .iter()
                .map(|wall| WallSegment {
                    start: floor(wall.start),
                    end: floor(wall.end),
                })
                .collect()
        };
        let half_width = wall_thickness / 2.0;
        let logical_spatial = Arc::new(SpatialWalls::build(
            width, height, scale, &walls, half_width,
        ));
        let drawn_spatial = if wall_thickness == 0.0 {
            Arc::clone(&logical_spatial)
        } else {
            Arc::new(SpatialWalls::build(
                width,
                height,
                scale,
                &drawn_walls,
                half_width,
            ))
        };
        Self {
            grid,
            scale,
            wall_thickness,
            walls,
            drawn_walls,
            logical_spatial,
            drawn_spatial,
        }
    }

    pub fn dimensions(&self) -> (u32, u32) {
        (self.grid.size.width, self.grid.size.height)
    }

    pub const fn scale(&self) -> f64 {
        self.scale
    }

    /// 墙的完整线宽为 `2 * floor(SCALE / 16)`，以画布单位计。
    pub const fn wall_thickness(&self) -> f64 {
        self.wall_thickness
    }

    pub fn wall_segments(&self) -> &[WallSegment] {
        &self.walls
    }

    pub(crate) fn shared_wall_segments(&self) -> Arc<[WallSegment]> {
        Arc::clone(&self.walls)
    }

    /// 格子中心的局部屏幕坐标。越界时返回 `None`。
    pub fn cell_center(&self, cell: Cell) -> Option<Point> {
        self.grid.size.index(cell)?;
        Some(Point::new(
            (f64::from(cell.x) + 0.5) * self.scale,
            (f64::from(cell.y) + 0.5) * self.scale,
        ))
    }

    pub fn has_passage(&self, from: Cell, to: Cell) -> bool {
        self.grid.is_open(from, to)
    }

    /// 按北、东、南、西检查通道，以广度优先顺序返回连通分量。
    /// 越界起点返回空列表。
    pub fn reachable_from(&self, start: Cell) -> Vec<Cell> {
        let size = self.grid.size;
        let Some(start_index) = size.index(start) else {
            return Vec::new();
        };
        let mut seen = vec![false; size.len];
        seen[start_index] = true;
        let mut reachable = vec![start];
        let mut cursor = 0;
        while let Some(&cell) = reachable.get(cursor) {
            cursor += 1;
            for next in self.grid.open_neighbors(cell) {
                let index = size.offset(next);
                if !seen[index] {
                    seen[index] = true;
                    reachable.push(next);
                }
            }
        }
        reachable
    }

    pub(crate) fn reachable_dfs(&self, start: Cell) -> Vec<Cell> {
        let size = self.grid.size;
        let Some(index) = size.index(start) else {
            return Vec::new();
        };
        let mut seen = vec![false; size.len];
        seen[index] = true;
        let mut search = vec![start];
        let mut reachable = Vec::new();
        while let Some(cell) = search.pop() {
            reachable.push(cell);
            self.grid
                .push_unseen_neighbors(cell, &mut seen, &mut search);
        }
        reachable
    }

    /// 按行返回至多有一个正交通道的格子，包含孤立格。
    pub fn dead_ends(&self) -> Vec<Cell> {
        let size = self.grid.size;
        (0..size.len)
            .map(|index| size.cell(index))
            .filter(|&cell| self.grid.open_neighbors(cell).take(2).count() <= 1)
            .collect()
    }

    /// 按列选择连通分量起点，以 AS1 的深度优先顺序反向剥离死路。
    /// `max_penalty == 0` 时所有惩罚均为零。
    pub fn dead_end_penalties(&self, max_penalty: u32) -> DeadEndPenalties {
        let size = self.grid.size;
        let mut penalties = vec![0; size.len];
        if max_penalty == 0 {
            return DeadEndPenalties { size, penalties };
        }

        let mut seen = vec![false; size.len];
        let mut search = Vec::new();
        let mut pending = Vec::new();

        for x in 0..size.width {
            for y in 0..size.height {
                let start = Cell::new(x, y);
                if seen[size.offset(start)] {
                    continue;
                }
                seen[size.offset(start)] = true;
                search.push(start);
                while let Some(cell) = search.pop() {
                    pending.push(cell);
                    self.grid
                        .push_unseen_neighbors(cell, &mut seen, &mut search);
                }

                while let Some(cell) = pending.pop() {
                    let index = size.offset(cell);
                    if penalties[index] != 0 {
                        continue;
                    }
                    let mut penalty = max_penalty;
                    let mut remaining = self.grid.open_neighbors(cell).filter(|&next| {
                        let neighbor_penalty = penalties[size.offset(next)];
                        if neighbor_penalty == 0 {
                            return true;
                        }
                        penalty = penalty.min(neighbor_penalty.saturating_sub(1).max(1));
                        false
                    });
                    let next = remaining.next();
                    if remaining.next().is_none() {
                        penalties[index] = penalty;
                        pending.extend(next);
                    }
                }
            }
        }
        DeadEndPenalties { size, penalties }
    }

    /// 通过 Dijkstra 算法计算八方向的加权最短距离。越界起点返回 `None`。
    pub fn distances_from(&self, start: Cell) -> Option<DistanceField> {
        let size = self.grid.size;
        let start_index = size.index(start)?;
        let mut distances = vec![f64::INFINITY; size.len];
        distances[start_index] = 0.0;

        // 非负有限 f64 的位模式按 u64 比较时与数值顺序一致。
        let mut pending = BinaryHeap::new();
        pending.push(Reverse((0.0_f64.to_bits(), start_index)));
        while let Some(Reverse((cost_bits, index))) = pending.pop() {
            let cost = f64::from_bits(cost_bits);
            if cost > distances[index] {
                continue;
            }
            let cell = size.cell(index);
            for (dx, dy) in CARDINAL_STEPS.into_iter().chain(DIAGONAL_STEPS) {
                let Some(next) = self.grid.neighbor(cell, dx, dy) else {
                    continue;
                };
                let Some(step_cost) = self.grid.step_cost(cell, next) else {
                    continue;
                };
                let next_index = size.offset(next);
                let candidate = cost + step_cost;
                if candidate < distances[next_index] {
                    distances[next_index] = candidate;
                    pending.push(Reverse((candidate.to_bits(), next_index)));
                }
            }
        }
        Some(DistanceField { size, distances })
    }

    /// 将迷宫内的世界坐标转换为格坐标。
    pub fn cell_at(&self, point: Point) -> Option<Cell> {
        let (width, height) = self.dimensions();
        let x = (point.x / self.scale).floor();
        let y = (point.y / self.scale).floor();
        ((0.0..f64::from(width)).contains(&x) && (0.0..f64::from(height)).contains(&y))
            .then_some(Cell::new(x as u32, y as u32))
    }

    pub(crate) fn homing_distances(&self, start: Cell) -> Option<DistanceField> {
        let size = self.grid.size;
        let start_index = size.index(start)?;
        let mut distances = vec![f64::INFINITY; size.len];
        distances[start_index] = 0.0;
        let mut pending = std::collections::VecDeque::from([start]);
        while let Some(cell) = pending.pop_front() {
            let distance = distances[size.offset(cell)];
            for (dx, dy) in AS1_CARDINAL_STEPS.into_iter().chain(AS1_DIAGONAL_STEPS) {
                let Some(next) = self.grid.neighbor(cell, dx, dy) else {
                    continue;
                };
                let index = size.offset(next);
                if distances[index].is_infinite() && self.grid.step_cost(cell, next).is_some() {
                    let step = if dx == 0 || dy == 0 {
                        1.0
                    } else {
                        AS1_DIAGONAL_DISTANCE
                    };
                    distances[index] = distance + step;
                    pending.push_back(next);
                }
            }
        }
        Some(DistanceField { size, distances })
    }

    pub(crate) fn homing_next(
        &self,
        from: Cell,
        target: Cell,
        distances: &DistanceField,
    ) -> Option<Cell> {
        // 原版从终点回溯起点，同距离时沿用先检查到的邻格。
        let mut current = target;
        loop {
            let mut best = distances.distance_to(current)?;
            let mut previous = None;
            for (dx, dy) in AS1_DIAGONAL_STEPS.into_iter().chain(AS1_CARDINAL_STEPS) {
                let Some(next) = self.grid.neighbor(current, dx, dy) else {
                    continue;
                };
                let Some(distance) = distances.distance_to(next) else {
                    continue;
                };
                if distance < best && self.grid.step_cost(current, next).is_some() {
                    best = distance;
                    previous = Some(next);
                }
            }
            let previous = previous?;
            if previous == from {
                return Some(current);
            }
            current = previous;
        }
    }

    /// 命中包含墙体边界。线宽为零的稠密网格上，中心线本身可命中。
    pub fn hit_wall(&self, x: f64, y: f64) -> bool {
        self.logical_walls().hit_wall(x, y)
    }

    /// 线段第一次进入墙体的位置，以从 `from` 到 `to` 的比例表示。
    pub fn wall_entry_fraction(&self, from: Point, to: Point) -> Option<f64> {
        self.logical_walls()
            .first_entry(from, to.offset(from, -1.0))
            .map(|entry| entry.time)
    }

    /// 判断以 `center` 为中心、半边长为 `half_extent` 的轴对齐正方形是否不与任何逻辑墙体相交。
    #[inline]
    pub fn box_clear(&self, center: Point, half_extent: f64) -> bool {
        self.logical_spatial.box_clear(center, half_extent)
    }

    pub(crate) fn logical_walls(&self) -> WallGeometry<'_> {
        WallGeometry {
            spatial: &self.logical_spatial,
        }
    }

    /// 实体碰撞使用 AS1 drawMaze 向下取整后的线段。
    pub(crate) fn drawn_walls(&self) -> WallGeometry<'_> {
        WallGeometry {
            spatial: &self.drawn_spatial,
        }
    }

    pub(crate) fn overlaps_rotated(&self, center: Point, half: Point, right: Point) -> bool {
        self.drawn_spatial.overlaps_rotated(center, half, right)
    }
}

impl WallHitQuery for Maze {
    fn hit_wall(&self, x: f64, y: f64) -> bool {
        Maze::hit_wall(self, x, y)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rng::SplitMix64;

    fn grid_with_closed_edges(width: u32, height: u32, closed: &[(Cell, Cell)]) -> Maze {
        let mut passages = Vec::new();
        for y in 0..height {
            for x in 0..width {
                let cell = Cell::new(x, y);
                for next in [Cell::new(x + 1, y), Cell::new(x, y + 1)] {
                    if next.x < width && next.y < height && !closed.contains(&(cell, next)) {
                        passages.push((cell, next));
                    }
                }
            }
        }
        Maze::from_passages(width, height, &passages).unwrap()
    }

    #[test]
    fn generation_uses_column_major_nodes_and_both_wall_conditions() {
        struct Nodes(std::vec::IntoIter<u32>);
        impl GameRng for Nodes {
            fn rand_01(&mut self) -> f64 {
                panic!("格点只取整数")
            }
            fn rand_int(&mut self, n: u32) -> u32 {
                assert_eq!(n, 4);
                self.0.next().unwrap()
            }
        }
        let options = MazeOptions {
            width: 3,
            height: 3,
            open_dead_ends: false,
        };
        let nodes = [1, 2, 3, 0, 1, 2, 0, 1, 0, 3, 1, 2, 3, 1, 3, 2];
        let mut rng = Nodes(Vec::from(nodes).into_iter());
        let maze = Maze::generate(options, &mut rng).unwrap();
        assert!(rng.0.next().is_none());
        for x in 0..3 {
            for y in 0..3 {
                let cell = Cell::new(x, y);
                let n = |x: u32, y: u32| nodes[(4 * x + y) as usize];
                assert_eq!(
                    maze.has_passage(cell, Cell::new(x, y + 1)),
                    y < 2 && !(n(x, y + 1) == 2 || n(x + 1, y + 1) == 0)
                );
                if x > 0 {
                    assert_eq!(
                        maze.has_passage(cell, Cell::new(x - 1, y)),
                        !(n(x, y) == 1 || n(x, y + 1) == 3)
                    );
                }
            }
        }
    }

    #[test]
    fn optional_braiding_adds_exits_and_generation_is_seeded() {
        let mut options = MazeOptions {
            width: 5,
            height: 5,
            open_dead_ends: false,
        };
        for seed in 0..32 {
            let maze = Maze::generate(options, &mut SplitMix64::new(seed)).unwrap();
            assert_eq!(
                maze,
                Maze::generate(options, &mut SplitMix64::new(seed)).unwrap()
            );
            options.open_dead_ends = true;
            let braided = Maze::generate(options, &mut SplitMix64::new(seed)).unwrap();
            options.open_dead_ends = false;
            assert!(braided.dead_ends().is_empty());
            assert!(braided.wall_segments().len() <= maze.wall_segments().len());
        }
    }

    #[test]
    fn default_generation_preserves_natural_dead_ends() {
        let maze = Maze::generate(MazeOptions::default(), &mut SplitMix64::new(8)).unwrap();
        assert!(maze.dead_ends().len() >= 2);
    }

    #[test]
    fn dead_end_penalties_peel_branches_but_preserve_cycles() {
        let a = Cell::new(0, 0);
        let b = Cell::new(1, 0);
        let c = Cell::new(0, 1);
        let d = Cell::new(1, 1);
        let joint = Cell::new(2, 1);
        let end = Cell::new(3, 1);
        let maze = Maze::from_passages(
            4,
            2,
            &[(a, b), (a, c), (b, d), (c, d), (d, joint), (joint, end)],
        )
        .unwrap();
        let penalties = maze.dead_end_penalties(5);
        for loop_cell in [a, b, c, d] {
            assert_eq!(penalties.penalty_at(loop_cell), Some(0));
        }
        assert_eq!(penalties.penalty_at(joint), Some(4));
        assert_eq!(penalties.penalty_at(end), Some(5));
        assert_eq!(penalties.penalty_at(Cell::new(2, 0)), Some(5));
        assert_eq!(penalties.penalty_at(Cell::new(4, 1)), None);
        assert_eq!(maze.dead_end_penalties(1).penalty_at(joint), Some(1));
        assert_eq!(maze.dead_end_penalties(0).penalty_at(end), Some(0));
    }

    #[test]
    fn dead_end_penalties_follow_the_dfs_stack_on_a_corridor() {
        let [a, b, c] = [Cell::new(0, 0), Cell::new(1, 0), Cell::new(2, 0)];
        let maze = Maze::from_passages(3, 1, &[(a, b), (b, c)]).unwrap();
        let penalties = maze.dead_end_penalties(5);
        assert_eq!(
            [a, b, c].map(|cell| penalties.penalty_at(cell)),
            [Some(3), Some(4), Some(5)]
        );
    }

    #[test]
    fn disconnected_cells_and_invalid_inputs_are_reported() {
        let a = Cell::new(0, 0);
        let b = Cell::new(1, 0);
        let isolated = Cell::new(2, 0);
        let outside = Cell::new(3, 0);
        let maze = Maze::from_passages(3, 1, &[(b, a), (a, b)]).unwrap();
        assert!(maze.has_passage(a, b) && maze.has_passage(b, a));
        assert!(!maze.has_passage(isolated, outside));
        assert_eq!(maze.reachable_from(a), [a, b]);
        assert_eq!(maze.reachable_from(isolated), [isolated]);
        assert!(maze.reachable_from(outside).is_empty());
        assert_eq!(maze.dead_ends(), [a, b, isolated]);
        assert!(maze.distances_from(outside).is_none());
        assert!(maze.cell_center(outside).is_none());

        let distances = maze.distances_from(a).unwrap();
        assert_eq!(distances.distance_to(a), Some(0.0));
        assert_eq!(distances.distance_to(b), Some(1.0));
        assert_eq!(distances.distance_to(isolated), None);
        assert_eq!(distances.distance_to(outside), None);
        assert_eq!(Maze::from_passages(0, 1, &[]), Err(MazeError::EmptyGrid));
        for to in [a, isolated, outside, Cell::new(1, 1)] {
            assert_eq!(
                Maze::from_passages(3, 2, &[(a, to)]),
                Err(MazeError::InvalidPassage { from: a, to })
            );
        }
    }

    #[test]
    fn open_grid_distances_match_octile_metric_from_every_cell() {
        let maze = grid_with_closed_edges(3, 3, &[]);
        for origin_index in 0..9 {
            let from = Cell::new(origin_index % 3, origin_index / 3);
            let distances = maze.distances_from(from).unwrap();
            assert_eq!(distances.dimensions(), (3, 3));
            for target_index in 0..9 {
                let to = Cell::new(target_index % 3, target_index / 3);
                let dx = from.x.abs_diff(to.x);
                let dy = from.y.abs_diff(to.y);
                let expected =
                    f64::from(dx.min(dy)) * std::f64::consts::SQRT_2 + f64::from(dx.abs_diff(dy));
                assert!((distances.distance_to(to).unwrap() - expected).abs() < 1e-12);
            }
        }
    }

    #[test]
    fn any_closed_edge_prevents_a_diagonal_from_both_directions() {
        let (a, b, c, d) = (
            Cell::new(0, 0),
            Cell::new(1, 0),
            Cell::new(0, 1),
            Cell::new(1, 1),
        );
        for closed in [(a, b), (a, c), (b, d), (c, d)] {
            let maze = grid_with_closed_edges(2, 2, &[closed]);
            for (from, to) in [(a, d), (d, a), (b, c), (c, b)] {
                assert_eq!(
                    maze.distances_from(from).unwrap().distance_to(to),
                    Some(2.0)
                );
            }
        }
    }

    #[test]
    fn weighted_search_improves_the_first_discovered_route() {
        let maze = grid_with_closed_edges(
            5,
            5,
            &[
                (Cell::new(2, 2), Cell::new(2, 3)),
                (Cell::new(2, 3), Cell::new(2, 4)),
                (Cell::new(2, 3), Cell::new(3, 3)),
                (Cell::new(3, 3), Cell::new(3, 4)),
                (Cell::new(4, 1), Cell::new(4, 2)),
            ],
        );
        let field = maze.distances_from(Cell::new(0, 0)).unwrap();
        let expected = 5.0 + std::f64::consts::SQRT_2;
        assert!((field.distance_to(Cell::new(3, 4)).unwrap() - expected).abs() < 1e-12);
    }

    #[test]
    fn square_caps_include_all_corners_at_both_ends() {
        let horizontal = grid_with_closed_edges(3, 3, &[(Cell::new(1, 0), Cell::new(1, 1))]);
        let vertical = grid_with_closed_edges(3, 3, &[(Cell::new(0, 1), Cell::new(1, 1))]);
        let delta = 1e-8;
        for (maze, left, right, top, bottom) in [
            (&horizontal, 120.0, 264.0, 120.0, 136.0),
            (&vertical, 120.0, 136.0, 120.0, 264.0),
        ] {
            assert_eq!(maze.scale(), 128.0);
            assert_eq!(maze.wall_thickness(), 16.0);
            for (x, sign_x) in [(left, -1.0), (right, 1.0)] {
                for (y, sign_y) in [(top, -1.0), (bottom, 1.0)] {
                    assert!(maze.hit_wall(x, y));
                    assert!(!maze.hit_wall(x + sign_x * delta, y));
                    assert!(!maze.hit_wall(x, y + sign_y * delta));
                }
            }
        }
    }

    #[test]
    fn outer_walls_are_closed_and_open_passages_have_no_wall() {
        let maze = grid_with_closed_edges(2, 2, &[]);
        let query: &dyn WallHitQuery = &maze;
        let cell = maze.scale();
        let middle = cell / 2.0;
        let edge = cell * 2.0;
        assert_eq!(maze.wall_segments().len(), 8);
        assert_eq!(maze.wall_thickness(), 22.0);
        assert_eq!(
            maze.cell_center(Cell::new(0, 0)),
            Some(Point::new(middle, middle))
        );
        assert!(query.hit_wall(-11.0, middle));
        assert!(query.hit_wall(edge + 11.0, middle));
        assert!(query.hit_wall(middle, -11.0));
        assert!(query.hit_wall(middle, edge + 11.0));
        assert!(!query.hit_wall(-11.000_001, middle));
        assert!(!query.hit_wall(middle, edge + 11.000_001));
        assert!(!query.hit_wall(cell, middle));
        assert!(!query.hit_wall(middle, cell));
        assert!(!query.hit_wall(f64::NAN, 0.0));
        assert!(!query.hit_wall(f64::INFINITY, 0.0));
    }

    #[test]
    fn zero_width_walls_hit_the_centerline_only() {
        let maze = Maze::from_passages(1, 30, &[]).unwrap();
        let y = maze.scale() / 2.0;
        assert_eq!(maze.wall_thickness(), 0.0);
        assert!(maze.hit_wall(0.0, y));
        assert!(!maze.hit_wall(1e-8, y));
    }

    #[test]
    fn spatial_walls_match_linear_scan_exactly() {
        let mut rng = SplitMix64::new(0x5A1E_5EED);
        for (width, height) in [(4, 4), (11, 7), (16, 16), (64, 1)] {
            let maze = Maze::generate(
                MazeOptions {
                    width,
                    height,
                    open_dead_ends: false,
                },
                &mut rng,
            )
            .unwrap();
            let half = maze.wall_thickness() / 2.0;
            let span_x = f64::from(width) * maze.scale();
            let span_y = f64::from(height) * maze.scale();
            for _ in 0..2000 {
                let x = rng.rand_01() * (span_x + 40.0) - 20.0;
                let y = rng.rand_01() * (span_y + 40.0) - 20.0;
                let pt = Point::new(x, y);
                let expected_logical = maze.walls.iter().any(|w| w.bounds(half).contains(pt));
                assert_eq!(maze.logical_walls().hit_wall(x, y), expected_logical);
                let expected_drawn = maze.drawn_walls.iter().any(|w| w.bounds(half).contains(pt));
                assert_eq!(maze.drawn_walls().hit_wall(x, y), expected_drawn);
            }
            for _ in 0..500 {
                let from = Point::new(
                    rng.rand_01() * (span_x + 20.0) - 10.0,
                    rng.rand_01() * (span_y + 20.0) - 10.0,
                );
                let delta = Point::new(
                    (rng.rand_01() - 0.5) * maze.scale() * 4.0,
                    (rng.rand_01() - 0.5) * maze.scale() * 4.0,
                );
                let mut expected: Option<SegmentEntry> = None;
                for w in maze.walls.iter() {
                    let Some(entry) = w.bounds(half).segment_entry(from, delta) else {
                        continue;
                    };
                    if entry.time < 0.0 {
                        continue;
                    }
                    expected = Some(match expected {
                        Some(prev) if (entry.time - prev.time).abs() <= 1e-12 => SegmentEntry {
                            time: entry.time.min(prev.time),
                            x: entry.x || prev.x,
                            y: entry.y || prev.y,
                        },
                        Some(prev) if prev.time < entry.time => prev,
                        _ => entry,
                    });
                }
                assert_eq!(maze.logical_walls().first_entry(from, delta), expected);
            }
            for _ in 0..500 {
                let center = Point::new(
                    rng.rand_01() * (span_x + 20.0) - 10.0,
                    rng.rand_01() * (span_y + 20.0) - 10.0,
                );
                let half_ext = rng.rand_01() * maze.scale() * 0.4;
                let expected_clear = !maze.walls.iter().any(|w| {
                    let aabb = w.bounds(half);
                    center.x + half_ext >= aabb.min.x
                        && center.x - half_ext <= aabb.max.x
                        && center.y + half_ext >= aabb.min.y
                        && center.y - half_ext <= aabb.max.y
                });
                assert_eq!(maze.box_clear(center, half_ext), expected_clear);
            }
        }
    }

    #[test]
    fn custom_map_spec_builds_validates_and_roundtrips_json() {
        let json = r#"{
            "id": "crossroads",
            "name": "十字竞技场",
            "author": "modder",
            "tags": ["symmetrical", "2p"],
            "meta": { "version": 1, "verified": true },
            "width": 4,
            "height": 3,
            "passages": [
                [0, 0, 1, 0], [1, 0, 2, 0], [2, 0, 3, 0],
                [0, 0, 0, 1], [3, 0, 3, 1],
                [0, 1, 1, 1], [1, 1, 2, 1], [2, 1, 3, 1],
                [1, 1, 1, 2], [2, 1, 2, 2], [1, 2, 2, 2]
            ],
            "spawns": [[0, 0], [3, 0]],
            "no_crate_cells": [[0, 0], [3, 0]]
        }"#;
        let spec = CustomMapSpec::from_json_str(json).unwrap();
        assert_eq!((spec.width, spec.height), (4, 3));
        assert_eq!(spec.passages.len(), 11);
        assert_eq!(spec.spawns, vec![Cell::new(0, 0), Cell::new(3, 0)]);
        assert_eq!(spec.no_crate_cells, vec![Cell::new(0, 0), Cell::new(3, 0)]);

        let maze = spec.build_maze().unwrap();
        assert_eq!(maze.dimensions(), (4, 3));
        assert!(maze.has_passage(Cell::new(0, 0), Cell::new(1, 0)));
        assert!(!maze.has_passage(Cell::new(1, 0), Cell::new(1, 1)));

        let serialized = spec.to_json_string();
        assert_eq!(CustomMapSpec::from_json_str(&serialized).unwrap(), spec);

        // Bounds validation
        assert_eq!(
            CustomMapSpec {
                width: 1,
                height: 4,
                passages: vec![],
                spawns: vec![],
                no_crate_cells: vec![],
            }
            .build_maze(),
            Err(MazeError::InvalidDimensions { width: 1, height: 4 })
        );
        assert_eq!(
            CustomMapSpec {
                width: 33,
                height: 4,
                passages: vec![],
                spawns: vec![],
                no_crate_cells: vec![],
            }
            .build_maze(),
            Err(MazeError::GridTooLarge)
        );
        assert_eq!(
            CustomMapSpec {
                width: 3,
                height: 3,
                passages: vec![],
                spawns: vec![Cell::new(3, 0)],
                no_crate_cells: vec![],
            }
            .build_maze(),
            Err(MazeError::InvalidCell(Cell::new(3, 0)))
        );
        assert!(CustomMapSpec::from_json_str(r#"{"width":3,"height":3,"passages":[[0,0,2,0]]}"#).is_err());
    }
}
