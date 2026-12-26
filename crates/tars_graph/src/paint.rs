//! Draws dots, lines, arrows and names.
//!
//! Every shape is a small picture that the graphics card stretches and turns.
//! With 10,000 lines this is five times faster than drawing paths, which are
//! worked out anew for each frame.

use gpui::{
    Bounds, DecorationRun, Hsla, LineLayout, Pixels, SharedString, TextAlign, TextRun,
    TransformationMatrix, Window, point, px, size,
};
use tars_core::Color;

use crate::{layout::Vec2, view::GraphView};

/// The size of the picture of a line, in pixels.
const LINE_LENGTH: f32 = 256.;
const LINE_HEIGHT: f32 = 16.;
/// The ends of that picture are clear. Pictures lie next to each other in the
/// memory of the graphics card, and a solid edge would show up on its neighbour.
const LINE_END: f32 = 2.;
/// At most this many names are drawn, for the dots with the most links.
const MOST_NAMES: usize = 400;
const LONGEST_NAME: usize = 40;
/// How much of a colour is left when something else is highlighted.
const DIMMED: f32 = 0.2;
const SMALLEST_DOT: f32 = 1.5;

/// Colours, chosen by the owner of the graph.
#[derive(Debug, Clone, PartialEq)]
pub struct GraphStyle {
    pub background: Hsla,
    pub line: Hsla,
    /// Dots, lines and names that belong to the one under the pointer.
    pub highlight: Hsla,
    pub page: Hsla,
    pub tag: Hsla,
    pub missing: Hsla,
    pub file: Hsla,
    pub text: Hsla,
    /// In the order of [`Color::ALL`].
    pub tints: [Hsla; 9],
}

impl GraphStyle {
    pub(crate) const fn tint(&self, color: Color) -> Hsla {
        self.tints[color as usize]
    }

    /// A colour as it looks when it is dimmed. It stays opaque, so lines don't
    /// show through dots.
    pub(crate) fn dimmed(&self, color: Hsla) -> Hsla {
        self.background.blend(color.opacity(DIMMED))
    }
}

/// A picture that can be stretched over any place in the window.
struct Picture {
    name: SharedString,
    svg: String,
    /// Its width and height in pixels.
    size: Vec2,
}

impl Picture {
    /// Draws the picture with its left top corner at `corner`, and its top and
    /// left sides along `right` and `down`. All in device pixels.
    fn paint(
        &self,
        corner: Vec2,
        right: Vec2,
        down: Vec2,
        color: Hsla,
        window: &mut Window,
        cx: &gpui::App,
    ) -> gpui::Result<()> {
        let [width, height] = self.size.map(|side| (side * window.scale_factor()).round());
        let place = TransformationMatrix {
            rotation_scale: [
                [right[0] / width, down[0] / height],
                [right[1] / width, down[1] / height],
            ],
            translation: corner,
        };
        window.paint_svg(
            Bounds::new(
                point(px(0.), px(0.)),
                size(px(self.size[0]), px(self.size[1])),
            ),
            self.name.clone(),
            Some(self.svg.as_bytes()),
            place,
            color,
            cx,
        )
    }

    /// A line across the picture. Its edges fade over one pixel when the picture
    /// is `width + 1` pixels high, which makes it smooth at every angle.
    fn line(width: f32) -> Self {
        let edge = 1. / (width + 1.);
        let end = 1. - edge;
        let stop = |at: f32, opacity: u8| {
            format!("<stop offset='{at}' stop-color='#fff' stop-opacity='{opacity}'/>")
        };
        Self {
            name: format!("tars-graph/line-{width}").into(),
            svg: format!(
                "<svg xmlns='http://www.w3.org/2000/svg' width='{LINE_LENGTH}' height='{LINE_HEIGHT}'>\
                 <linearGradient id='g' x1='0' y1='0' x2='0' y2='1'>{}{}{}{}</linearGradient>\
                 <rect x='{LINE_END}' width='{}' height='{LINE_HEIGHT}' fill='url(#g)'/></svg>",
                stop(0., 0),
                stop(edge, 1),
                stop(end, 1),
                stop(1., 0),
                LINE_LENGTH - LINE_END * 2.
            ),
            size: [LINE_LENGTH, LINE_HEIGHT],
        }
    }

