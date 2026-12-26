//! Groups dots by area, so far away ones can push as if they were one dot.
//!
//! This is the Barnes–Hut method. It makes the time grow a little faster than
//! the number of dots, not with its square.

use crate::layout::Vec2;

const NONE: u32 = u32::MAX;
/// A square pushes as one dot if it looks smaller than this, as a part of its
/// distance, squared.
const FAR: f32 = 0.81;
/// Dots closer than this don't push any harder.
const CLOSEST: f32 = 1.;
/// Dots that need more levels than this share a square.
const DEEPEST: u32 = 24;

#[derive(Clone, Copy)]
struct Square {
    /// The first of its four parts, which follow each other. 0 if it has none.
    parts: u32,
    /// The first dot in it, if it has no parts.
    dot: u32,
    count: f32,
    /// The middle of its dots.
    middle: Vec2,
    width: f32,
}

#[derive(Default)]
pub(crate) struct Quadtree {
    squares: Vec<Square>,
    /// The next dot in the same square.
    next: Vec<u32>,
    stack: Vec<u32>,
}

impl Quadtree {
    pub(crate) fn build(&mut self, dots: &[Vec2]) {
        self.squares.clear();
        self.next.clear();
        self.next.resize(dots.len(), NONE);
        let (mut low, mut high) = ([f32::MAX; 2], [f32::MIN; 2]);
        for dot in dots {
            for axis in 0..2 {
                low[axis] = low[axis].min(dot[axis]);
                high[axis] = high[axis].max(dot[axis]);
            }
        }
        let width = (high[0] - low[0]).max(high[1] - low[1]).max(1.);
        self.add_square(width);
        for (index, dot) in (0_u32..).zip(dots) {
            self.insert(index, *dot, low, width, dots);
        }
        self.sum(dots);
    }

    fn add_square(&mut self, width: f32) {
        self.squares.push(Square {
            parts: 0,
            dot: NONE,
            count: 0.,
            middle: [0.; 2],
            width,
        });
    }

    fn insert(&mut self, index: u32, dot: Vec2, mut low: Vec2, mut width: f32, dots: &[Vec2]) {
        /// Goes to the part of a square that a dot is in.
        fn part(dot: Vec2, low: &mut Vec2, half: f32) -> u32 {
            let mut part = 0;
            for axis in 0..2 {
                if dot[axis] >= low[axis] + half {
                    low[axis] += half;
                    part |= 1 << axis;
                }
            }
            part
        }

        let mut at = 0_usize;
        for depth in 0.. {
            let Square {
                parts, dot: other, ..
            } = self.squares[at];
            if parts == 0 {
                if other == NONE || depth == DEEPEST {
                    self.next[index as usize] = other;
                    self.squares[at].dot = index;
                    return;
                }
                // Split it, and move the dot that was here down one level.
                let first = self.squares.len();
                for _ in 0..4 {
                    self.add_square(width / 2.);
                }
                let place = part(dots[other as usize], &mut low.clone(), width / 2.);
                self.squares[first + place as usize].dot = other;
                // There are at most a few squares for each dot.
                self.squares[at].parts = first as u32;
                self.squares[at].dot = NONE;
            }
            width /= 2.;
            at = (self.squares[at].parts + part(dot, &mut low, width)) as usize;
        }
    }

    /// Works out the middle of every square. Parts come after what they are in.
    fn sum(&mut self, dots: &[Vec2]) {
        for at in (0..self.squares.len()).rev() {
            let square = self.squares[at];
            let (mut count, mut sum) = (0., [0.; 2]);
            let mut add = |weight: f32, middle: Vec2| {
                count += weight;
                sum[0] += middle[0] * weight;
                sum[1] += middle[1] * weight;
            };
            if square.parts == 0 {
                let mut dot = square.dot;
                while dot != NONE {
                    add(1., dots[dot as usize]);
                    dot = self.next[dot as usize];
                }
            } else {
                let first = square.parts as usize;
                for part in &self.squares[first..first + 4] {
                    add(part.count, part.middle);
                }
            }
            if count > 0. {
                self.squares[at].count = count;
                self.squares[at].middle = [sum[0] / count, sum[1] / count];
            }
        }
    }

    /// How hard and in what direction the others push a dot.
    pub(crate) fn push_on(&mut self, index: usize, dots: &[Vec2]) -> Vec2 {
        let at = dots[index];
        let mut push = [0.; 2];
        let mut add = |other: Vec2, count: f32, seed: usize| {
            let mut line = [at[0] - other[0], at[1] - other[1]];
            if line == [0.; 2] {
                // Two dots in one place need some direction to go in.
                let angle = (index * 7 + seed * 13) as f32;
                let away = if index > seed { 0.001 } else { -0.001 };
                line = [angle.cos() * away, angle.sin() * away];
            }
            let square = line[0] * line[0] + line[1] * line[1];
            let square = if square < CLOSEST {
                (CLOSEST * square).sqrt()
            } else {
                square
            };
            push[0] += line[0] * count / square;
            push[1] += line[1] * count / square;
        };
        self.stack.clear();
        self.stack.push(0);
        while let Some(next) = self.stack.pop() {
            let square = &self.squares[next as usize];
            if square.count == 0. {
                continue;
            }
            let line = [at[0] - square.middle[0], at[1] - square.middle[1]];
            let distance = line[0] * line[0] + line[1] * line[1];
            if square.parts != 0 && square.width * square.width < FAR * distance {
                add(square.middle, square.count, 0);
            } else if square.parts != 0 {
                self.stack.extend(square.parts..square.parts + 4);
            } else {
                let mut dot = square.dot;
                while dot != NONE {
                    if dot as usize != index {
                        add(dots[dot as usize], 1., dot as usize);
                    }
                    dot = self.next[dot as usize];
                }
            }
        }
        push
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn exact(index: usize, dots: &[Vec2]) -> Vec2 {
        let mut push = [0.; 2];
        for (other, dot) in dots.iter().enumerate() {
            if other != index {
                let line = [dots[index][0] - dot[0], dots[index][1] - dot[1]];
                let square = line[0] * line[0] + line[1] * line[1];
                push[0] += line[0] / square;
                push[1] += line[1] / square;
            }
        }
        push
    }

    #[test]
    fn the_push_is_close_to_adding_up_every_pair() {
        let dots: Vec<Vec2> = (0..500)
            .map(|index| {
                let index = index as f32;
                [(index * 37.7) % 911., (index * index * 3.1) % 703.]
            })
            .collect();
        let mut tree = Quadtree::default();
        tree.build(&dots);
        let (mut wrong, mut total) = (0., 0.);
        for index in 0..dots.len() {
            let [x, y] = tree.push_on(index, &dots);
            let [right_x, right_y] = exact(index, &dots);
            wrong += (x - right_x).hypot(y - right_y);
            total += right_x.hypot(right_y);
        }
        assert!(wrong / total < 0.08, "off by {}", wrong / total);
    }

    #[test]
    fn many_dots_in_one_place_are_pushed_in_different_directions() {
        let dots = vec![[5., 5.]; 100];
        let mut tree = Quadtree::default();
        tree.build(&dots);
        let pushes: Vec<_> = (0..100).map(|index| tree.push_on(index, &dots)).collect();
        assert!(pushes.iter().flatten().all(|push| push.is_finite()));
        assert!(pushes.iter().any(|push| push[0] > 0.));
        assert!(pushes.iter().any(|push| push[0] < 0.));
    }
}
