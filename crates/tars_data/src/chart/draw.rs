//! Draws a chart as an SVG, and knows what is where in it. The window, PNG
//! files and SVG files all show this same drawing.

use std::{f64::consts::TAU, fmt::Write as _};

use tars_core::Color;

use super::{Chart, ChartColors, ChartData, ChartGrid, ChartKind};
use crate::{GroupKey, NumberFormat};

/// These differ enough from their neighbours for people who are colour-blind,
/// in this order.
const LIGHT: [u32; 8] = [
    0x25_7d_e0, 0xf4_72_30, 0x00_b8_94, 0xf2_a6_00, 0xee_7f_ac, 0x00_8a_17, 0x6a_4c_e2, 0xec_46_47,
];
const DARK: [u32; 8] = [
    0x33_8c_ed, 0xe7_66_24, 0x00_a8_88, 0xd2_8e_05, 0xe2_4d_8b, 0x0a_ac_23, 0x98_87_ef, 0xeb_62_63,
];
/// The rest is not told apart by colour.
const LIGHT_REST: u32 = 0x9a_9a_9a;
const DARK_REST: u32 = 0x7d_7d_7d;
const LIGHT_BROWN: u32 = 0x9c_6b_47;
const DARK_BROWN: u32 = 0xb0_7f_5a;

const TEXT: f32 = 12.;
/// Between a mark and the text next to it.
const SPACE: f32 = 8.;
const BAR: f32 = 24.;
/// The least height of a horizontal bar with the space around it.
const LINE: f32 = 26.;
const GAP: f32 = 2.;
const LEGEND_LINE: f32 = 20.;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ChartInk {
    pub is_dark: bool,
    /// What the chart is drawn on.
    pub surface: u32,
    /// Whether the surface is part of the drawing, as it should be in a file.
    pub is_filled: bool,
}

#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct ChartBox {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

impl ChartBox {
    fn contains(&self, x: f32, y: f32) -> bool {
        (self.x..self.x + self.width).contains(&x) && (self.y..self.y + self.height).contains(&y)
    }
}

/// What is at some place in a chart.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChartSpot {
    /// A bar, point or slice, or only one split of it.
    Part { part: usize, split: Option<usize> },
    /// Everything together.
    Total,
    /// The name of a split, or of a part of a donut.
    Legend(usize),
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Area {
    Box(ChartBox),
    Slice {
        x: f32,
        y: f32,
        inner: f32,
        outer: f32,
        from: f64,
        to: f64,
    },
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct ChartDrawing {
    pub svg: String,
    pub width: f32,
    pub height: f32,
    /// The space of each part, over all of its splits. Empty for a donut.
    pub bands: Vec<ChartBox>,
    /// The first one that fits is the one in front.
    areas: Vec<(Area, ChartSpot)>,
}

impl ChartDrawing {
    pub fn spot_at(&self, x: f32, y: f32) -> Option<ChartSpot> {
        let is_there = |area: &Area| match *area {
            Area::Box(area) => area.contains(x, y),
            Area::Slice {
                x: middle,
                y: center,
                inner,
                outer,
                from,
                to,
            } => {
                let (dx, dy) = (x - middle, y - center);
                let far = dx.hypot(dy);
                // Clockwise from the top.
                let angle = f64::from(dx).atan2(f64::from(-dy)).rem_euclid(TAU);
                (inner..=outer).contains(&far) && (from..to).contains(&angle)
            }
        };
        let found = self.areas.iter().find(|(area, _)| is_there(area));
        found.map(|(_, spot)| *spot)
    }

    /// The boxes that can be clicked, for tests.
    pub fn boxes(&self) -> impl Iterator<Item = (ChartBox, ChartSpot)> {
        self.areas.iter().filter_map(|(area, spot)| match area {
            Area::Box(area) => Some((*area, *spot)),
            Area::Slice { .. } => None,
        })
    }
}

/// About how wide text is. The font can't be asked here.
fn width_of(text: &str, size: f32) -> f32 {
    let widths = text.chars().map(|char| match char {
        'i' | 'l' | 'j' | '.' | ',' | ' ' | '\'' | '|' | ':' | ';' | '!' => 0.29,
        'f' | 't' | 'r' | 'I' | '(' | ')' | '-' | '/' => 0.38,
        'm' | 'w' | 'M' | 'W' | '%' | '@' => 0.9,
        'A'..='Z' | '&' => 0.67,
        _ if char.is_ascii() => 0.55,
        '\u{1100}'..='\u{11ff}' | '\u{2e80}'..='\u{9fff}' | '\u{ac00}'..='\u{d7af}' => 1.,
        '\u{1f000}'..='\u{1faff}' => 1.3,
        _ => 0.62,
    });
    widths.sum::<f32>() * size
}

/// Shortens text until it fits. Empty if not even one letter does.
fn fit(text: &str, width: f32, size: f32) -> String {
    if width_of(text, size) <= width {
        return text.to_owned();
    }
    let mut left = width - width_of("…", size);
    let mut out = String::new();
    for char in text.chars() {
        left -= width_of(char.encode_utf8(&mut [0; 4]), size);
        if left < 0. {
            break;
        }
        out.push(char);
    }
    let kept = out.trim_end();
    if kept.is_empty() {
        String::new()
    } else {
        format!("{kept}…")
    }
}

fn mix(color: u32, other: u32, share: f32) -> u32 {
    let part = |shift: u32| {
        let (a, b) = ((color >> shift) & 255, (other >> shift) & 255);
        let mixed = a as f32 * (1. - share) + b as f32 * share;
        (mixed.round() as u32).min(255) << shift
    };
    part(16) | part(8) | part(0)
}

fn color_of(color: Color, is_dark: bool) -> u32 {
    let slot = match color {
        Color::Grey => return if is_dark { DARK_REST } else { LIGHT_REST },
        Color::Brown => return if is_dark { DARK_BROWN } else { LIGHT_BROWN },
        Color::Blue => 0,
        Color::Orange => 1,
        Color::Yellow => 3,
        Color::Pink => 4,
        Color::Green => 5,
        Color::Purple => 6,
        Color::Red => 7,
    };
    if is_dark { DARK[slot] } else { LIGHT[slot] }
}

/// Round numbers from below the least to above the most.
fn ticks(least: f64, most: f64, count: f32, is_whole: bool) -> Vec<f64> {
    let span = if most > least { most - least } else { 1. };
    let rough = span / f64::from(count.max(1.));
    let power = 10_f64.powf(rough.log10().floor());
    let steps = [1., 2., 5., 10.];
    let step = steps.iter().find(|step| **step * power >= rough);
    let mut step = step.unwrap_or(&10.) * power;
    if is_whole {
        step = step.max(1.);
    }
    let first = (least / step - 1e-9).ceil() as i64;
    let first = if least < 0. && (first as f64 * step) > least {
        first - 1
    } else {
        first
    };
    let mut out = vec![first as f64 * step];
    // Bounded, so that no number can make this go on.
    for index in 1..=40 {
        // Even without any values there are two ends.
        if out.len() > 1 && out.last().is_none_or(|last| *last >= most - step * 1e-9) {
            break;
        }
        out.push((first + index) as f64 * step);
    }
    out
}

struct Canvas<'a> {
    chart: &'a Chart,
    data: &'a ChartData,
    ink: ChartInk,
    out: ChartDrawing,
}