    /// A circle that fills the picture, except for one half pixel around it.
    fn dot(side: f32) -> Self {
        let middle = side / 2.;
        Self {
            name: format!("tars-graph/dot-{side}").into(),
            svg: format!(
                "<svg xmlns='http://www.w3.org/2000/svg' width='{side}' height='{side}'>\
                 <circle cx='{middle}' cy='{middle}' r='{}' fill='#fff'/></svg>",
                middle - 0.5
            ),
            size: [side, side],
        }
    }

    /// An arrow head that points right.
    fn arrow() -> Self {
        Self {
            name: "tars-graph/arrow".into(),
            svg: "<svg xmlns='http://www.w3.org/2000/svg' width='8' height='8'>\
                  <path d='M0.5 0.5 L7.5 4 L0.5 7.5 Z' fill='#fff'/></svg>"
                .into(),
            size: [8., 8.],
        }
    }
}

/// The sizes of dots that have a picture of their own. The next larger one is
/// used, because shrinking a picture a lot makes it rough.
struct Dots([Picture; 6]);

impl Dots {
    fn new() -> Self {
        Self([4., 8., 16., 32., 64., 128.].map(Picture::dot))
    }

    fn paint(
        &self,
        at: Vec2,
        radius: f32,
        color: Hsla,
        window: &mut Window,
        cx: &gpui::App,
    ) -> gpui::Result<()> {
        let scale = window.scale_factor();
        // Pictures hold twice as many dots as the screen has in the same place.
        let fits = |picture: &&Picture| picture.size[0] * scale >= radius;
        let picture = self.0.iter().find(fits).unwrap_or(&self.0[5]);
        let half = radius * picture.size[0] / (picture.size[0] - 1.);
        picture.paint(
            [at[0] - half, at[1] - half],
            [half * 2., 0.],
            [0., half * 2.],
            color,
            window,
            cx,
        )
    }
}

/// What the pointer does to the colours.
struct Highlight {
    /// Whether each dot keeps its colour.
    is_on: Vec<bool>,
    /// The dot under the pointer.
    main: usize,
}

impl GraphView {
    /// The half width of a dot in pixels.
    pub(crate) fn radius(&self, node: usize) -> f32 {
        let incoming = self.graph.nodes[node].incoming;
        let radius = (4. * (1. + incoming as f32).sqrt()).min(36.);
        // Zooming changes dots less than distances, so they can still be seen
        // from far away.
        (radius * self.display.dot_size * self.camera.zoom.sqrt()).max(SMALLEST_DOT)
    }

    fn highlight(&self) -> Option<Highlight> {
        let main = self.pointed()?;
        let mut is_on = vec![false; self.graph.nodes.len()];
        is_on[main] = true;
        for other in self.graph.neighbors(main) {
            is_on[*other as usize] = true;
        }
        Some(Highlight { is_on, main })
    }

    fn dot_color(&self, node: usize) -> Hsla {
        use crate::data::NodeKey;
        let style = &self.style;
        let node_data = &self.graph.nodes[node];
        if self.graph.center == Some(node) {
            return style.highlight;
        }
        match (&node_data.key, node_data.color) {
            (_, Some(color)) => style.tint(color),
            (NodeKey::Page(_), None) => style.page,
            (NodeKey::Tag(_), None) => style.tag,
            (NodeKey::Missing(_), None) => style.missing,
            (NodeKey::File(_), None) => style.file,
        }
    }

    /// How visible names are at this zoom, from 0 to 1.
    fn name_opacity(&self) -> f32 {
        (self.camera.zoom.log2() + 1.2 + self.display.text_fade).clamp(0., 1.)
    }

