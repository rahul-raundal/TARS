//! Shaped text of one block, and where each character is.

use std::{collections::HashSet, ops::Range, rc::Rc, sync::Arc};

use gpui::{
    App, Bounds, Corners, Font, FontStyle, FontWeight, Hsla, Pixels, Point, SharedString, Size,
    StrikethroughStyle, TextAlign, TextRun, UnderlineStyle, Window, WrappedLine, point, px, size,
};
use jiff::civil::DateTime;
use tars_core::{CommentId, FileHash, MENTION, Mark, Mention, RichText, Tint};

use crate::{
    editor::{DrawnEquation, EquationResult, is_over},
    movement,
    style::EditorStyle,
};

/// How far the selection sticks out after a line, to show it includes the end.
const LINE_END_WIDTH: Pixels = px(5.);

/// Stands for a part of an equation. A line never breaks at it.
const SPACE: &str = "\u{a0}";

/// How many of those are as wide as an equation, with a little room around it.
fn spaces(width: Pixels, metrics: &Metrics, window: &Window) -> usize {
    let text = window.text_system();
    let font = text.resolve_font(&metrics.font);
    let space = text
        .advance(font, metrics.font_size, '\u{a0}')
        .map_or(metrics.font_size * 0.25, |advance| advance.width)
        .max(px(1.));
    (((width + px(2.)) / space).ceil() as usize).max(1)
}

/// Sizes that depend on the window.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Metrics {
    pub(crate) font: Font,
    pub(crate) font_size: Pixels,
    pub(crate) line_height: Pixels,
}

/// How a whole block's text looks, before its own formatting.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Look {
    pub(crate) color: Hsla,
    pub(crate) struck: bool,
}

/// A place in the text, and which row it is on where a long line wraps. The
/// end of one row and the start of the next are the same place in the text.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Spot {
    pub(crate) offset: usize,
    pub(crate) at_row_end: bool,
}

/// A mention, which is one character in the page but many on screen.
#[derive(Debug, Clone, PartialEq)]
struct WrittenOut {
    /// Where its character is in the page's text.
    offset: usize,
    /// Where it is in the text on screen.
    shown: Range<usize>,
}

fn to_shown(written_out: &[WrittenOut], offset: usize) -> usize {
    written_out
        .iter()
        .take_while(|mention| mention.offset < offset)
        .last()
        .map_or(offset, |mention| {
            offset - (mention.offset + MENTION.len_utf8()) + mention.shown.end
        })
}

/// An equation inside a line of text.
#[derive(Clone)]
struct InLine {
    /// Where the space for it is, in the text on screen.
    shown: Range<usize>,
    equation: Rc<DrawnEquation>,
}

/// Text that stands for a page.
fn written(mention: &Mention) -> String {
    let shown = match mention {
        Mention::Page { title, .. } => format!("📄\u{a0}{title}"),
        Mention::Web { title, .. } => format!("🔗\u{a0}{title}"),
        Mention::Equation { source } => format!("⚠\u{a0}{source}"),
        Mention::Date {
            label,
            remind: Some(_),
            ..
        } => format!("⏰\u{a0}{label}"),
        Mention::NoPage { .. } | Mention::Date { .. } | Mention::Tag(_) | Mention::Emoji { .. } => {
            mention.shown().into_owned()
        }
    };
    // Each line of the text is laid out by itself, so a title can't have two.
    shown.replace(['\n', '\r'], " ")
}

/// What is drawn on a text without being a part of it.
pub(crate) struct Overlay<'a> {
    /// The text an input method is still working on.
    pub(crate) marked: Option<Range<usize>>,
    /// Words that no dictionary has, in order.
    pub(crate) wrong: &'a [Range<usize>],
    /// The comments that are shown.
    pub(crate) comments: &'a HashSet<CommentId>,
    /// To tell which reminders are over.
    pub(crate) now: Option<DateTime>,
}

/// Draws the pictures in a line of text.
pub(crate) struct Draw<'a> {
    pub(crate) equation: &'a dyn Fn(&Arc<str>, Hsla) -> EquationResult,
    pub(crate) emoji: &'a dyn Fn(&FileHash) -> Option<Rc<DrawnEquation>>,
}

/// Everything needed to shape a block, once its width is known.
pub(crate) struct Source {
    text: SharedString,
    written_out: Vec<WrittenOut>,
    equations: Vec<InLine>,
    runs: Vec<TextRun>,
    metrics: Metrics,
    wraps: bool,
}