#[derive(Clone, Copy)]
enum Side {
    Start,
    Middle,
    End,
}

/// Where the values of a chart are.
struct Axis {
    ticks: Vec<f64>,
    /// The place of the first tick and of the last one.
    from: f32,
    to: f32,
}

impl Axis {
    fn at(&self, value: f64) -> f32 {
        let (Some(first), Some(last)) = (self.ticks.first(), self.ticks.last()) else {
            return self.from;
        };
        let share = if last > first {
            (value - first) / (last - first)
        } else {
            0.
        };
        self.from + (self.to - self.from) * share as f32
    }
}

impl Canvas<'_> {
    fn text_color(&self) -> u32 {
        if self.ink.is_dark {
            0xe8_e8_e8
        } else {
            0x22_22_22
        }
    }

    fn muted(&self) -> u32 {
        if self.ink.is_dark {
            0xa3_a3_a3
        } else {
            0x66_66_66
        }
    }

    fn grid_color(&self) -> u32 {
        mix(self.ink.surface, self.text_color(), 0.12)
    }

    fn slot(&self, index: usize) -> u32 {
        let (colors, rest) = if self.ink.is_dark {
            (DARK, DARK_REST)
        } else {
            (LIGHT, LIGHT_REST)
        };
        colors.get(index).copied().unwrap_or(rest)
    }

    /// Darker for the first ones.
    fn shade(&self, color: Color, index: usize, count: usize) -> u32 {
        let share = index as f32 / count.max(2) as f32;
        let color = color_of(color, self.ink.is_dark);
        mix(color, self.ink.surface, share * 0.7)
    }

    /// For rows without a value. Paler than an option that is grey.
    fn empty_color(&self) -> u32 {
        let grey = color_of(Color::Grey, self.ink.is_dark);
        mix(grey, self.ink.surface, 0.55)
    }

    fn part_color(&self, part: usize) -> u32 {
        let count = self.data.parts.len();
        let is_donut = self.chart.kind == ChartKind::Donut;
        match self.chart.style.colors {
            ChartColors::Colorful => self.slot(part),
            ChartColors::One(color) if is_donut => self.shade(color, part, count),
            ChartColors::One(color) => color_of(color, self.ink.is_dark),
            ChartColors::Auto => {
                let has_colors = self.data.parts.iter().any(|part| part.color.is_some());
                match self.data.parts.get(part).and_then(|part| part.color) {
                    Some(color) => color_of(color, self.ink.is_dark),
                    None if has_colors => self.empty_color(),
                    None if is_donut => self.slot(part),
                    None => self.slot(0),
                }
            }
        }
    }

    fn split_color(&self, split: usize) -> u32 {
        let splits = &self.data.splits;
        let is_split = splits.len() > 1 || splits.first().is_some_and(|one| one.key.is_some());
        match self.chart.style.colors {
            ChartColors::One(color) => self.shade(color, split, splits.len()),
            ChartColors::Colorful | ChartColors::Auto if !is_split => self.slot(0),
            ChartColors::Colorful => self.slot(split),
            ChartColors::Auto => match splits.get(split).and_then(|split| split.color) {
                Some(color) => color_of(color, self.ink.is_dark),
                None if splits.iter().any(|split| split.color.is_some()) => self.empty_color(),
                None => self.slot(split),
            },
        }
    }

    fn is_split(&self) -> bool {
        self.data.splits.iter().any(|split| split.key.is_some())
    }

    fn mark_color(&self, part: usize, split: usize) -> u32 {
        if self.is_split() {
            self.split_color(split)
        } else {
            self.part_color(part)
        }
    }

    fn push(&mut self, text: std::fmt::Arguments<'_>) {
        // Writing to a string can't fail.
        self.out.svg.write_fmt(text).ok();
    }

    fn text(&mut self, text: &str, x: f32, y: f32, side: Side, look: (f32, u32, u16)) {
        if text.is_empty() {
            return;
        }
        let (size, color, weight) = look;
        let side = match side {
            Side::Start => "start",
            Side::Middle => "middle",
            Side::End => "end",
        };
        self.push(format_args!(
            r##"<text x="{x:.1}" y="{y:.1}" font-size="{size}" fill="#{color:06x}" font-weight="{weight}" text-anchor="{side}">"##
        ));
        for char in text.chars() {
            match char {
                '&' => self.out.svg.push_str("&amp;"),
                '<' => self.out.svg.push_str("&lt;"),
                '>' => self.out.svg.push_str("&gt;"),
                // Not allowed in XML.
                char if char.is_control() => self.out.svg.push(' '),
                char => self.out.svg.push(char),
            }
        }
        self.out.svg.push_str("</text>");
    }

    fn rect(&mut self, area: ChartBox, color: u32) {
        let ChartBox {
            x,
            y,
            width,
            height,
        } = area;
        self.push(format_args!(
            r##"<rect x="{x:.1}" y="{y:.1}" width="{width:.1}" height="{height:.1}" fill="#{color:06x}"/>"##
        ));
    }

    fn line(&mut self, from: (f32, f32), to: (f32, f32), color: u32) {
        let ((x1, y1), (x2, y2)) = (from, to);
        self.push(format_args!(
            r##"<path d="M{x1:.1} {y1:.1}L{x2:.1} {y2:.1}" stroke="#{color:06x}" stroke-width="1" fill="none"/>"##
        ));
    }

    /// A bar that is round at the end away from zero.
    fn bar(&mut self, area: ChartBox, round: Option<Edge>, color: u32) {
        let radius = 4_f32.min(area.width / 2.).min(area.height / 2.);
        let Some(edge) = round.filter(|_| radius >= 0.5) else {
            return self.rect(area, color);
        };
        let ChartBox {
            x,
            y,
            width,
            height,
        } = area;
        let (right, bottom) = (x + width, y + height);
        let r = radius;
        let path = match edge {
            Edge::Top => format!(
                "M{x:.1} {bottom:.1}V{:.1}Q{x:.1} {y:.1} {:.1} {y:.1}H{:.1}Q{right:.1} {y:.1} {right:.1} {:.1}V{bottom:.1}Z",
                y + r,
                x + r,
                right - r,
                y + r
            ),
            Edge::Bottom => format!(
                "M{x:.1} {y:.1}V{:.1}Q{x:.1} {bottom:.1} {:.1} {bottom:.1}H{:.1}Q{right:.1} {bottom:.1} {right:.1} {:.1}V{y:.1}Z",
                bottom - r,
                x + r,
                right - r,
                bottom - r
            ),
            Edge::Right => format!(
                "M{x:.1} {y:.1}H{:.1}Q{right:.1} {y:.1} {right:.1} {:.1}V{:.1}Q{right:.1} {bottom:.1} {:.1} {bottom:.1}H{x:.1}Z",
                right - r,
                y + r,
                bottom - r,
                right - r
            ),
            Edge::Left => format!(
                "M{right:.1} {y:.1}H{:.1}Q{x:.1} {y:.1} {x:.1} {:.1}V{:.1}Q{x:.1} {bottom:.1} {:.1} {bottom:.1}H{right:.1}Z",
                x + r,
                y + r,
                bottom - r,
                x + r
            ),
        };
        self.push(format_args!(r##"<path d="{path}" fill="#{color:06x}"/>"##));
    }

    fn area(&mut self, area: ChartBox, spot: ChartSpot) {
        self.out.areas.push((Area::Box(area), spot));
    }

    /// The names of the colours, in lines from the top. Returns their height.
    fn legend(&mut self, names: &[(String, u32)], left: f32, top: f32, right: f32) -> f32 {
        let (mut x, mut y) = (left, top);
        for (index, (name, color)) in names.iter().enumerate() {
            let name = fit(name, (right - left - 24.).min(180.), TEXT);
            let width = 16. + width_of(&name, TEXT) + 14.;
            if x > left && x + width > right {
                x = left;
                y += LEGEND_LINE;
            }
            // Three lines are enough to tell colours apart.
            if y > top + LEGEND_LINE * 2.5 {
                let rest = names.len() - index;
                self.text(
                    &format!("and {rest} more"),
                    left,
                    y + 12.,
                    Side::Start,
                    (TEXT, self.muted(), 400),
                );
                return y + LEGEND_LINE - top;
            }
            self.push(format_args!(
                r##"<rect x="{x:.1}" y="{:.1}" width="10" height="10" rx="2.5" fill="#{color:06x}"/>"##,
                y + 3.
            ));
            let look = (TEXT, self.text_color(), 400);
            self.text(&name, x + 16., y + 12., Side::Start, look);
            let area = ChartBox {
                x: x - 4.,
                y: y - 2.,
                width: width - 2.,
                height: LEGEND_LINE,
            };
            self.area(area, ChartSpot::Legend(index));
            x += width;
        }
        y + LEGEND_LINE - top
    }

    fn split_names(&self) -> Vec<(String, u32)> {
        let splits = self.data.splits.iter().enumerate();
        splits
            .map(|(index, split)| (split.name.to_string(), self.split_color(index)))
            .collect()
    }

    /// The least and the most of all bars or points, with zero between them.
    fn range(&self) -> (f64, f64) {
        let mut range = (0_f64, 0_f64);
        let is_line = self.chart.kind == ChartKind::Line;
        for part in &self.data.parts {
            if self.chart.adds_up() && !is_line {
                let sum = |sign: f64| {
                    let values = part.values.iter().filter(|value| **value * sign > 0.);
                    values.sum::<f64>()
                };
                range = (range.0.min(sum(-1.)), range.1.max(sum(1.)));
            } else {
                for value in &part.values {
                    range = (range.0.min(*value), range.1.max(*value));
                }
            }
        }
        range
    }

    fn tick_names(&self, ticks: &[f64]) -> Vec<String> {
        let most = ticks.iter().fold(0_f64, |most, tick| most.max(tick.abs()));
        let is_long = most >= 10_000.;
        let format = &self.data.format;
        ticks
            .iter()
            .map(|tick| short_number(*tick, format, is_long))
            .collect()
    }

    fn vertical(&mut self, width: f32, height: f32) {
        let style = self.chart.style.clone();
        let is_line = self.chart.kind == ChartKind::Line;
        let (least, most) = self.range();
        let mut top = 4.;
        if self.is_split() && style.legend {
            top += self.legend(&self.split_names(), 4., top, width - 4.) + 4.;
        }
        if style.labels {
            top += 16.;
        }
        let below = 22. + if style.axis_names { 20. } else { 0. };
        let bottom = height - below;
        let count = ((bottom - top) / 56.).clamp(2., 8.);
        let ticks = ticks(least, most, count, self.data.is_whole());
        let names = self.tick_names(&ticks);
        let widest = names.iter().map(|name| width_of(name, TEXT));
        let beside = if style.axis_names { 20. } else { 0. };
        let left = 4. + beside + widest.fold(0., f32::max) + SPACE;
        let right = width - 8.;
        let axis = Axis {
            ticks,
            from: bottom,
            to: top + 8.,
        };
        let zero = axis.at(0.);
        let muted = self.muted();
        for (tick, name) in axis.ticks.clone().into_iter().zip(&names) {
            let y = axis.at(tick);
            if matches!(style.grid, ChartGrid::Horizontal | ChartGrid::Both) && tick != 0. {
                self.line((left, y), (right, y), self.grid_color());
            }
            self.text(name, left - SPACE, y + 4., Side::End, (TEXT, muted, 400));
        }
        let parts = self.data.parts.len().max(1);
        let band = (right - left) / parts as f32;
        let middle = |part: usize| left + band * (part as f32 + 0.5);
        if matches!(style.grid, ChartGrid::Vertical | ChartGrid::Both) {
            let every = (28. / band).ceil().max(1.) as usize;
            for part in (0..parts).step_by(every) {
                let x = middle(part);
                self.line((x, top + 8.), (x, bottom), self.grid_color());
            }
        }
        self.line(
            (left, zero),
            (right, zero),
            mix(self.grid_color(), muted, 0.45),
        );

        // Every name if they fit, or else some of them.
        let widest = self
            .data
            .parts
            .iter()
            .map(|part| width_of(&part.name, TEXT));
        let wanted = widest.fold(0., f32::max).min(76.) + 10.;
        let every = if band >= 44. {
            1
        } else {
            (wanted / band).ceil().max(1.) as usize
        };
        for part in (0..self.data.parts.len()).step_by(every) {
            let room = band * every as f32 - 8.;
            let name = fit(&self.data.parts[part].name, room, TEXT);
            let half = width_of(&name, TEXT) / 2.;
            let x = middle(part).min(width - half - 2.).max(half + 2.);
            self.text(&name, x, bottom + 16., Side::Middle, (TEXT, muted, 400));
        }
        if style.axis_names {
            self.axis_names(
                ((left + right) / 2., height - 6.),
                (12., f32::midpoint(top, bottom)),
            );
        }
        self.out.bands = (0..self.data.parts.len())
            .map(|part| ChartBox {
                x: left + band * part as f32,
                y: top,
                width: band,
                height: bottom - top,
            })
            .collect();
        if is_line {
            self.lines(&axis, middle, band, zero);
        } else {
            self.columns(&axis, middle, band);
        }
        for part in 0..self.data.parts.len() {
            let mut area = self.out.bands[part];
            // The name is part of it.
            area.height += 22.;
            self.area(area, ChartSpot::Part { part, split: None });
        }
    }

    fn axis_names(&mut self, below: (f32, f32), beside: (f32, f32)) {
        let look = (TEXT, self.muted(), 400);
        let is_side = self.chart.kind == ChartKind::SideBars;
        let (by, value) = (self.data.by_name.clone(), self.data.value_name.clone());
        let (below_name, beside_name) = if is_side { (value, by) } else { (by, value) };
        self.text(&below_name, below.0, below.1, Side::Middle, look);
        let (x, y) = beside;
        self.push(format_args!(
            r#"<g transform="translate({x:.1} {y:.1}) rotate(-90)">"#
        ));
        self.text(&beside_name, 0., 0., Side::Middle, look);
        self.out.svg.push_str("</g>");
    }

    /// The bars of one part: where each starts and ends, in order.
    fn stack(&self, axis: &Axis, values: &[f64]) -> Vec<(usize, f32, f32, bool)> {
        let (mut up, mut down) = (0., 0.);
        let mut bars = Vec::with_capacity(values.len());
        for (split, value) in values.iter().enumerate().filter(|(_, value)| **value != 0.) {
            let from = if *value > 0. { &mut up } else { &mut down };
            let start = axis.at(*from);
            *from += value;
            bars.push((split, start, axis.at(*from), false));
        }
        // Only the outermost ones have a round end.
        for is_up in [true, false] {
            let last = bars
                .iter_mut()
                .rev()
                .find(|bar| (values[bar.0] > 0.) == is_up);
            if let Some(last) = last {
                last.3 = true;
            }
        }
        bars
    }

    fn columns(&mut self, axis: &Axis, middle: impl Fn(usize) -> f32, band: f32) {
        let stacks = self.chart.adds_up();
        let splits = self.data.splits.len().max(1);
        let data = self.data;
        for (part, one) in data.parts.iter().enumerate() {
            if stacks {
                let width = (band * 0.68).clamp(1., BAR);
                let x = middle(part) - width / 2.;
                for (split, start, end, is_last) in self.stack(axis, &one.values) {
                    let area = column(x, width, start, end, !is_last);
                    let edge = if end < start { Edge::Top } else { Edge::Bottom };
                    let color = self.mark_color(part, split);
                    self.bar(area, is_last.then_some(edge), color);
                    self.area(
                        area,
                        ChartSpot::Part {
                            part,
                            split: Some(split),
                        },
                    );
                }
                let highest: f64 = one.values.iter().filter(|value| **value > 0.).sum();
                self.value_above(one.sum(), middle(part), axis.at(highest), band);
            } else {
                // Averages can't be put on top of each other.
                let room = (band * 0.8 / splits as f32).min(BAR + GAP);
                let width = (room - GAP).max(1.);
                let first = middle(part) - room * splits as f32 / 2.;
                for (split, value) in one.values.iter().enumerate() {
                    let x = first + room * split as f32;
                    let (start, end) = (axis.at(0.), axis.at(*value));
                    let area = column(x, width, start, end, false);
                    let edge = if end < start { Edge::Top } else { Edge::Bottom };
                    let color = self.mark_color(part, split);
                    self.bar(area, Some(edge), color);
                    self.area(
                        area,
                        ChartSpot::Part {
                            part,
                            split: Some(split),
                        },
                    );
                    self.value_above(*value, x + width / 2., end.min(start), room);
                }
            }
        }
    }

    fn value_above(&mut self, value: f64, x: f32, y: f32, room: f32) {
        if !self.chart.style.labels {
            return;
        }
        let text = short_number(value, &self.data.format, value.abs() >= 100_000.);
        // A cut number would be a wrong one.
        if width_of(&text, 11.) <= room + 4. {
            let look = (11., self.text_color(), 500);
            self.text(&text, x, y - 5., Side::Middle, look);
        }
    }

    fn lines(&mut self, axis: &Axis, middle: impl Fn(usize) -> f32, band: f32, zero: f32) {
        let style = self.chart.style.clone();
        let data = self.data;
        let splits = data.splits.len();
        let mut points = Vec::new();
        for split in 0..splits {
            let line: Vec<(f32, f32)> = data
                .parts
                .iter()
                .enumerate()
                .map(|(part, one)| {
                    let value = one.values.get(split).copied().unwrap_or(0.);
                    (middle(part), axis.at(value))
                })
                .collect();
            points.push(line);
        }
        let paths: Vec<String> = points
            .iter()
            .map(|line| line_path(line, style.smooth))
            .collect();
        if style.area {
            for (split, line) in points.iter().enumerate() {
                if let (Some(first), Some(last)) = (line.first(), line.last()) {
                    let color = self.split_color(split);
                    let (path, first, last) = (&paths[split], first.0, last.0);
                    self.push(format_args!(
                        r##"<path d="{path}L{last:.1} {zero:.1}L{first:.1} {zero:.1}Z" fill="#{color:06x}" fill-opacity="0.12"/>"##
                    ));
                }
            }
        }
        for (split, path) in paths.iter().enumerate() {
            let color = self.split_color(split);
            self.push(format_args!(
                r##"<path d="{path}" stroke="#{color:06x}" stroke-width="2" stroke-linejoin="round" stroke-linecap="round" fill="none"/>"##
            ));
        }
        let surface = self.ink.surface;
        let has_dots = band >= 18. || data.parts.len() == 1;
        for (split, line) in points.iter().enumerate() {
            let color = self.split_color(split);
            for (part, (x, y)) in line.iter().enumerate() {
                if has_dots {
                    self.push(format_args!(
                        r##"<circle cx="{x:.1}" cy="{y:.1}" r="4" fill="#{color:06x}" stroke="#{surface:06x}" stroke-width="2"/>"##
                    ));
                }
                let size = 20_f32.min(band.max(8.));
                let area = ChartBox {
                    x: x - size / 2.,
                    y: y - 10.,
                    width: size,
                    height: 20.,
                };
                self.area(
                    area,
                    ChartSpot::Part {
                        part,
                        split: Some(split),
                    },
                );
                let value = data.parts[part].values.get(split).copied();
                self.value_above(value.unwrap_or(0.), *x, y - 4., band);
            }
        }
    }

    /// Bars that go from left to right.
    fn sideways(&mut self, width: f32, height: f32) {
        let style = self.chart.style.clone();
        let (least, most) = self.range();
        let mut top = 4.;
        if self.is_split() && style.legend {
            top += self.legend(&self.split_names(), 4., top, width - 4.) + 4.;
        }
        let below = 22. + if style.axis_names { 20. } else { 0. };
        let bottom = height - below;
        let beside = if style.axis_names { 20. } else { 0. };
        let widest = self
            .data
            .parts
            .iter()
            .map(|part| width_of(&part.name, TEXT));
        let names = widest.fold(0., f32::max).min((width * 0.3).min(200.));
        let left = 4. + beside + names + SPACE;
        let labels = if style.labels { 48. } else { 0. };
        let right = (width - 16. - labels).max(left + 40.);
        let count = ((right - left) / 90.).clamp(2., 8.);
        let axis = Axis {
            ticks: ticks(least, most, count, self.data.is_whole()),
            from: left,
            to: right,
        };
        let muted = self.muted();
        for (tick, name) in axis
            .ticks
            .clone()
            .into_iter()
            .zip(self.tick_names(&axis.ticks))
        {
            let x = axis.at(tick);
            if matches!(style.grid, ChartGrid::Vertical | ChartGrid::Both) && tick != 0. {
                self.line((x, top), (x, bottom), self.grid_color());
            }
            self.text(&name, x, bottom + 16., Side::Middle, (TEXT, muted, 400));
        }
        let data = self.data;
        let band = (bottom - top) / data.parts.len().max(1) as f32;
        let splits = data.splits.len().max(1);
        for (part, one) in data.parts.iter().enumerate() {
            let y = top + band * part as f32;
            let middle = y + band / 2.;
            if matches!(style.grid, ChartGrid::Horizontal | ChartGrid::Both) && part > 0 {
                self.line((left, y), (right, y), self.grid_color());
            }
            let name = fit(&one.name, names, TEXT);
            let look = (TEXT, self.text_color(), 400);
            self.text(&name, left - SPACE, middle + 4., Side::End, look);
            let mut end_of_bars = axis.at(0.);
            let bars: Vec<_> = if self.chart.adds_up() {
                let size = (band * 0.68).clamp(1., BAR);
                let stack = self.stack(&axis, &one.values).into_iter();
                stack
                    .map(|(split, from, to, last)| {
                        (split, from, to, last, middle - size / 2., size)
                    })
                    .collect()
            } else {
                let room = (band * 0.8 / splits as f32).min(BAR + GAP);
                let first = middle - room * splits as f32 / 2.;
                let values = one.values.iter().enumerate();
                values
                    .map(|(split, value)| {
                        let y = first + room * split as f32;
                        let size = (room - GAP).max(1.);
                        (split, axis.at(0.), axis.at(*value), true, y, size)
                    })
                    .collect()
            };
            for (split, start, end, is_last, y, size) in bars {
                let gap = if is_last { 0. } else { GAP };
                let area = ChartBox {
                    x: start.min(end + gap.copysign(start - end)),
                    y,
                    width: ((end - start).abs() - gap).max(1.),
                    height: size,
                };
                let edge = if end < start { Edge::Left } else { Edge::Right };
                let color = self.mark_color(part, split);
                self.bar(area, is_last.then_some(edge), color);
                self.area(
                    area,
                    ChartSpot::Part {
                        part,
                        split: Some(split),
                    },
                );
                end_of_bars = end_of_bars.max(end);
            }
            if style.labels && (self.chart.adds_up() || splits == 1) {
                let value = one.sum();
                let text = short_number(value, &data.format, value.abs() >= 100_000.);
                let look = (11., self.text_color(), 500);
                self.text(&text, end_of_bars + 6., middle + 4., Side::Start, look);
            }
            let band = ChartBox {
                x: 0.,
                y,
                width,
                height: band,
            };
            self.out.bands.push(band);
            self.area(band, ChartSpot::Part { part, split: None });
        }
        let zero = axis.at(0.);
        self.line(
            (zero, top),
            (zero, bottom),
            mix(self.grid_color(), muted, 0.45),
        );
        if style.axis_names {
            self.axis_names(
                ((left + right) / 2., height - 6.),
                (12., f32::midpoint(top, bottom)),
            );
        }
    }

    fn donut(&mut self, width: f32, height: f32) {
        let data = self.data;
        let style = self.chart.style.clone();
        // A slice can't be less than nothing.
        let value = |part: &super::ChartPart| part.sum().max(0.);
        let total: f64 = data.parts.iter().map(value).sum();
        let is_wide = style.legend && width >= 420.;
        let room = if is_wide { width * 0.55 } else { width };
        let mut top = 0.;
        if style.legend && !is_wide {
            let parts = data.parts.iter().enumerate();
            let names: Vec<_> = parts
                .map(|(index, part)| (part.name.to_string(), self.part_color(index)))
                .collect();
            top = self.legend(&names, 4., 4., width - 4.) + 8.;
        }
        let height_left = height - top;
        let outer = (room.min(height_left) / 2. - 10.).max(20.);
        let inner = outer * 0.62;
        let (x, y) = (room / 2., top + height_left / 2.);
        let surface = self.ink.surface;
        let mut from = 0_f64;
        for (part, one) in data.parts.iter().enumerate() {
            if total <= 0. || value(one) <= 0. {
                continue;
            }
            let to = from + value(one) / total * TAU;
            let color = self.part_color(part);
            let path = slice_path((x, y), inner, outer, from, to);
            self.push(format_args!(
                r##"<path d="{path}" fill="#{color:06x}" fill-rule="evenodd" stroke="#{surface:06x}" stroke-width="2"/>"##
            ));
            let area = Area::Slice {
                x,
                y,
                inner,
                outer,
                from,
                to,
            };
            let spot = ChartSpot::Part { part, split: None };
            self.out.areas.push((area, spot));
            let share = value(one) / total;
            if style.labels && share >= 0.05 {
                let angle = f64::midpoint(from, to);
                let far = f64::from(f32::midpoint(inner, outer));
                let at_x = x + (angle.sin() * far) as f32;
                let at_y = y - (angle.cos() * far) as f32;
                let color = readable_on(color);
                let text = percent(share);
                self.text(&text, at_x, at_y + 4., Side::Middle, (11., color, 600));
            }
            from = to;
        }
        if total <= 0. {
            let color = self.grid_color();
            let radius = f32::midpoint(inner, outer);
            let thick = outer - inner;
            self.push(format_args!(
                r##"<circle cx="{x:.1}" cy="{y:.1}" r="{radius:.1}" stroke="#{color:06x}" stroke-width="{thick:.1}" fill="none"/>"##
            ));
        }
        if style.center {
            let text = short_number(data.total, &data.format, data.total.abs() >= 1e6);
            let size = (inner * 0.42)
                .min(inner * 1.6 / width_of(&text, 1.))
                .min(44.);
            let look = (size, self.text_color(), 600);
            self.text(&text, x, y + size * 0.3, Side::Middle, look);
            let name = fit(&data.value_name, inner * 1.5, TEXT);
            let look = (TEXT, self.muted(), 400);
            self.text(&name, x, y + size * 0.3 + 18., Side::Middle, look);
            let area = ChartBox {
                x: x - inner * 0.7,
                y: y - inner * 0.7,
                width: inner * 1.4,
                height: inner * 1.4,
            };
            self.area(area, ChartSpot::Total);
        }
        if is_wide {
            self.donut_names(room + 12., width - 8., height, total);
        }
    }

    /// The parts of a donut beside it, with how large they are.
    fn donut_names(&mut self, left: f32, right: f32, height: f32, total: f64) {
        let data = self.data;
        let most = ((height - 16.) / 24.).floor().max(1.) as usize;
        let shown = if data.parts.len() > most {
            most - 1
        } else {
            data.parts.len()
        };
        let lines = shown + usize::from(shown < data.parts.len());
        let mut y = (height - lines as f32 * 24.) / 2.;
        for (index, part) in data.parts.iter().take(shown).enumerate() {
            let color = self.part_color(index);
            self.push(format_args!(
                r##"<rect x="{left:.1}" y="{:.1}" width="10" height="10" rx="2.5" fill="#{color:06x}"/>"##,
                y + 7.
            ));
            let value = part.sum();
            let share = if total > 0. {
                value.max(0.) / total
            } else {
                0.
            };
            let number = short_number(value, &data.format, value.abs() >= 100_000.);
            let number = format!("{number} · {}", percent(share));
            let room = right - left - 16. - width_of(&number, TEXT) - 12.;
            let name = fit(&part.name, room, TEXT);
            let look = (TEXT, self.text_color(), 400);
            self.text(&name, left + 16., y + 16., Side::Start, look);
            let look = (TEXT, self.muted(), 400);
            self.text(&number, right, y + 16., Side::End, look);
            let area = ChartBox {
                x: left - 4.,
                y,
                width: right - left + 8.,
                height: 24.,
            };
            self.area(area, ChartSpot::Legend(index));
            y += 24.;
        }
        if shown < data.parts.len() {
            let rest = format!("and {} more", data.parts.len() - shown);
            let look = (TEXT, self.muted(), 400);
            self.text(&rest, left + 16., y + 16., Side::Start, look);
        }
    }

    fn number(&mut self, width: f32, height: f32) {
        let text = self.data.format.text(self.data.total);
        let size = 56_f32.min((width - 24.) / width_of(&text, 1.).max(0.1));
        let (x, y) = (width / 2., height / 2.);
        let look = (size, self.text_color(), 600);
        self.text(&text, x, y + size * 0.2, Side::Middle, look);
        let name = fit(&self.data.value_name, width - 24., 14.);
        let look = (14., self.muted(), 400);
        self.text(&name, x, y + size * 0.2 + 28., Side::Middle, look);
        let area = ChartBox {
            x: 0.,
            y: 0.,
            width,
            height,
        };
        self.area(area, ChartSpot::Total);
    }
}

#[derive(Clone, Copy)]
enum Edge {
    Top,
    Bottom,
    Left,
    Right,
}

/// A part of a column, with a gap before the next part above it.
fn column(x: f32, width: f32, start: f32, end: f32, has_next: bool) -> ChartBox {
    let gap = if has_next { GAP } else { 0. };
    let height = ((end - start).abs() - gap).max(1.);
    ChartBox {
        x,
        y: if end < start { start - height } else { start },
        width,
        height,
    }
}

fn percent(share: f64) -> String {
    format!("{:.0}%", share * 100.)
}

/// White or nearly black, whichever can be read on a colour.
fn readable_on(color: u32) -> u32 {
    let part = |shift: u32| f64::from((color >> shift) & 255) / 255.;
    let light = 0.299 * part(16) + 0.587 * part(8) + 0.114 * part(0);
    if light > 0.62 { 0x0b_0b_0b } else { 0xff_ff_ff }
}

/// A number for an axis, such as 20K.
fn short_number(number: f64, format: &NumberFormat, is_short: bool) -> String {
    if !is_short || matches!(format.style, crate::NumberStyle::Percent) {
        return format.text(number);
    }
    let units = [(1e12, "T"), (1e9, "B"), (1e6, "M"), (1e3, "K")];
    let unit = units.iter().find(|(size, _)| number.abs() >= *size);
    let Some((size, letter)) = unit else {
        return format.text(number);
    };
    let short = (number / size * 10.).round() / 10.;
    let sign = match format.style {
        crate::NumberStyle::Currency(currency) => currency.symbol(),
        crate::NumberStyle::Plain | crate::NumberStyle::Commas | crate::NumberStyle::Percent => "",
    };
    let minus = if short < 0. { "-" } else { "" };
    format!("{minus}{sign}{}{letter}", short.abs())
}

/// A line through points. The smooth one never goes above or below them.
fn line_path(points: &[(f32, f32)], is_smooth: bool) -> String {
    let mut path = String::new();
    let Some((first, rest)) = points.split_first() else {
        return path;
    };
    // Writing to a string can't fail, here and below.
    write!(path, "M{:.1} {:.1}", first.0, first.1).ok();
    if !is_smooth || rest.len() < 2 {
        for (x, y) in rest {
            write!(path, "L{x:.1} {y:.1}").ok();
        }
        return path;
    }
    let slopes: Vec<f32> = points
        .windows(2)
        .map(|pair| (pair[1].1 - pair[0].1) / (pair[1].0 - pair[0].0).max(0.01))
        .collect();
    let tangent = |index: usize| {
        let before = index.checked_sub(1).and_then(|index| slopes.get(index));
        match (before, slopes.get(index)) {
            (Some(before), Some(after)) if before * after > 0. => {
                2. * before * after / (before + after)
            }
            (Some(_), Some(_)) => 0.,
            (Some(only), None) | (None, Some(only)) => *only,
            (None, None) => 0.,
        }
    };
    for (index, pair) in points.windows(2).enumerate() {
        let ((x0, y0), (x1, y1)) = (pair[0], pair[1]);
        let third = (x1 - x0) / 3.;
        write!(
            path,
            "C{:.1} {:.1} {:.1} {:.1} {x1:.1} {y1:.1}",
            x0 + third,
            y0 + tangent(index) * third,
            x1 - third,
            y1 - tangent(index + 1) * third,
        )
        .ok();
    }
    path
}

fn slice_path(center: (f32, f32), inner: f32, outer: f32, from: f64, to: f64) -> String {
    let at = |angle: f64, far: f32| {
        let (sin, cos) = angle.sin_cos();
        (center.0 + sin as f32 * far, center.1 - cos as f32 * far)
    };
    // An arc can't end where it starts, so a full circle is two of them.
    let middle = f64::midpoint(from, to);
    let (a, b, c) = (at(from, outer), at(middle, outer), at(to, outer));
    let (d, e, f) = (at(to, inner), at(middle, inner), at(from, inner));
    let is_full = to - from >= TAU - 1e-9;
    // The edge between the two circles would be seen as a line.
    let join = if is_full { "ZM" } else { "L" };
    format!(
        "M{:.2} {:.2}A{outer:.2} {outer:.2} 0 0 1 {:.2} {:.2}A{outer:.2} {outer:.2} 0 0 1 {:.2} {:.2}\
         {join}{:.2} {:.2}A{inner:.2} {inner:.2} 0 0 0 {:.2} {:.2}A{inner:.2} {inner:.2} 0 0 0 {:.2} {:.2}Z",
        a.0, a.1, b.0, b.1, c.0, c.1, d.0, d.1, e.0, e.1, f.0, f.1
    )
}

impl ChartData {
    /// Whether there can't be anything between two whole numbers.
    fn is_whole(&self) -> bool {
        let values = self.parts.iter().flat_map(|part| &part.values);
        self.format.style != crate::NumberStyle::Percent
            && values.into_iter().all(|value| value.fract() == 0.)
    }

    /// The key behind an entry of the legend.
    pub fn legend_key(&self, index: usize) -> Option<(&GroupKey, bool)> {
        let is_split = self.splits.iter().any(|split| split.key.is_some());
        if is_split {
            Some((self.splits.get(index)?.key.as_ref()?, true))
        } else {
            Some((&self.parts.get(index)?.key, false))
        }
    }
}

impl Chart {
    /// How high it is drawn. Horizontal bars take the space they need.
    pub fn height(&self, data: &ChartData) -> f32 {
        let chosen = self.style.height.pixels();
        match self.kind {
            ChartKind::SideBars => chosen.max(data.parts.len() as f32 * LINE + 60.),
            ChartKind::Number => chosen.min(220.),
            ChartKind::Bars | ChartKind::Line | ChartKind::Donut => chosen,
        }
    }

    pub fn draw(&self, data: &ChartData, width: f32, ink: ChartInk) -> ChartDrawing {
        let width = width.max(160.);
        let height = self.height(data);
        let mut canvas = Canvas {
            chart: self,
            data,
            ink,
            out: ChartDrawing {
                width,
                height,
                ..ChartDrawing::default()
            },
        };
        canvas.push(format_args!(
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="{width}" height="{height}" viewBox="0 0 {width} {height}" font-family="Segoe UI, system-ui, sans-serif">"#
        ));
        if ink.is_filled {
            let all = ChartBox {
                width,
                height,
                ..ChartBox::default()
            };
            canvas.rect(all, ink.surface);
        }
        match self.kind {
            ChartKind::Bars | ChartKind::Line => canvas.vertical(width, height),
            ChartKind::SideBars => canvas.sideways(width, height),
            ChartKind::Donut => canvas.donut(width, height),
            ChartKind::Number => canvas.number(width, height),
        }
        canvas.out.svg.push_str("</svg>");
        canvas.out
    }

    /// The colour of a split or a part, as 0xRRGGBB, for lists beside the chart.
    pub fn color_at(
        &self,
        data: &ChartData,
        part: usize,
        split: Option<usize>,
        ink: ChartInk,
    ) -> u32 {
        let canvas = Canvas {
            chart: self,
            data,
            ink,
            out: ChartDrawing::default(),
        };
        match split {
            Some(split) => canvas.mark_color(part, split),
            None => canvas.part_color(part),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{ChartPart, ChartSplit, ChartStyle, Total};
    use tars_core::{PageId, PropertyId};

    const INK: ChartInk = ChartInk {
        is_dark: false,
        surface: 0xff_ff_ff,
        is_filled: true,
    };

    fn data(values: &[&[f64]]) -> ChartData {
        let splits = values.first().map_or(0, |values| values.len());
        ChartData {
            parts: values
                .iter()
                .enumerate()
                .map(|(index, values)| ChartPart {
                    key: GroupKey::Text(format!("Part {index}").into()),
                    name: format!("Part <{index}> & more").into(),
                    color: None,
                    values: values.to_vec(),
                    rows: vec![vec![PageId::new()]; values.len()],
                })
                .collect(),
            splits: (0..splits)
                .map(|index| ChartSplit {
                    key: (splits > 1).then(|| GroupKey::Text(index.to_string().into())),
                    name: format!("Split {index}").into(),
                    color: None,
                })
                .collect(),
            total: values.iter().flat_map(|values| values.iter()).sum(),
            ..ChartData::default()
        }
    }

    fn chart(kind: ChartKind) -> Chart {
        Chart {
            kind,
            style: ChartStyle {
                labels: true,
                axis_names: true,
                area: true,
                smooth: true,
                grid: ChartGrid::Both,
                ..ChartStyle::default()
            },
            ..Chart::default()
        }
    }

    #[test]
    fn ticks_are_round_numbers_around_all_values() {
        assert_eq!(ticks(0., 9., 5., true), [0., 2., 4., 6., 8., 10.]);
        assert_eq!(ticks(0., 1., 5., true), [0., 1.]);
        assert_eq!(ticks(-3., 7., 5., false), [-4., -2., 0., 2., 4., 6., 8.]);
        assert_eq!(ticks(0., 0., 4., true), [0., 1.]);
        // Even a strange number gives an end.
        assert!(ticks(0., f64::MAX, 4., false).len() < 50);
    }

    #[test]
    fn every_kind_draws_any_values() {
        let sets: [&[&[f64]]; 7] = [
            &[],
            &[&[0.]],
            &[&[3.]],
            &[&[1.], &[2.], &[3.]],
            &[&[1., -2.], &[-4., 5.], &[0., 0.]],
            &[&[1e300], &[-1e300]],
            &[&[0.001, 0.2, 7.]],
        ];
        for kind in ChartKind::ALL {
            for set in sets {
                let drawing = chart(kind).draw(&data(set), 600., INK);
                let svg = &drawing.svg;
                assert!(svg.starts_with("<svg") && svg.ends_with("</svg>"));
                assert!(
                    !svg.contains("NaN") && !svg.contains("inf"),
                    "{kind:?} {set:?}"
                );
                assert!(!svg.contains("Part <"));
            }
        }
    }

    #[test]
    fn rows_without_a_value_look_different_from_a_grey_option() {
        let mut data = data(&[&[1.], &[2.]]);
        data.parts[0].color = Some(Color::Grey);
        let chart = chart(ChartKind::Bars);
        assert_ne!(
            chart.color_at(&data, 0, None, INK),
            chart.color_at(&data, 1, None, INK)
        );
    }

    #[test]
    fn the_part_under_the_mouse_is_found() {
        let values = data(&[&[4., 6.], &[10., 0.]]);
        let drawing = chart(ChartKind::Bars).draw(&values, 600., INK);
        let first = |spot| {
            let area = drawing.boxes().find(|(_, other)| *other == spot).unwrap().0;
            drawing.spot_at(area.x + area.width / 2., area.y + area.height / 2.)
        };
        let split = ChartSpot::Part {
            part: 0,
            split: Some(1),
        };
        assert_eq!(first(split), Some(split));
        // Beside the bar it is the whole part.
        let band = drawing.bands[1];
        let whole = ChartSpot::Part {
            part: 1,
            split: None,
        };
        assert_eq!(drawing.spot_at(band.x + 2., band.y + 20.), Some(whole));
        assert_eq!(drawing.spot_at(-5., 20.), None);

        let donut = chart(ChartKind::Donut).draw(&data(&[&[1.], &[3.]]), 320., INK);
        let slices: Vec<_> = donut
            .areas
            .iter()
            .filter_map(|(area, spot)| match area {
                Area::Slice {
                    x,
                    y,
                    inner,
                    outer,
                    from,
                    to,
                } => {
                    let angle = f64::midpoint(*from, *to);
                    let far = f64::from(f32::midpoint(*inner, *outer));
                    let at = (
                        x + (angle.sin() * far) as f32,
                        y - (angle.cos() * far) as f32,
                    );
                    Some((donut.spot_at(at.0, at.1), *spot))
                }
                Area::Box(_) => None,
            })
            .collect();
        assert_eq!(slices.len(), 2);
        assert!(slices.iter().all(|(found, spot)| *found == Some(*spot)));
    }

    #[test]
    fn averages_stand_beside_each_other() {
        let mut chart = chart(ChartKind::Bars);
        let values = data(&[&[4., 6.]]);
        let bars = |chart: &Chart| -> Vec<ChartBox> {
            let drawing = chart.draw(&values, 600., INK);
            let bars = drawing
                .boxes()
                .filter(|(_, spot)| matches!(spot, ChartSpot::Part { split: Some(_), .. }));
            bars.map(|(area, _)| area).collect()
        };
        let stacked = bars(&chart);
        assert_eq!(stacked[0].x, stacked[1].x);
        chart.value = Some((PropertyId::new(), Total::Average));
        let beside = bars(&chart);
        assert!(beside[0].x < beside[1].x);
        assert!(beside[0].y > beside[1].y);
    }

    #[test]
    fn long_names_and_large_numbers_are_shortened() {
        assert_eq!(fit("Short", 100., 12.), "Short");
        let cut = fit("A very long name for one bar", 60., 12.);
        assert!(cut.ends_with('…') && width_of(&cut, 12.) <= 60.);
        assert_eq!(fit("Wide", 3., 12.), "");
        let plain = NumberFormat::default();
        assert_eq!(short_number(20_000., &plain, true), "20K");
        assert_eq!(short_number(-1_250_000., &plain, true), "-1.3M");
    }
}