    pub(crate) fn paint(
        &mut self,
        bounds: Bounds<Pixels>,
        window: &mut Window,
        cx: &mut gpui::App,
    ) {
        let shown = self.shown();
        let view = [f32::from(bounds.size.width), f32::from(bounds.size.height)];
        let origin = [f32::from(bounds.origin.x), f32::from(bounds.origin.y)];
        let points: Vec<Vec2> = self.positions[..shown]
            .iter()
            .map(|at| {
                let [x, y] = self.camera.to_view(*at, view);
                [x + origin[0], y + origin[1]]
            })
            .collect();
        let highlight = self.highlight();
        let painted = self
            .paint_lines(&points, bounds, highlight.as_ref(), window, cx)
            .and_then(|()| self.paint_dots(&points, bounds, highlight.as_ref(), window, cx))
            .and_then(|()| self.paint_names(&points, bounds, highlight.as_ref(), window, cx));
        if let Err(error) = painted {
            tracing::error!("could not draw the graph: {error:#}");
        }
    }

    fn paint_lines(
        &self,
        points: &[Vec2],
        bounds: Bounds<Pixels>,
        highlight: Option<&Highlight>,
        window: &mut Window,
        cx: &gpui::App,
    ) -> gpui::Result<()> {
        let scale = window.scale_factor();
        let width = (self.display.line_width * scale).max(0.25);
        // Thinner lines than one pixel are drawn fainter instead.
        let (width, faint) = (width.max(1.), width.min(1.));
        let height = width + 1.;
        let line = Picture::line(width);
        let arrow = Picture::arrow();
        let arrow_length = if self.display.arrows {
            (3. + 3. * self.display.line_width) * self.camera.zoom.sqrt().clamp(0.4, 1.5) * scale
        } else {
            0.
        };
        let [left, top, right, bottom] = edges(bounds);
        let draw = |is_main: bool, window: &mut Window| {
            for data in &self.graph.lines {
                let (from, to) = (data.from as usize, data.to as usize);
                if from >= points.len() || to >= points.len() {
                    continue;
                }
                let touches = highlight.is_some_and(|on| on.main == from || on.main == to);
                if touches != is_main {
                    continue;
                }
                let (a, b) = (points[from], points[to]);
                if a[0].max(b[0]) < left
                    || a[0].min(b[0]) > right
                    || a[1].max(b[1]) < top
                    || a[1].min(b[1]) > bottom
                {
                    continue;
                }
                let color = match highlight {
                    Some(_) if touches => self.style.highlight,
                    Some(_) => self.style.line.opacity(DIMMED),
                    None => self.style.line,
                };
                let color = color.opacity(faint);
                let along = [(b[0] - a[0]) * scale, (b[1] - a[1]) * scale];
                let length = along[0].hypot(along[1]);
                if length < 0.5 {
                    continue;
                }
                let forward = [along[0] / length, along[1] / length];
                let down = [-forward[1] * height, forward[0] * height];
                // The clear ends of the picture go past both dots.
                let past = along.map(|part| part * LINE_END / (LINE_LENGTH - LINE_END * 2.));
                let start = [0, 1].map(|axis| a[axis] * scale - past[axis] - down[axis] / 2.);
                let whole = [along[0] + past[0] * 2., along[1] + past[1] * 2.];
                line.paint(start, whole, down, color, window, cx)?;
                let mut head = |at: Vec2, node: usize, direction: Vec2| {
                    let back = self.radius(node) * scale + arrow_length;
                    if arrow_length == 0. || length < back {
                        return Ok(());
                    }
                    let side = [-direction[1] * arrow_length, direction[0] * arrow_length];
                    let corner = [0, 1]
                        .map(|axis| at[axis] * scale - direction[axis] * back - side[axis] / 2.);
                    let forward = direction.map(|part| part * arrow_length);
                    arrow.paint(corner, forward, side, color, window, cx)
                };
                head(b, to, forward)?;
                if data.both_ways {
                    head(a, from, forward.map(|part| -part))?;
                }
            }
            Ok(())
        };
        window.paint_layer(|window| draw(false, window))?;
        match highlight {
            Some(_) => window.paint_layer(|window| draw(true, window)),
            None => Ok(()),
        }
    }

