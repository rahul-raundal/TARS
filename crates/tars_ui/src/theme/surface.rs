//! What is behind everything else: the window and the panes in it. Drawn by
//! hand, as glass shows a part of the picture that fills the whole window.

use std::{rc::Rc, sync::Arc};

use gpui::{
    AnyElement, App, BorderStyle, Bounds, Corners, Div, FontWeight, PathBuilder, Pixels,
    RenderImage, SharedString, Size, TextRun, Window, canvas, div, point, prelude::*, px, quad,
    size,
};
use gpui_base::{ResizeHandleRenderer, ResizeHandleState};
use gpui_component::{
    ActiveTheme as _,
    resizable::{ResizablePanelGroup, h_resizable},
};

use super::{Painted, Palette};
use crate::settings::Look;

/// Space between two dots or two thin lines.
const GRID: f32 = 24.;
/// Every so many lines, one is stronger.
const STRONG_LINE: i32 = 5;
/// Space around a pane. Two panes are twice as far apart.
const GAP: f32 = 4.;
/// How far the lines of a drawing go past its corners.
const PAST: f32 = 6.;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Part {
    /// All of the window.
    Window,
    /// The sidebar, the list or a note.
    Pane,
    /// Something in a pane that has to hide what scrolls behind it.
    Cover,
}

/// Fills an element. Goes in before its other children.
fn surface(part: Part, cx: &App) -> AnyElement {
    let painted = Painted::of(cx);
    let Some(palette) = painted.palette.clone() else {
        return div()
            .absolute()
            .inset_0()
            .bg(cx.theme().background)
            .into_any_element();
    };
    let look = painted.look;
    let pictures = painted
        .pictures
        .as_ref()
        .map(|pictures| (pictures.sharp.clone(), pictures.soft.clone()));
    let radius = cx.theme().radius_lg;
    canvas(
        |_, _, _| {},
        move |bounds, (), window, _| match look {
            Look::Classic => {}
            Look::Dots => paint_dots(part, bounds, &palette, radius, window),
            Look::Glass => {
                paint_glass(part, bounds, &palette, pictures.as_ref(), radius, window);
            }
            Look::Blueprint => paint_paper(part, bounds, &palette, window),
        },
    )
    .absolute()
    .inset_0()
    .size_full()
    .into_any_element()
}

/// The background of a whole window.
pub(crate) fn window_surface(cx: &App) -> AnyElement {
    surface(Part::Window, cx)
}

/// Hides what scrolls behind, and looks like the pane that it is in.
pub(crate) fn cover(cx: &App) -> AnyElement {
    surface(Part::Cover, cx)
}

/// For what lies over a whole pane, or slides over a part of it.
pub(crate) fn sheet(cx: &App) -> AnyElement {
    surface(Part::Pane, cx)
}

/// Puts a part of the window in a pane of its own, if the look has those.
pub(crate) fn pane(content: impl IntoElement, cx: &App) -> Div {
    let whole = div().size_full();
    if Painted::of(cx).palette.is_none() {
        return whole.child(content);
    }
    whole.p(px(GAP)).child(
        div()
            .size_full()
            .relative()
            .child(surface(Part::Pane, cx))
            .child(
                div()
                    .size_full()
                    // Keeps what is inside off the line around the pane.
                    .p(px(1.))
                    .child(div().size_full().overflow_hidden().child(content)),
            ),
    )
}

/// Space around all panes together.
pub(crate) fn around_panes(area: Div, cx: &App) -> Div {
    if Painted::of(cx).palette.is_none() {
        area
    } else {
        area.px(px(GAP)).pb(px(GAP))
    }
}

/// Columns whose widths can be changed. Between panes there is only space, so
/// the line shows when the mouse is on it.
pub(crate) fn columns(id: &'static str, cx: &App) -> ResizablePanelGroup {
    let Some(palette) = &Painted::of(cx).palette else {
        return h_resizable(id);
    };
    let color = palette.link;
    let line: ResizeHandleRenderer = Rc::new(move |handle, _, _| {
        let strength = match handle.state() {
            ResizeHandleState::Idle => 0.,
            ResizeHandleState::Hovered => 0.5,
            ResizeHandleState::Pressed | ResizeHandleState::Dragging => 1.,
        };
        let line = div().flex_none().h_full().w(px(1.));
        Some(line.bg(color.opacity(strength)).into_any_element())
    });
    gpui_base::h_resizable(id).with_handle_appearance(line)
}

