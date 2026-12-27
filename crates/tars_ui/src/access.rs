//! For people who use a screen reader, or no mouse.

use gpui::{App, BoxShadow, Div, Role, SharedString, Stateful, Styled, point, prelude::*, px};
use gpui_component::ActiveTheme as _;

/// Makes something that can be clicked work with Tab and Enter too, and tells
/// screen readers what it is.
pub(crate) fn pressable(
    area: Stateful<Div>,
    role: Role,
    name: impl Into<SharedString>,
    cx: &App,
) -> Stateful<Div> {
    let color = ring_color(cx);
    area.role(role)
        .aria_label(name)
        .tab_index(0)
        .focus_visible(move |area| with_ring(area, color))
}

/// Clear on every background, the yellow of a selected note too.
pub(crate) fn ring_color(cx: &App) -> gpui::Hsla {
    cx.theme().foreground.opacity(0.8)
}

/// A line around what the keys are for. It takes no room, so nothing moves.
pub(crate) fn with_ring<E: Styled>(area: E, color: gpui::Hsla) -> E {
    area.shadow(vec![BoxShadow {
        color,
        offset: point(px(0.), px(0.)),
        blur_radius: px(0.),
        spread_radius: px(2.5),
        // One around the outside would fill things that have no background.
        inset: true,
    }])
}