/// Colours of parts of the text, instead of formatting.
pub(crate) type Colors<'a> = &'a [(Range<usize>, Hsla)];

impl Source {
    pub(crate) fn new(
        text: &RichText,
        overlay: &Overlay<'_>,
        look: Look,
        style: &EditorStyle,
        metrics: &Metrics,
        window: &Window,
        draw: &Draw<'_>,
    ) -> Self {
        let marked = overlay.marked.clone().unwrap_or(0..0);
        let mut runs = Vec::new();
        let mut shown = String::with_capacity(text.len());
        let mut written_out = Vec::new();
        let mut equations = Vec::new();
        for (range, run) in text.runs() {
            let mut has_failed = false;
            if let Some(mention) = &run.mention {
                let color = match run.tint {
                    Some(Tint::Text(tint)) => style.text_tint(tint),
                    Some(Tint::Background(_)) | None => look.color,
                };
                let equation = match mention {
                    Mention::Equation { source } => {
                        let drawn = (draw.equation)(source, color);
                        has_failed = drawn.is_err();
                        drawn.ok()
                    }
                    Mention::Emoji { hash, .. } => (draw.emoji)(hash),
                    Mention::Page { .. }
                    | Mention::NoPage { .. }
                    | Mention::Date { .. }
                    | Mention::Tag(_)
                    | Mention::Web { .. } => None,
                };
                let mention = match &equation {
                    // Spaces as wide as the equation, which is drawn over them.
                    Some(equation) => SPACE.repeat(spaces(equation.size.width, metrics, window)),
                    None => written(mention),
                };
                for offset in range.clone().step_by(MENTION.len_utf8()) {
                    let start = shown.len();
                    shown.push_str(&mention);
                    if let Some(equation) = &equation {
                        equations.push(InLine {
                            shown: start..shown.len(),
                            equation: equation.clone(),
                        });
                    }
                    written_out.push(WrittenOut {
                        offset,
                        shown: start..shown.len(),
                    });
                }
            } else {
                shown.push_str(&text.as_str()[range.clone()]);
            }
            let mut font = metrics.font.clone();
            let mut color = look.color;
            let mut background_color = None;
            let mut underline = run.marks.has(Mark::Underline);
            if run.marks.has(Mark::Bold) {
                font.weight = FontWeight::BOLD;
            }
            if run.marks.has(Mark::Italic) {
                font.style = FontStyle::Italic;
            }
            if run.marks.has(Mark::Code) {
                font.family = style.code_font.clone();
                color = style.code_text;
                background_color = Some(style.code_background);
            }
            match run.tint {
                Some(Tint::Text(tint)) => color = style.text_tint(tint),
                Some(Tint::Background(tint)) => {
                    background_color = Some(style.background_tint(tint));
                }
                None => {}
            }
            let mut line_color = None;
            match &run.mention {
                Some(Mention::Page { .. }) => {
                    underline = true;
                    line_color = Some(style.border);
                }
                Some(Mention::NoPage { .. }) => {
                    underline = true;
                    color = style.muted;
                }
                Some(Mention::Date {
                    date, time, remind, ..
                }) if run.tint.is_none() => {
                    let now = overlay.now;
                    color = if now.is_some_and(|now| is_over(*date, *time, *remind, now)) {
                        style.danger
                    } else if remind.is_some() {
                        style.accent
                    } else {
                        style.muted
                    };
                }
                Some(Mention::Tag(_)) if run.tint.is_none() => color = style.accent,
                Some(Mention::Web { .. }) => {
                    underline = true;
                    line_color = Some(style.border);
                }
                Some(Mention::Equation { .. }) if has_failed => color = style.danger,
                Some(
                    Mention::Date { .. }
                    | Mention::Tag(_)
                    | Mention::Equation { .. }
                    | Mention::Emoji { .. },
                )
                | None => {}
            }
            if run.link.is_some() {
                color = style.link;
                underline = true;
            }
            let has_comment = run
                .comment
                .is_some_and(|comment| overlay.comments.contains(&comment));
            if has_comment {
                background_color = Some(style.comment);
            }
            let struck = look.struck || run.marks.has(Mark::Strikethrough);
            let strikethrough = struck.then(|| StrikethroughStyle {
                thickness: px(1.),
                color: Some(color),
            });

            let mut cuts = vec![range.start, range.end];
            for edge in overlay.wrong.iter().chain([&marked]) {
                cuts.push(edge.start.clamp(range.start, range.end));
                cuts.push(edge.end.clamp(range.start, range.end));
            }
            cuts.sort_unstable();
            for part in cuts.windows(2).filter(|part| part[0] < part[1]) {
                let is_marked = marked.contains(&part[0]);
                let is_wrong = overlay.wrong.iter().any(|word| word.contains(&part[0]));
                let line = UnderlineStyle {
                    thickness: px(1.),
                    color: if is_wrong {
                        Some(style.danger)
                    } else {
                        line_color.or(Some(color))
                    },
                    wavy: is_wrong,
                };
                runs.push(TextRun {
                    len: to_shown(&written_out, part[1]) - to_shown(&written_out, part[0]),
                    font: font.clone(),
                    color,
                    background_color,
                    underline: (underline || is_marked || is_wrong).then_some(line),
                    strikethrough,
                });
            }
        }
        Self {
            text: shown.into(),
            written_out,
            equations,
            runs,
            metrics: metrics.clone(),
            wraps: true,
        }
    }

