//! Which part of the graph is in view.

use crate::layout::Vec2;

const FARTHEST: f32 = 0.02;
const CLOSEST: f32 = 8.;
/// Fitting a small graph doesn't zoom in further than this.
const CLOSEST_FIT: f32 = 1.2;
/// Empty space around a graph that fits, in pixels.
const MARGIN: f32 = 48.;

#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Camera {
    /// The point of the graph in the middle of the view.
    center: Vec2,
    /// Pixels for each unit of the graph.
    pub zoom: f32,
}

impl Default for Camera {
    fn default() -> Self {
        Self {
            center: [0.; 2],
            zoom: 1.,
        }
    }
}

impl Camera {
    /// Where a point of the graph is in a view of this size.
    pub(crate) fn to_view(self, at: Vec2, size: Vec2) -> Vec2 {
        [0, 1].map(|axis| (at[axis] - self.center[axis]) * self.zoom + size[axis] / 2.)
    }

    pub(crate) fn to_graph(self, at: Vec2, size: Vec2) -> Vec2 {
        [0, 1].map(|axis| (at[axis] - size[axis] / 2.) / self.zoom + self.center[axis])
    }

    /// Moves the graph by some pixels.
    pub(crate) fn pan(&mut self, by: Vec2) {
        for axis in 0..2 {
            self.center[axis] -= by[axis] / self.zoom;
        }
    }

    /// Zooms while the point at `at` stays where it is.
    pub(crate) fn zoom_at(&mut self, at: Vec2, size: Vec2, by: f32) {
        let before = self.to_graph(at, size);
        self.zoom = (self.zoom * by).clamp(FARTHEST, CLOSEST);
        let after = self.to_graph(at, size);
        for axis in 0..2 {
            self.center[axis] += before[axis] - after[axis];
        }
    }

    /// Shows all of the points.
    pub(crate) fn fit(&mut self, points: &[Vec2], size: Vec2) {
        let (mut low, mut high) = ([f32::MAX; 2], [f32::MIN; 2]);
        for point in points {
            for axis in 0..2 {
                low[axis] = low[axis].min(point[axis]);
                high[axis] = high[axis].max(point[axis]);
            }
        }
        if points.is_empty() {
            return;
        }
        self.center = [0, 1].map(|axis| f32::midpoint(low[axis], high[axis]));
        let zoom = |axis: usize| {
            let space = (size[axis] - 2. * MARGIN).max(size[axis] / 2.);
            space / (high[axis] - low[axis]).max(1.)
        };
        self.zoom = zoom(0).min(zoom(1)).clamp(FARTHEST, CLOSEST_FIT);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SIZE: Vec2 = [800., 600.];

    fn is_near(a: Vec2, b: Vec2) -> bool {
        (a[0] - b[0]).hypot(a[1] - b[1]) < 0.01
    }

    #[test]
    fn zooming_keeps_the_point_under_the_pointer() {
        let mut camera = Camera::default();
        camera.pan([30., -80.]);
        let pointer = [100., 500.];
        let before = camera.to_graph(pointer, SIZE);
        camera.zoom_at(pointer, SIZE, 2.5);
        assert!(is_near(camera.to_graph(pointer, SIZE), before));
        assert!(is_near(camera.to_view(before, SIZE), pointer));
        for _ in 0..100 {
            camera.zoom_at(pointer, SIZE, 0.5);
        }
        assert_eq!(camera.zoom, FARTHEST);
    }

    #[test]
    fn fitting_shows_every_point() {
        let points = [[-3_000., 10.], [500., 900.], [0., -4_000.]];
        let mut camera = Camera::default();
        camera.fit(&points, SIZE);
        for point in points {
            let [x, y] = camera.to_view(point, SIZE);
            assert!((40.0..760.).contains(&x) && (40.0..560.).contains(&y));
        }
        // One dot is not blown up to fill the view.
        camera.fit(&points[..1], SIZE);
        assert_eq!(camera.zoom, CLOSEST_FIT);
        assert!(is_near(camera.to_view(points[0], SIZE), [400., 300.]));
    }
}
