//! Moves dots until linked ones are close and the rest are apart.
//!
//! Every dot pushes the others away, every line pulls its ends together and
//! everything is pulled to the middle. The movement starts hot and cools down.
//! This is how d3-force and most graph drawings work.
//!
//! This module must not use GPUI, so it can run on any thread.

use crate::{
    data::{Graph, NodeKey},
    quadtree::Quadtree,
    settings::GraphSettings,
};

pub(crate) type Vec2 = [f32; 2];

/// Below this the dots stay where they are. It takes 300 steps to get there.
const COLD: f32 = 0.001;
const COOLING: f32 = 0.0228;
/// How hot it stays while something is being dragged or added.
const BUSY: f32 = 0.3;
/// The part of a dot's speed that is left after a step.
const DRIFT: f32 = 0.6;
/// The angle between dots placed one after another in a spiral.
const GOLDEN_ANGLE: f32 = 2.399_963;

/// How strongly the dots move.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Forces {
    center: f32,
    repel: f32,
    link: f32,
    distance: f32,
}

impl From<&GraphSettings> for Forces {
    fn from(settings: &GraphSettings) -> Self {
        Self {
            center: settings.center.clamp(0., 1.) * 0.2,
            repel: settings.repel.clamp(0., 20.) * 30.,
            link: settings.link.clamp(0., 1.),
            distance: settings.distance.clamp(1., 1_000.),
        }
    }
}

/// What the user is doing to the dots during a step.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Input {
    pub forces: Forces,
    /// The dots after this many are not there yet.
    pub shown: usize,
    /// A dot that is held at a point.
    pub held: Option<(usize, Vec2)>,
    /// Whether to keep moving.
    pub busy: bool,
}

struct Spring {
    a: u32,
    b: u32,
    strength: f32,
    /// How much of the pull moves `b`. A dot with many lines moves less.
    share: f32,
}

pub(crate) struct Simulation {
    positions: Vec<Vec2>,
    speeds: Vec<Vec2>,
    springs: Vec<Spring>,
    tree: Quadtree,
    heat: f32,
    shown: usize,
}

impl Simulation {
    pub(crate) fn new(graph: &Graph, positions: Vec<Vec2>, heat: f32) -> Self {
        let count = |node: u32| graph.neighbors(node as usize).len().max(1) as f32;
        let springs = graph
            .lines
            .iter()
            .map(|line| {
                let (a, b) = (count(line.from), count(line.to));
                Spring {
                    a: line.from,
                    b: line.to,
                    strength: 1. / a.min(b),
                    share: a / (a + b),
                }
            })
            .collect();
        Self {
            speeds: vec![[0.; 2]; positions.len()],
            shown: positions.len(),
            positions,
            springs,
            tree: Quadtree::default(),
            heat,
        }
    }

    pub(crate) fn positions(&self) -> &[Vec2] {
        &self.positions
    }

    pub(crate) fn warm_up(&mut self, heat: f32) {
        self.heat = self.heat.max(heat);
    }

    pub(crate) fn is_still(&self) -> bool {
        self.heat < COLD
    }

    /// Moves every dot one step.
    pub(crate) fn step(&mut self, input: &Input) {
        self.show(input.shown);
        let goal = if input.busy { BUSY } else { 0. };
        self.heat += (goal - self.heat) * COOLING;
        self.pull_links(&input.forces);
        self.push_apart(&input.forces);
        let center = input.forces.center * self.heat;
        for index in 0..self.shown {
            for axis in 0..2 {
                let speed = &mut self.speeds[index][axis];
                *speed = (*speed - self.positions[index][axis] * center) * DRIFT;
                self.positions[index][axis] += *speed;
            }
        }
        if let Some((node, at)) = input.held
            && node < self.positions.len()
        {
            self.positions[node] = at;
            self.speeds[node] = [0.; 2];
        }
    }