/// A line under a title, drawn by hand. `size` is the height of its letters.
pub(crate) fn title_line(title: SharedString, size: Pixels, cx: &App) -> Option<AnyElement> {
    let painted = Painted::of(cx);
    let palette = painted.palette.as_ref()?;
    if painted.look != Look::Blueprint || title.trim().is_empty() {
        return None;
    }
    let color = palette.ink.opacity(0.85);
    let mut font = gpui::font(palette.heading_font.unwrap_or(".SystemUIFont"));
    font.weight = FontWeight::BOLD;
    let stroke = canvas(
        move |bounds, window, _| {
            let run = TextRun {
                len: title.len(),
                font,
                color,
                background_color: None,
                underline: None,
                strikethrough: None,
            };
            let line = window.text_system().shape_line(title, size, &[run], None);
            line.width().min(bounds.size.width)
        },
        move |bounds, width, window, _| {
            let start = bounds.origin + point(px(0.), bounds.size.height * 0.45);
            // It rises a little, bends, and comes back for a second, shorter line.
            let mut path = PathBuilder::stroke(px(1.6));
            path.move_to(start);
            path.curve_to(
                start + point(width * 1.04, px(-2.5)),
                start + point(width * 0.45, px(2.5)),
            );
            path.move_to(start + point(width * 0.98, px(1.)));
            path.curve_to(
                start + point(width * 0.52, px(4.)),
                start + point(width * 0.75, px(1.5)),
            );
            match path.build() {
                Ok(path) => window.paint_path(path, color),
                Err(error) => tracing::warn!("could not draw a line: {error:#}"),
            }
        },
    );
    Some(stroke.w_full().h(px(10.)).into_any_element())
}

fn fill(bounds: Bounds<Pixels>, color: gpui::Hsla, window: &mut Window) {
    window.paint_quad(gpui::fill(bounds, color));
}

fn paint_dots(
    part: Part,
    bounds: Bounds<Pixels>,
    palette: &Palette,
    radius: Pixels,
    window: &mut Window,
) {
    match part {
        Part::Window => {
            fill(bounds, palette.window, window);
        }
        Part::Pane => window.paint_quad(quad(
            bounds,
            radius,
            palette.pane,
            px(1.),
            palette.edge,
            BorderStyle::Solid,
        )),
        Part::Cover => fill(bounds, palette.pane, window),
    }
}

/// Dots at even distances, for places with room to spare.
pub(crate) fn dot_grid(cx: &App) -> Option<AnyElement> {
    let painted = Painted::of(cx);
    let palette = painted.palette.as_ref()?;
    if painted.look != Look::Dots {
        return None;
    }
    let color = palette.grid;
    let dots = canvas(
        |_, _, _| {},
        move |bounds, (), window, _| {
            let count = |length: Pixels| (length / px(GRID)) as i32;
            for row in 1..=count(bounds.size.height) {
                for column in 1..=count(bounds.size.width) {
                    let place =
                        bounds.origin + point(px(column as f32 * GRID), px(row as f32 * GRID));
                    let dot = Bounds::new(place, size(px(2.), px(2.)));
                    window.paint_quad(gpui::fill(dot, color).corner_radii(px(1.)));
                }
            }
        },
    );
    Some(dots.absolute().inset_0().size_full().into_any_element())
}

/// The place of a picture that fills the window without being stretched.
fn filling(picture: Size<gpui::DevicePixels>, window: Size<Pixels>) -> Bounds<Pixels> {
    let (width, height) = (
        (picture.width.0 as f32).max(1.),
        (picture.height.0 as f32).max(1.),
    );
    let scale = (f32::from(window.width) / width).max(f32::from(window.height) / height);
    let whole = size(px(width * scale), px(height * scale));
    let origin = point(
        (window.width - whole.width) / 2.,
        (window.height - whole.height) / 2.,
    );
    Bounds::new(origin, whole)
}