    /// Code, with colours that don't overlap and are in order.
    pub(crate) fn code(
        text: &str,
        marked: Option<Range<usize>>,
        colors: Colors<'_>,
        look: Look,
        metrics: &Metrics,
        wraps: bool,
    ) -> Self {
        let marked = marked.unwrap_or(0..0);
        let mut runs = Vec::new();
        let mut add = |range: Range<usize>, color| {
            let cuts = [
                range.start,
                marked.start.clamp(range.start, range.end),
                marked.end.clamp(range.start, range.end),
                range.end,
            ];
            for part in cuts.windows(2).filter(|part| part[0] < part[1]) {
                runs.push(TextRun {
                    len: part[1] - part[0],
                    font: metrics.font.clone(),
                    color,
                    background_color: None,
                    underline: marked.contains(&part[0]).then_some(UnderlineStyle {
                        thickness: px(1.),
                        color: Some(color),
                        wavy: false,
                    }),
                    strikethrough: None,
                });
            }
        };
        let mut end = 0;
        for (range, color) in colors {
            add(end..range.start, look.color);
            add(range.clone(), *color);
            end = range.end;
        }
        add(end..text.len(), look.color);
        Self {
            text: text.to_owned().into(),
            written_out: Vec::new(),
            equations: Vec::new(),
            runs,
            metrics: metrics.clone(),
            wraps,
        }
    }

    pub(crate) fn placeholder(text: SharedString, style: &EditorStyle, metrics: &Metrics) -> Self {
        let run = TextRun {
            len: text.len(),
            font: metrics.font.clone(),
            color: style.muted,
            background_color: None,
            underline: None,
            strikethrough: None,
        };
        Self {
            text,
            written_out: Vec::new(),
            equations: Vec::new(),
            runs: vec![run],
            metrics: metrics.clone(),
            wraps: true,
        }
    }

    /// GPUI remembers recent results, so shaping unchanged text again is cheap.
    pub(crate) fn shape(&self, width: Option<Pixels>, window: &Window) -> BlockLayout {
        let lines = window
            .text_system()
            .shape_text(
                self.text.clone(),
                self.metrics.font_size,
                &self.runs,
                width.filter(|_| self.wraps),
                None,
            )
            .map(|lines| lines.into_iter().collect())
            .unwrap_or_else(|error| {
                tracing::error!("could not lay out a block: {error}");
                Vec::new()
            });
        BlockLayout {
            written_out: self.written_out.clone(),
            equations: self.equations.clone(),
            ..BlockLayout::new(self.text.clone(), lines, self.metrics.line_height)
        }
    }
}

/// One line on screen.
#[derive(Debug, Clone, PartialEq)]
struct Row {
    line: usize,
    /// Offsets in the text on screen. `end` is before the line break, if there is one.
    range: Range<usize>,
    /// Where the row starts in its line before wrapping.
    left: Pixels,
}

/// Where every character of a block is.
///
/// Offsets that come in and go out count in the page's text. Inside, they count
/// in the text on screen, where mentions are written out.
pub(crate) struct BlockLayout {
    text: SharedString,
    written_out: Vec<WrittenOut>,
    equations: Vec<InLine>,
    lines: Vec<WrappedLine>,
    /// Where each line starts in the block.
    line_starts: Vec<usize>,
    rows: Vec<Row>,
    line_height: Pixels,
}