    /// Puts each new dot beside one that it is linked to.
    fn show(&mut self, shown: usize) {
        let shown = shown.min(self.positions.len());
        for spring in &self.springs {
            let (a, b) = (spring.a as usize, spring.b as usize);
            for (new, old) in [(a, b), (b, a)] {
                if (self.shown..shown).contains(&new) && old < self.shown {
                    self.positions[new] = beside(self.positions[old], new);
                    self.speeds[new] = [0.; 2];
                }
            }
        }
        self.shown = shown;
    }

    fn pull_links(&mut self, forces: &Forces) {
        for spring in &self.springs {
            let (a, b) = (spring.a as usize, spring.b as usize);
            if a >= self.shown || b >= self.shown {
                continue;
            }
            // Where the ends will be, which stops them from swinging.
            let ahead =
                |index: usize, axis: usize| self.positions[index][axis] + self.speeds[index][axis];
            let mut line = [ahead(b, 0) - ahead(a, 0), ahead(b, 1) - ahead(a, 1)];
            if line == [0.; 2] {
                line = beside([0.; 2], b);
            }
            let length = line[0].hypot(line[1]);
            let pull =
                (length - forces.distance) / length * self.heat * spring.strength * forces.link;
            for axis in 0..2 {
                self.speeds[b][axis] -= line[axis] * pull * spring.share;
                self.speeds[a][axis] += line[axis] * pull * (1. - spring.share);
            }
        }
    }

    fn push_apart(&mut self, forces: &Forces) {
        let positions = &self.positions[..self.shown];
        self.tree.build(positions);
        let push = forces.repel * self.heat;
        for (index, speed) in self.speeds[..self.shown].iter_mut().enumerate() {
            let [x, y] = self.tree.push_on(index, positions);
            speed[0] += x * push;
            speed[1] += y * push;
        }
    }
}

/// A point close to another, in a direction that differs for each dot.
fn beside(at: Vec2, node: usize) -> Vec2 {
    let angle = node as f32 * GOLDEN_ANGLE;
    [at[0] + angle.cos() * 10., at[1] + angle.sin() * 10.]
}