fn paint_glass(
    part: Part,
    bounds: Bounds<Pixels>,
    palette: &Palette,
    pictures: Option<&(Arc<RenderImage>, Arc<RenderImage>)>,
    radius: Pixels,
    window: &mut Window,
) {
    let corners = match part {
        Part::Pane => Corners::all(radius),
        Part::Window | Part::Cover => Corners::default(),
    };
    let picture = pictures.map(|(sharp, soft)| if part == Part::Window { sharp } else { soft });
    let painted = picture.is_some_and(|picture| {
        let place = filling(picture.size(0), window.viewport_size());
        match window.paint_image(bounds, place, corners, picture.clone(), 0, false) {
            Ok(()) => true,
            Err(error) => {
                tracing::warn!("could not paint the background: {error:#}");
                false
            }
        }
    });
    let (color, border, edge) = match part {
        Part::Window if painted => return,
        Part::Window => (palette.window, px(0.), palette.edge),
        Part::Pane if painted => (palette.glass, px(1.), palette.edge),
        Part::Pane => (palette.pane, px(1.), palette.edge),
        Part::Cover if painted => (palette.glass, px(0.), palette.edge),
        Part::Cover => (palette.pane, px(0.), palette.edge),
    };
    window.paint_quad(quad(
        bounds,
        corners,
        color,
        border,
        edge,
        BorderStyle::Solid,
    ));
}

fn paint_paper(part: Part, bounds: Bounds<Pixels>, palette: &Palette, window: &mut Window) {
    let paper = match part {
        Part::Window => palette.window,
        Part::Pane | Part::Cover => palette.pane,
    };
    fill(bounds, paper, window);
    // The lines are in the same places in the whole window, so that parts in
    // front of each other fit together.
    let lines = |from: Pixels, length: Pixels| {
        let first = (f32::from(from) / GRID).ceil() as i32;
        let last = (f32::from(from + length) / GRID).floor() as i32;
        (first..=last).map(|line| {
            let strength = if line % STRONG_LINE == 0 { 2. } else { 1. };
            (px(line as f32 * GRID), strength)
        })
    };
    let (origin, area) = (bounds.origin, bounds.size);
    let shade = |strength: f32| gpui::Hsla {
        a: palette.grid.a * strength,
        ..palette.grid
    };
    for (x, strength) in lines(origin.x, area.width) {
        let line = Bounds::new(point(x, origin.y), size(px(1.), area.height));
        fill(line, shade(strength), window);
    }
    for (y, strength) in lines(origin.y, area.height) {
        let line = Bounds::new(point(origin.x, y), size(area.width, px(1.)));
        fill(line, shade(strength), window);
    }
    if part == Part::Pane {
        // Drawn with a ruler: the lines cross each other at the corners.
        let past = px(PAST);
        let right = origin.x + area.width - px(1.);
        let bottom = origin.y + area.height - px(1.);
        for y in [origin.y, bottom] {
            let line = Bounds::new(
                point(origin.x - past, y),
                size(area.width + past * 2., px(1.)),
            );
            fill(line, palette.edge, window);
        }
        for x in [origin.x, right] {
            let line = Bounds::new(
                point(x, origin.y - past),
                size(px(1.), area.height + past * 2.),
            );
            fill(line, palette.edge, window);
        }
    }
}

#[cfg(test)]
mod tests {
    use gpui::DevicePixels;

    use super::*;

    #[test]
    fn a_picture_fills_the_window_and_keeps_its_shape() {
        let picture = size(DevicePixels(200), DevicePixels(100));
        let place = filling(picture, size(px(300.), px(300.)));
        assert_eq!(place.size, size(px(600.), px(300.)));
        assert_eq!(place.origin, point(px(-150.), px(0.)));
        let place = filling(picture, size(px(400.), px(100.)));
        assert_eq!(place.size, size(px(400.), px(200.)));
        assert_eq!(place.origin, point(px(0.), px(-50.)));
    }
}
