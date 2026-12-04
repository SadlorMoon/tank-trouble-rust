use tank_core::{Cell, DeadEndPenalties, DistanceField, Maze};

const DIRECTIONS: [(i32, i32); 8] = [
    (0, -1),
    (1, 0),
    (0, 1),
    (-1, 0),
    (1, -1),
    (1, 1),
    (-1, 1),
    (-1, -1),
];
const OPENING_DIRECTIONS: [(i32, i32); 8] = [
    (-1, 1),
    (1, 1),
    (-1, -1),
    (1, -1),
    (-1, 0),
    (1, 0),
    (0, -1),
    (0, 1),
];

pub(crate) struct Navigation {
    maze: Maze,
    width: usize,
    penalties: DeadEndPenalties,
    fields: Vec<Option<DistanceField>>,
}

impl Navigation {
    pub(crate) fn new(maze: &Maze) -> Self {
        let (width, height) = maze.dimensions();
        let width = width as usize;
        let height = height as usize;
        Self {
            maze: maze.clone(),
            width,
            penalties: maze.dead_end_penalties(5),
            fields: vec![None; width * height],
        }
    }

    pub(crate) fn matches(&self, maze: &Maze) -> bool {
        std::ptr::eq(self.maze.wall_segments(), maze.wall_segments())
    }

    #[inline]
    fn cell_index(&self, cell: Cell) -> usize {
        cell.y as usize * self.width + cell.x as usize
    }

    pub(crate) fn distance(&mut self, from: Cell, to: Cell) -> Option<f64> {
        self.field(to).distance_to(from)
    }

    fn field(&mut self, target: Cell) -> &DistanceField {
        let idx = self.cell_index(target);
        if self.fields[idx].is_none() {
            self.fields[idx] = Some(
                self.maze
                    .distances_from(target)
                    .expect("AI cells come from the maze"),
            );
        }
        self.fields[idx].as_ref().expect("distance field populated")
    }

    pub(crate) fn path_to(&mut self, maze: &Maze, start: Cell, target: Cell) -> Vec<Cell> {
        let idx = self.cell_index(target);
        self.field(target);
        let field = self.fields[idx].as_ref().expect("distance field populated");
        let mut path = vec![start];
        let mut current = start;
        while let Some(remaining) = field.distance_to(current) {
            let next = neighbors(maze, current)
                .filter_map(|(cell, step)| {
                    let rest = field.distance_to(cell)?;
                    (rest < remaining).then_some((cell, step + rest + self.penalty(cell, 0.18)))
                })
                .min_by(|a, b| a.1.total_cmp(&b.1));
            let Some((cell, _)) = next else { break };
            path.push(cell);
            current = cell;
        }
        path
    }

    /// The opening backtracks down the source distance field. The original
    /// action stack contains the destination and excludes the starting cell.
    pub(crate) fn opening_path(&mut self, maze: &Maze, start: Cell, target: Cell) -> Vec<Cell> {
        let field = self.field(start);
        let Some(mut remaining) = field.distance_to(target) else {
            return Vec::new();
        };
        let mut path = vec![target];
        let mut current = target;
        while current != start {
            let next = neighbors_in_order(maze, current, OPENING_DIRECTIONS)
                .filter_map(|(cell, _)| {
                    let rest = field.distance_to(cell)?;
                    (rest < remaining).then_some((cell, rest))
                })
                .min_by(|a, b| a.1.total_cmp(&b.1));
            let Some((cell, rest)) = next else {
                return Vec::new();
            };
            if cell != start {
                path.push(cell);
            }
            current = cell;
            remaining = rest;
        }
        path.reverse();
        path
    }

    pub(crate) fn escape(
        &mut self,
        maze: &Maze,
        start: Cell,
        sources: &[Cell],
        steps: usize,
    ) -> Vec<Cell> {
        for &source in sources {
            self.field(source);
        }
        let score = |cell: Cell| {
            let distance: f64 = sources
                .iter()
                .filter_map(|&source| {
                    self.fields[self.cell_index(source)]
                        .as_ref()
                        .and_then(|f| f.distance_to(cell))
                })
                .sum();
            (distance - self.penalty(cell, 0.45), distance)
        };
        let mut current = start;
        let mut path = vec![start];
        for _ in 0..steps {
            let current_score = score(current);
            let next = neighbors(maze, current)
                .map(|(cell, _)| (cell, score(cell)))
                .filter(|(cell, next)| !path.contains(cell) && next.1 > current_score.1)
                .max_by(|a, b| a.1 .0.total_cmp(&b.1 .0));
            let Some((cell, _)) = next else { break };
            path.push(cell);
            current = cell;
        }
        path
    }