    fn paint_dots(
        &self,
        points: &[Vec2],
        bounds: Bounds<Pixels>,
        highlight: Option<&Highlight>,
        window: &mut Window,
        cx: &gpui::App,
    ) -> gpui::Result<()> {
        let scale = window.scale_factor();
        let dots = Dots::new();
        let [left, top, right, bottom] = edges(bounds);
        window.paint_layer(|window| {
            for (node, at) in points.iter().enumerate() {
                let radius = self.radius(node);
                if at[0] + radius < left
                    || at[0] - radius > right
                    || at[1] + radius < top
                    || at[1] - radius > bottom
                {
                    continue;
                }
                let color = match highlight {
                    Some(on) if on.main == node => self.style.highlight,
                    Some(on) if !on.is_on[node] => self.style.dimmed(self.dot_color(node)),
                    Some(_) | None => self.dot_color(node),
                };
                let at = at.map(|part| part * scale);
                dots.paint(at, radius * scale, color, window, cx)?;
            }
            Ok(())
        })
    }

    fn paint_names(
        &mut self,
        points: &[Vec2],
        bounds: Bounds<Pixels>,
        highlight: Option<&Highlight>,
        window: &mut Window,
        cx: &mut gpui::App,
    ) -> gpui::Result<()> {
        let opacity = self.name_opacity();
        if opacity == 0. && highlight.is_none() && self.graph.center.is_none() {
            return Ok(());
        }
        let size = window.rem_size() * 0.75;
        let height = size * 1.4;
        if self.name_size != size {
            self.name_size = size;
            self.names.fill(None);
        }
        let [left, top, right, bottom] = edges(bounds);
        let mut drawn = 0;
        window.paint_layer(|window| {
            for index in 0..self.by_size.len() {
                let node = self.by_size[index] as usize;
                let Some([x, y]) = points.get(node).copied() else {
                    continue;
                };
                // Wide enough for the longest name to stick into the view.
                if x < left - 200. || x > right + 200. || y < top - 60. || y > bottom {
                    continue;
                }
                let is_main = self.graph.center == Some(node);
                let opacity = match highlight {
                    Some(on) if on.is_on[node] => 1.,
                    Some(_) => opacity * DIMMED,
                    None if is_main => 1.,
                    None => opacity,
                };
                if opacity < 0.02 {
                    continue;
                }
                let below = y + self.radius(node) + 3.;
                let color = self.style.text.opacity(opacity);
                let name = self.name(node, window);
                let run = DecorationRun {
                    len: u32::try_from(name.len()).unwrap_or(u32::MAX),
                    color,
                    background_color: None,
                    underline: None,
                    strikethrough: None,
                };
                let start = point(px(x) - name.width() / 2., px(below));
                LineLayout::paint(
                    name,
                    start,
                    height,
                    TextAlign::Left,
                    None,
                    &[run],
                    window,
                    cx,
                )?;
                drawn += 1;
                if drawn == MOST_NAMES {
                    break;
                }
            }
            Ok(())
        })
    }

    fn name(&mut self, node: usize, window: &Window) -> &gpui::ShapedLine {
        let size = self.name_size;
        let label = &self.graph.nodes[node].label;
        self.names[node].get_or_insert_with(|| {
            let mut text: String = label
                .chars()
                .take(LONGEST_NAME)
                .map(|char| if char.is_control() { ' ' } else { char })
                .collect();
            if label.chars().nth(LONGEST_NAME).is_some() {
                text.push('…');
            }
            let run = TextRun {
                len: text.len(),
                font: window.text_style().font(),
                color: gpui::black(),
                background_color: None,
                underline: None,
                strikethrough: None,
            };
            window
                .text_system()
                .shape_line(text.into(), size, &[run], None)
        })
    }
}

fn edges(bounds: Bounds<Pixels>) -> [f32; 4] {
    [
        bounds.left().into(),
        bounds.top().into(),
        bounds.right().into(),
        bounds.bottom().into(),
    ]
}