/// Where each dot starts. Known ones stay, new ones go beside a neighbour that
/// has a place, and the rest form a spiral.
pub(crate) fn place(graph: &Graph, known: impl Fn(&NodeKey) -> Option<Vec2>) -> Vec<Vec2> {
    let old: Vec<_> = graph.nodes.iter().map(|node| known(&node.key)).collect();
    old.iter()
        .enumerate()
        .map(|(index, at)| {
            at.or_else(|| {
                let mut neighbors = graph.neighbors(index).iter();
                let near = neighbors.find_map(|other| old[*other as usize])?;
                Some(beside(near, index))
            })
            .unwrap_or_else(|| {
                let angle = index as f32 * GOLDEN_ANGLE;
                let radius = 20. * (index as f32 + 0.5).sqrt();
                [radius * angle.cos(), radius * angle.sin()]
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use jiff::Timestamp;
    use tars_core::PageId;

    use super::*;
    use crate::data::{GraphPage, GraphSource, GraphTarget};

    fn graph(count: usize, links: &[(usize, usize)]) -> Graph {
        let mut pages: Vec<_> = (0..count)
            .map(|index| GraphPage {
                page: PageId::new(),
                title: index.to_string().into(),
                created: Timestamp::from_second(i64::try_from(index).unwrap()).unwrap(),
                tags: Vec::new(),
                files: Vec::new(),
                links: Vec::new(),
                hidden: false,
            })
            .collect();
        for (from, to) in links {
            let to = GraphTarget::Page(pages[*to].page);
            pages[*from].links.push(to);
        }
        let source = GraphSource {
            pages,
            ..GraphSource::default()
        };
        Graph::new(&source, &GraphSettings::default())
    }

    fn input(shown: usize) -> Input {
        Input {
            forces: Forces::from(&GraphSettings::default()),
            shown,
            held: None,
            busy: false,
        }
    }

    fn settle(simulation: &mut Simulation, input: &Input) {
        for _ in 0..400 {
            simulation.step(input);
        }
    }

    fn distance(simulation: &Simulation, a: usize, b: usize) -> f32 {
        let [a, b] = [simulation.positions[a], simulation.positions[b]];
        (a[0] - b[0]).hypot(a[1] - b[1])
    }

    #[test]
    fn linked_dots_end_up_closer_than_others() {
        // Two groups of four that are not linked to each other.
        let links = [(0, 1), (0, 2), (0, 3), (4, 5), (4, 6), (4, 7)];
        let graph = graph(8, &links);
        let mut simulation = Simulation::new(&graph, place(&graph, |_| None), 1.);
        settle(&mut simulation, &input(8));
        assert!(simulation.is_still());
        for (a, b) in links {
            let linked = distance(&simulation, a, b);
            assert!((50.0..200.).contains(&linked), "{linked}");
            assert!(linked < distance(&simulation, a, (b + 4) % 8));
        }
    }

    #[test]
    fn dots_in_one_place_come_apart() {
        let graph = graph(50, &[(0, 1)]);
        let mut simulation = Simulation::new(&graph, vec![[0.; 2]; 50], 1.);
        settle(&mut simulation, &input(50));
        for a in 0..50 {
            for b in 0..a {
                assert!(distance(&simulation, a, b) > 10., "{a} and {b}");
            }
        }
    }

    #[test]
    fn a_held_dot_stays_under_the_pointer_and_keeps_the_rest_moving() {
        let graph = graph(3, &[(0, 1), (1, 2)]);
        let mut simulation = Simulation::new(&graph, place(&graph, |_| None), 0.);
        let held = Input {
            held: Some((0, [500., 0.])),
            busy: true,
            ..input(3)
        };
        settle(&mut simulation, &held);
        assert_eq!(simulation.positions[0], [500., 0.]);
        assert!(!simulation.is_still());
        assert!(simulation.positions[1][0] > 200., "its neighbour followed");
        // Let go, it drifts back to the middle and everything stops.
        settle(&mut simulation, &input(3));
        assert!(simulation.is_still());
        assert!(simulation.positions[0][0] < 400.);
    }

    #[test]
    fn dots_that_are_not_there_yet_do_not_push() {
        let graph = graph(3, &[(0, 1), (0, 2)]);
        let places = vec![[0., 0.], [100., 0.], [0., 1.]];
        let mut simulation = Simulation::new(&graph, places, 0.1);
        simulation.step(&input(2));
        assert_eq!(simulation.positions[2], [0., 1.]);
        assert!(simulation.positions[0][1].abs() < 0.001);
        // When it appears, it starts beside the page that it is linked to.
        simulation.step(&input(3));
        assert!(distance(&simulation, 0, 2) < 60.);
    }

    #[test]
    fn a_changed_graph_keeps_known_dots_in_place() {
        let graph = graph(3, &[(0, 1)]);
        let known = graph.nodes[0].key.clone();
        let places = place(&graph, |key| (*key == known).then_some([300., 40.]));
        assert_eq!(places[0], [300., 40.]);
        let [x, y] = places[1];
        assert!((x - 300.).hypot(y - 40.) < 11.);
    }

    /// `cargo test --release -p tars_graph -- --ignored --nocapture`
    #[test]
    #[ignore = "measures speed"]
    #[expect(clippy::print_stdout, reason = "the result is for the terminal")]
    fn a_step_with_5000_dots_is_fast() {
        let links: Vec<_> = (1..5_000)
            .flat_map(|index| [(index, index / 7), (index, index * 31 % 5_000)])
            .collect();
        let graph = graph(5_000, &links);
        let mut simulation = Simulation::new(&graph, place(&graph, |_| None), 1.);
        let input = input(5_000);
        let mut times: Vec<_> = (0..300)
            .map(|_| {
                let start = std::time::Instant::now();
                simulation.step(&input);
                start.elapsed()
            })
            .collect();
        times.sort_unstable();
        println!(
            "{} lines: middle {:?}, slowest {:?}",
            graph.lines.len(),
            times[150],
            times[299]
        );
        assert!(times[150].as_millis() < 16);
    }
}
