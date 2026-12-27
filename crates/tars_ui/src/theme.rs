use gpui::{App, Hsla, SharedString, hsla, px, rems, rgb};
use gpui_component::{ActiveTheme as _, Theme, ThemeMode};
use tars_core::{Color, PageFont, PageLook};
use tars_editor::{CodeColors, EditorStyle};
use tars_graph::GraphStyle;

use crate::settings::{Settings, ThemeChoice};

const BASE_FONT_SIZE: f32 = 16.;
const SERIF: &str = "Georgia";

// Notion's colours: grey, brown, orange, yellow, green, blue, purple, pink, red.
const LIGHT_TEXT: [u32; 9] = [
    0x787774, 0x976d57, 0xcc782f, 0xc29343, 0x548164, 0x487ca5, 0x8a67ab, 0xb35488, 0xc4554d,
];
const LIGHT_BACKGROUND: [u32; 9] = [
    0xf1f1ef, 0xf3eeee, 0xf8ecdf, 0xfaf3dd, 0xeef3ed, 0xe9f3f7, 0xf6f3f8, 0xf9f2f5, 0xfaecec,
];
const DARK_TEXT: [u32; 9] = [
    0x9b9b9b, 0xba856f, 0xc77d48, 0xca9849, 0x529e72, 0x379ad3, 0x9d68d3, 0xd15796, 0xdf5452,
];
const DARK_BACKGROUND: [u32; 9] = [
    0x2f2f2f, 0x4a3228, 0x5c3b23, 0x564328, 0x243d30, 0x143a4e, 0x3c2d49, 0x4e2c3c, 0x522e2a,
];

/// Starts with the light or dark theme that Windows is using.
pub(crate) fn init(cx: &mut App) {
    Theme::sync_system_appearance(None, cx);
}

/// Applies the chosen theme and zoom to every window.
pub(crate) fn apply(settings: &Settings, cx: &mut App) {
    let mode = match settings.theme {
        ThemeChoice::System => cx.window_appearance().into(),
        ThemeChoice::Light => ThemeMode::Light,
        ThemeChoice::Dark => ThemeMode::Dark,
    };
    Theme::change(mode, None, cx);
    // Every size in the window is relative to this one, so it acts as zoom.
    let font_size = px(BASE_FONT_SIZE * f32::from(settings.zoom) / 100.);
    Theme::update(cx, |theme| theme.font_size = font_size);
}

/// Background of the selected note, in the yellow that Apple Notes uses.
pub(crate) fn selected_note(cx: &App) -> Hsla {
    if cx.theme().mode.is_dark() {
        hsla(43. / 360., 0.72, 0.32, 1.)
    } else {
        hsla(47. / 360., 1., 0.70, 1.)
    }
}

/// Colour of folder icons.
pub(crate) fn accent(cx: &App) -> Hsla {
    if cx.theme().mode.is_dark() {
        hsla(45. / 360., 0.95, 0.56, 1.)
    } else {
        hsla(41. / 360., 1., 0.44, 1.)
    }
}

/// One of Notion's colours, for text and icons.
pub(crate) fn tint(color: Color, cx: &App) -> Hsla {
    let tints = if cx.theme().mode.is_dark() {
        DARK_TEXT
    } else {
        LIGHT_TEXT
    };
    rgb(tints[color as usize]).into()
}

/// The blue of links. The theme's own link colour is the same as normal text.
pub(crate) fn link(cx: &App) -> Hsla {
    let light = if cx.theme().mode.is_dark() {
        0.68
    } else {
        0.45
    };
    hsla(212. / 360., 0.85, light, 1.)
}

/// The colours of code, which stay readable on the grey of a code block.
fn code_colors(cx: &App) -> CodeColors {
    let dark = cx.theme().mode.is_dark();
    let color = |light: u32, on_dark: u32| Hsla::from(rgb(if dark { on_dark } else { light }));
    CodeColors {
        comment: color(0x6a737d, 0x8b949e),
        text: color(0x116329, 0xa5d6a7),
        number: color(0x0550ae, 0x79c0ff),
        keyword: color(0xcf222e, 0xff7b72),
        function: color(0x8250df, 0xd2a8ff),
        kind: color(0x953800, 0xffa657),
        name: color(0x0550ae, 0x79c0ff),
        added: color(0x116329, 0x7ee787),
        removed: color(0xcf222e, 0xff7b72),
    }
}

/// Colours of the graph.
pub(crate) fn graph(cx: &App) -> GraphStyle {
    let theme = cx.theme();
    let dark = theme.mode.is_dark();
    let tints = if dark { DARK_TEXT } else { LIGHT_TEXT }.map(|color| rgb(color).into());
    let [_, _, _, yellow, green, ..] = tints;
    let mix = |amount| theme.background.blend(theme.foreground.opacity(amount));
    GraphStyle {
        background: theme.background,
        line: mix(if dark { 0.22 } else { 0.18 }),
        highlight: accent(cx),
        page: mix(if dark { 0.65 } else { 0.55 }),
        tag: green,
        file: yellow,
        missing: mix(if dark { 0.33 } else { 0.28 }),
        text: theme.foreground,
        tints,
    }
}

/// The font of a page, or `None` for the same as the rest of the window.
pub(crate) fn page_font(font: PageFont, cx: &App) -> Option<SharedString> {
    match font {
        PageFont::Default => None,
        PageFont::Serif => Some(SERIF.into()),
        PageFont::Mono => Some(cx.theme().mono_font_family.clone()),
    }
}

/// Colours and sizes of note text. `text_size` is in rems.
pub(crate) fn editor(text_size: f32, look: PageLook, cx: &App) -> EditorStyle {
    let theme = cx.theme();
    let dark = theme.mode.is_dark();
    let blue = link(cx);
    let (text_tints, background_tints) = if dark {
        (DARK_TEXT, DARK_BACKGROUND)
    } else {
        (LIGHT_TEXT, LIGHT_BACKGROUND)
    };
    EditorStyle {
        font: page_font(look.font, cx),
        text_size: rems(if look.small_text {
            text_size * 0.875
        } else {
            text_size
        }),
        line_height: 1.5,
        margin: rems(3.),
        max_width: (!look.full_width).then_some(rems(44.)),
        text: theme.foreground,
        muted: theme.muted_foreground,
        link: blue,
        selection: theme.selection,
        accent: blue,
        accent_text: theme.background,
        border: theme.border,
        popover: theme.popover,
        hover: theme.accent,
        comment: hsla(45. / 360., 0.95, 0.55, if dark { 0.22 } else { 0.30 }),
        found: hsla(48. / 360., 1., 0.55, if dark { 0.30 } else { 0.40 }),
        found_now: hsla(28. / 360., 1., 0.55, if dark { 0.65 } else { 0.60 }),
        code_text: if dark {
            hsla(4. / 360., 0.85, 0.70, 1.)
        } else {
            hsla(4. / 360., 0.70, 0.45, 1.)
        },
        code_colors: code_colors(cx),
        danger: theme.danger,
        synced: hsla(4. / 360., 0.75, 0.62, 1.),
        is_dark: dark,
        code_background: theme.muted,
        code_font: theme.mono_font_family.clone(),
        text_tints: text_tints.map(|color| rgb(color).into()),
        background_tints: background_tints.map(|color| rgb(color).into()),
    }
}