impl BlockLayout {
    fn new(text: SharedString, lines: Vec<WrappedLine>, line_height: Pixels) -> Self {
        let mut line_starts = Vec::with_capacity(lines.len());
        let mut rows = Vec::with_capacity(lines.len());
        let mut line_start = 0;
        for (index, line) in lines.iter().enumerate() {
            line_starts.push(line_start);
            let mut row = Row {
                line: index,
                range: line_start..line_start + line.len(),
                left: px(0.),
            };
            for boundary in line.wrap_boundaries() {
                let glyph = &line.runs()[boundary.run_ix].glyphs[boundary.glyph_ix];
                let start = line_start + glyph.index;
                let next = Row {
                    line: index,
                    range: start..row.range.end,
                    left: glyph.position.x,
                };
                row.range.end = start;
                rows.push(row);
                row = next;
            }
            rows.push(row);
            // One more for the line break.
            line_start += line.len() + 1;
        }
        if rows.is_empty() {
            rows.push(Row {
                line: 0,
                range: 0..0,
                left: px(0.),
            });
        }
        Self {
            text,
            written_out: Vec::new(),
            equations: Vec::new(),
            lines,
            line_starts,
            rows,
            line_height,
        }
    }

    pub(crate) fn size(&self) -> Size<Pixels> {
        let width = self
            .lines
            .iter()
            .map(|line| line.width())
            .fold(px(0.), Pixels::max);
        size(width, self.line_height * self.rows.len() as f32)
    }

    pub(crate) const fn line_height(&self) -> Pixels {
        self.line_height
    }

    pub(crate) const fn row_count(&self) -> usize {
        self.rows.len()
    }

    fn shown(&self, offset: usize) -> usize {
        to_shown(&self.written_out, offset)
    }

    /// The mention that a place on screen is inside of.
    fn mention_around(&self, shown: usize) -> Option<&WrittenOut> {
        self.written_out
            .iter()
            .find(|mention| mention.shown.start <= shown && shown < mention.shown.end)
    }

    /// The place in the page's text. Inside a mention, this is its start.
    fn offset(&self, shown: usize) -> usize {
        self.written_out
            .iter()
            .take_while(|mention| mention.shown.start <= shown)
            .last()
            .map_or(shown, |mention| {
                if shown < mention.shown.end {
                    mention.offset
                } else {
                    shown - mention.shown.end + mention.offset + MENTION.len_utf8()
                }
            })
    }

    pub(crate) fn row_of(&self, spot: Spot) -> usize {
        let offset = self.shown(spot.offset);
        let row = self
            .rows
            .partition_point(|row| row.range.start <= offset)
            .saturating_sub(1);
        // After a line break the two places differ, so only a wrap goes back.
        let wrapped = row > 0 && self.rows[row - 1].range.end == offset;
        if spot.at_row_end && wrapped {
            row - 1
        } else {
            row
        }
    }

    fn x_in_row(&self, row: usize, offset: usize) -> Pixels {
        let row = &self.rows[row];
        let Some(line) = self.lines.get(row.line) else {
            return px(0.);
        };
        let index = offset - self.line_starts[row.line];
        line.unwrapped_layout.x_for_index(index) - row.left
    }

    /// Where the cursor goes, relative to the block.
    pub(crate) fn point_of(&self, spot: Spot) -> Point<Pixels> {
        let row = self.row_of(spot);
        point(
            self.x_in_row(row, self.shown(spot.offset)),
            self.line_height * row as f32,
        )
    }

    pub(crate) fn row_range(&self, row: usize) -> Range<usize> {
        let Range { start, end } = self.rows[row].range;
        // A row can start in the middle of a mention, which the cursor can't.
        let start = match self.mention_around(start) {
            Some(mention) if mention.shown.start < start => mention.shown.end,
            _ => start,
        };
        self.offset(start)..self.offset(end)
    }

    /// The place in `row` nearest to `x`.
    pub(crate) fn spot_in_row(&self, row: usize, x: Pixels) -> Spot {
        let Row { line, range, left } = &self.rows[row];
        let offset = self.lines.get(*line).map_or(0, |shaped| {
            let index = shaped
                .unwrapped_layout
                .closest_index_for_x(x.max(px(0.)) + *left);
            (self.line_starts[*line] + index).clamp(range.start, range.end)
        });
        // Glyphs can be smaller than a character, so move to one of its edges.
        let around = self.mention_around(offset).map_or_else(
            || movement::grapheme_around(&self.text, offset),
            |mention| mention.shown.clone(),
        );
        let offset = if around.start < offset && around.end <= range.end {
            let middle = (self.x_in_row(row, around.start) + self.x_in_row(row, around.end)) / 2.;
            // The start of a mention can be on an earlier row.
            let starts_here = range.start <= around.start;
            if starts_here && x < middle {
                around.start
            } else {
                around.end
            }
        } else if around.end > range.end && around.start < offset {
            around.start
        } else {
            offset
        };
        Spot {
            offset: self.offset(offset),
            at_row_end: offset == range.end && range.start < range.end,
        }
    }