    pub(crate) fn laika_escape(
        &mut self,
        maze: &Maze,
        start: Cell,
        sources: &[Cell],
        steps: usize,
        avoid_dead_ends: bool,
    ) -> Vec<Cell> {
        for &source in sources {
            self.field(source);
        }
        let score = |cell: Cell| {
            sources
                .iter()
                .filter_map(|&source| {
                    self.fields[self.cell_index(source)]
                        .as_ref()
                        .and_then(|f| f.distance_to(cell))
                })
                .sum::<f64>()
                - self.penalty(cell, f64::from(u8::from(avoid_dead_ends)))
        };
        let mut path = Vec::with_capacity(steps);
        let mut current = start;
        for _ in 0..steps {
            let mut best = (current, score(current));
            for (cell, _) in neighbors_in_order(maze, current, OPENING_DIRECTIONS) {
                let grade = score(cell);
                if grade > best.1 {
                    best = (cell, grade);
                }
            }
            path.push(best.0);
            if best.0 == current {
                break;
            }
            current = best.0;
        }
        path
    }

    #[inline]
    fn penalty(&self, cell: Cell, weight: f64) -> f64 {
        f64::from(self.penalties.penalty_at(cell).unwrap_or(0)) * weight
    }
}

fn neighbors(maze: &Maze, from: Cell) -> impl Iterator<Item = (Cell, f64)> + '_ {
    neighbors_in_order(maze, from, DIRECTIONS)
}

fn neighbors_in_order(
    maze: &Maze,
    from: Cell,
    directions: [(i32, i32); 8],
) -> impl Iterator<Item = (Cell, f64)> + '_ {
    directions.into_iter().filter_map(move |(dx, dy)| {
        let to = Cell::new(
            from.x.checked_add_signed(dx)?,
            from.y.checked_add_signed(dy)?,
        );
        if dx == 0 || dy == 0 {
            return maze.has_passage(from, to).then_some((to, 1.0));
        }
        let x = Cell::new(to.x, from.y);
        let y = Cell::new(from.x, to.y);
        (maze.has_passage(from, x)
            && maze.has_passage(from, y)
            && maze.has_passage(x, to)
            && maze.has_passage(y, to))
        .then_some((to, std::f64::consts::SQRT_2))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn route_uses_a_diagonal_only_when_all_four_edges_are_open() {
        let [a, b, c, d] = [
            Cell::new(0, 0),
            Cell::new(1, 0),
            Cell::new(0, 1),
            Cell::new(1, 1),
        ];
        let edges = [(a, b), (a, c), (b, d), (c, d)];
        let open = Maze::from_passages(2, 2, &edges).unwrap();
        let closed = Maze::from_passages(2, 2, &edges[..3]).unwrap();
        assert_eq!(Navigation::new(&open).path_to(&open, a, d), [a, d]);
        assert_eq!(Navigation::new(&closed).path_to(&closed, a, d), [a, b, d]);
    }

    #[test]
    fn escape_prefers_the_open_loop_over_an_equally_distant_dead_end() {
        let ring = [
            Cell::new(0, 0),
            Cell::new(1, 0),
            Cell::new(2, 0),
            Cell::new(2, 1),
            Cell::new(2, 2),
            Cell::new(1, 2),
            Cell::new(0, 2),
            Cell::new(0, 1),
        ];
        let start = ring[1];
        let dead_end = Cell::new(1, 1);
        let edges: Vec<_> = ring
            .into_iter()
            .zip(ring.into_iter().cycle().skip(1))
            .chain(std::iter::once((start, dead_end)))
            .collect();
        let maze = Maze::from_passages(3, 3, &edges).unwrap();
        let mut nav = Navigation::new(&maze);
        assert_eq!(nav.distance(start, dead_end), Some(1.0));
        assert_eq!(nav.distance(start, ring[0]), Some(1.0));
        let escape = nav.escape(&maze, start, &[start], 1);
        assert!(escape[1] == ring[0] || escape[1] == ring[2]);
    }
}