    /// Whether a row has nowhere for the cursor, as a long mention fills it.
    pub(crate) fn is_inside_mention(&self, row: usize) -> bool {
        let range = &self.rows[row].range;
        self.mention_around(range.start).is_some_and(|mention| {
            mention.shown.start < range.start && range.end < mention.shown.end
        })
    }

    pub(crate) fn spot_at(&self, point: Point<Pixels>) -> Spot {
        let row = (point.y.max(px(0.)) / self.line_height) as usize;
        self.spot_in_row(row.min(self.rows.len() - 1), point.x)
    }

    /// The character under a point, if there is one.
    pub(crate) fn character_at(&self, point: Point<Pixels>) -> Option<usize> {
        if point.x < px(0.) || point.y < px(0.) {
            return None;
        }
        let row = self.rows.get((point.y / self.line_height) as usize)?;
        let index = self
            .lines
            .get(row.line)?
            .unwrapped_layout
            .index_for_x(point.x + row.left)?;
        let offset = self.line_starts[row.line] + index;
        row.range.contains(&offset).then(|| self.offset(offset))
    }

    /// Rectangles behind `range`, relative to the block. `past_end` is true
    /// when the selection goes on into the next block.
    pub(crate) fn rectangles(
        &self,
        range: &Range<usize>,
        past_end: bool,
    ) -> Vec<(Point<Pixels>, Size<Pixels>)> {
        let last = self.rows.len() - 1;
        let range = self.shown(range.start)..self.shown(range.end);
        let mut rectangles = Vec::new();
        for (index, row) in self.rows.iter().enumerate() {
            let start = range.start.max(row.range.start);
            let end = range.end.min(row.range.end);
            let ends_line = self
                .rows
                .get(index + 1)
                .is_none_or(|next| next.line != row.line);
            let includes_break = ends_line
                && start <= row.range.end
                && (range.end > row.range.end || index == last && past_end);
            if start > end || start == end && !includes_break {
                continue;
            }
            let left = self.x_in_row(index, start);
            let mut right = self.x_in_row(index, end);
            if includes_break {
                right += LINE_END_WIDTH;
            }
            rectangles.push((
                point(left, self.line_height * index as f32),
                size(right - left, self.line_height),
            ));
        }
        rectangles
    }

    pub(crate) fn paint_backgrounds(
        &self,
        origin: Point<Pixels>,
        window: &mut Window,
        cx: &mut App,
    ) {
        self.paint_lines(origin, |line, origin| {
            line.paint_background(origin, self.line_height, TextAlign::Left, None, window, cx)
        });
    }

    pub(crate) fn paint_text(&self, origin: Point<Pixels>, window: &mut Window, cx: &mut App) {
        self.paint_lines(origin, |line, origin| {
            line.paint(origin, self.line_height, TextAlign::Left, None, window, cx)
        });
        for InLine { shown, equation } in &self.equations {
            let row = self
                .rows
                .partition_point(|row| row.range.start <= shown.start)
                .saturating_sub(1);
            let Some(line) = self.lines.get(self.rows[row].line) else {
                continue;
            };
            let text = &line.unwrapped_layout;
            let above = (self.line_height - text.ascent - text.descent) / 2. + text.ascent;
            let left = self.x_in_row(row, shown.start);
            let room = self.x_in_row(row, shown.end) - left;
            let at = point(
                left + (room - equation.size.width) / 2.,
                self.line_height * row as f32 + above - equation.baseline,
            );
            let bounds = Bounds::new(origin + at, equation.size);
            let image = equation.image.clone();
            if let Err(error) =
                window.paint_image(bounds, bounds, Corners::default(), image, 0, false)
            {
                tracing::error!("could not draw an equation: {error}");
            }
        }
    }

    fn paint_lines(
        &self,
        mut origin: Point<Pixels>,
        mut paint: impl FnMut(&WrappedLine, Point<Pixels>) -> gpui::Result<()>,
    ) {
        for line in &self.lines {
            if let Err(error) = paint(line, origin) {
                tracing::error!("could not draw a line: {error}");
            }
            origin.y += line.size(self.line_height).height;
        }
    }
}
