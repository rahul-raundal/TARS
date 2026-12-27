use std::{borrow::Cow, path::Path, rc::Rc, sync::Arc};

use gpui::{
    App, AppContext as _, Background, Global, Hsla, RenderImage, SharedString, Styled, Task, div,
    hsla, px, rems, rgb, solid_background,
};
use gpui_component::{ActiveTheme as _, Theme, ThemeMode, TitleBar};
use tars_core::{Color, PageFont, PageLook};
use tars_editor::{CodeColors, EditorStyle, to_image};
use tars_graph::GraphStyle;
use tars_media::{BackdropSource, Scene, Tone};

use crate::{
    library::backdrop_path,
    settings::{BackdropChoice, Frost, Look, Settings, ThemeChoice},
};

mod palette;
mod surface;

use palette::Palette;
pub(crate) use surface::{
    around_panes, columns, cover, dot_grid, pane, sheet, title_line, window_surface,
};

const BASE_FONT_SIZE: f32 = 16.;
/// A picture this bright gets dark text, unless the user wants something else.
const BRIGHT: f32 = 0.5;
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

/// The picture behind the glass, as it is and blurred.
struct Pictures {
    sharp: Arc<RenderImage>,
    soft: Arc<RenderImage>,
    tone: Tone,
}

type Wanted = (BackdropChoice, Frost);

/// The look that is shown now.
#[derive(Default)]
struct Painted {
    look: Look,
    palette: Option<Palette>,
    pictures: Option<Pictures>,
    /// What `pictures` was made for, or is being made for.
    wanted: Option<Wanted>,
    /// What was applied last, for when the picture is ready.
    settings: Option<Settings>,
    fonts: Vec<String>,
    loading: Option<Task<()>>,
}

impl Global for Painted {}

impl Painted {
    fn of(cx: &App) -> &Self {
        cx.global()
    }
}

/// Starts with the light or dark theme that Windows is using.
pub(crate) fn init(cx: &mut App) {
    if let Err(error) = cx
        .text_system()
        .add_fonts(tars_media::dot_fonts().map(Cow::Owned).into())
    {
        tracing::error!("could not add the font with dots: {error:#}");
    }
    let fonts = cx.text_system().all_font_names();
    cx.set_global(Painted {
        fonts,
        ..Painted::default()
    });
    Theme::sync_system_appearance(None, cx);
}

/// Whether two settings look different.
pub(crate) fn changes(one: &Settings, other: &Settings) -> bool {
    let of = |settings: &Settings| {
        (
            settings.theme,
            settings.zoom,
            settings.look,
            settings.frost,
            settings.backdrop.clone(),
        )
    };
    of(one) != of(other)
}

/// Applies the chosen look and zoom to every window. `notes` is the folder with
/// the user's own pictures.
pub(crate) fn apply(settings: &Settings, notes: &Path, cx: &mut App) {
    load_pictures(settings, notes, cx);
    paint(settings, cx);
}

fn paint(settings: &Settings, cx: &mut App) {
    let painted = Painted::of(cx);
    let tone = painted.pictures.as_ref().map(|pictures| pictures.tone);
    let is_dark = match (settings.theme, settings.look) {
        (ThemeChoice::Light, _) => false,
        (ThemeChoice::Dark, _) | (ThemeChoice::System, Look::Blueprint) => true,
        (ThemeChoice::System, Look::Classic | Look::Dots) => {
            ThemeMode::from(cx.window_appearance()).is_dark()
        }
        (ThemeChoice::System, Look::Glass) => {
            tone.is_none_or(|tone| tars_media::luminance(tone.average) < BRIGHT)
        }
    };
    let mut palette = Palette::of(settings.look, is_dark, settings.frost, tone.as_ref());
    if let Some(palette) = &mut palette {
        // Fonts that this computer lacks are left out. In tests there are none.
        let has = |font: &&str| painted.fonts.iter().any(|name| name == font);
        palette.font = palette.font.filter(has);
        palette.heading_font = palette.heading_font.filter(has);
    }
    let config = palette
        .as_ref()
        .map(|palette| Rc::new(palette.config(settings.look.label())));
    let painted = cx.global_mut::<Painted>();
    painted.look = settings.look;
    painted.palette = palette;
    painted.settings = Some(settings.clone());

    // What a look doesn't set would stay from the one before.
    let usual = Theme::default();
    let registry = gpui_component::ThemeRegistry::global(cx);
    let (light, dark) = (
        registry.default_light_theme().clone(),
        registry.default_dark_theme().clone(),
    );
    Theme::update(cx, |theme| {
        theme.radius = usual.radius;
        theme.radius_lg = usual.radius_lg;
        theme.font_family = usual.font_family.clone();
        theme.light_theme = light;
        theme.dark_theme = dark;
        // Every size in the window is relative to this one, so it acts as zoom.
        theme.font_size = px(BASE_FONT_SIZE * f32::from(settings.zoom) / 100.);
    });
    let mode = if is_dark {
        ThemeMode::Dark
    } else {
        ThemeMode::Light
    };
    match config {
        Some(config) => Theme::update(cx, |theme| theme.apply_config(&config)),
        None => Theme::change(mode, None, cx),
    }
}

/// Gets the picture for the glass look, if it isn't there yet.
fn load_pictures(settings: &Settings, notes: &Path, cx: &mut App) {
    let wanted =
        (settings.look == Look::Glass).then(|| (settings.backdrop.clone(), settings.frost));
    let painted = cx.global_mut::<Painted>();
    if painted.wanted == wanted {
        return;
    }
    painted.wanted = wanted.clone();
    let Some((choice, frost)) = wanted else {
        painted.loading = None;
        // Large pictures take much memory.
        let unused = painted.pictures.take();
        forget(unused, cx);
        return;
    };
    let notes = notes.to_owned();
    let made = cx.background_spawn(async move {
        make_pictures(&choice, frost, &notes).or_else(|| {
            // The file is gone, or can't be read any more.
            make_pictures(&BackdropChoice::default(), frost, &notes)
        })
    });
    let loading = cx.spawn(async move |cx| {
        let made = made.await;
        cx.update(|cx| {
            let painted = cx.global_mut::<Painted>();
            let unused = std::mem::replace(&mut painted.pictures, made);
            let settings = painted.settings.clone();
            forget(unused, cx);
            if let Some(settings) = settings {
                paint(&settings, cx);
            }
        });
    });
    // An older one that is still being made is no longer wanted.
    cx.global_mut::<Painted>().loading = Some(loading);
}

fn forget(pictures: Option<Pictures>, cx: &mut App) {
    if let Some(Pictures { sharp, soft, .. }) = pictures {
        cx.drop_image(sharp, None);
        cx.drop_image(soft, None);
    }
}

/// Slow, so never on the thread of the windows.
fn make_pictures(choice: &BackdropChoice, frost: Frost, notes: &Path) -> Option<Pictures> {
    let blur = match frost {
        Frost::Clear => 0.012,
        Frost::Balanced => 0.028,
        Frost::Frosted => 0.05,
    };
    let own;
    let source = match choice {
        BackdropChoice::Own(name) => {
            own = backdrop_path(notes, name)?;
            BackdropSource::File(&own)
        }
        BackdropChoice::Clouds => BackdropSource::Scene(Scene::Clouds),
        BackdropChoice::Aurora => BackdropSource::Scene(Scene::Aurora),
        BackdropChoice::Hills => BackdropSource::Scene(Scene::Hills),
        BackdropChoice::Silk => BackdropSource::Scene(Scene::Silk),
    };
    match tars_media::backdrop(source, blur) {
        Ok(made) => Some(Pictures {
            sharp: to_image(made.sharp)?,
            soft: to_image(made.soft)?,
            tone: made.tone,
        }),
        Err(error) => {
            tracing::warn!("could not read the background picture: {error}");
            None
        }
    }
}

fn palette(cx: &App) -> Option<&Palette> {
    Painted::of(cx).palette.as_ref()
}

/// The font for headings, if it isn't the one of the text.
pub(crate) fn heading_font(cx: &App) -> Option<SharedString> {
    palette(cx)?.heading_font.map(Into::into)
}

pub(crate) trait Headed: Styled + Sized {
    /// Large text in the lettering of the look.
    fn in_heading_font(self, cx: &App) -> Self {
        match heading_font(cx) {
            Some(font) => self.font_family(font),
            None => self,
        }
    }
}

impl<T: Styled> Headed for T {}

/// Small headings over a group. Two looks write them like the labels on a
/// device or a drawing.
pub(crate) fn label(text: &str, cx: &App) -> SharedString {
    match Painted::of(cx).look {
        Look::Classic | Look::Glass => text.to_owned().into(),
        Look::Dots | Look::Blueprint => text.to_uppercase().into(),
    }
}

/// Behind the place that is open in the sidebar.
pub(crate) fn open_place(cx: &App) -> Background {
    match palette(cx) {
        Some(palette) => palette.selected,
        None => solid_background(cx.theme().sidebar_accent),
    }
}

/// Text on the colour of links, such as the number of today.
pub(crate) fn on_link(cx: &App) -> Hsla {
    match palette(cx) {
        Some(palette) => palette::text_on(palette.link),
        None => gpui::white(),
    }
}

/// Something that lies on a pane, such as a card on a board.
pub(crate) fn card(cx: &App) -> Hsla {
    let painted = Painted::of(cx);
    match (&painted.palette, painted.look) {
        (Some(palette), Look::Glass) => palette.popover.opacity(0.6),
        (Some(palette), Look::Classic | Look::Dots | Look::Blueprint) => palette.popover,
        (None, _) => cx.theme().background,
    }
}

/// The classic look parts what is side by side with lines. The others have
/// space there.
pub(crate) fn has_panes(cx: &App) -> bool {
    palette(cx).is_some()
}

/// The bar at the top of a window, on the same background as the rest.
pub(crate) fn title_bar(cx: &App) -> TitleBar {
    let bar = TitleBar::new();
    if has_panes(cx) {
        bar.bg(gpui::transparent_black())
    } else {
        bar
    }
}

/// A small light beside what is open, in the look that has only one colour.
pub(crate) fn light(cx: &App) -> Option<gpui::Div> {
    let painted = Painted::of(cx);
    let palette = painted.palette.as_ref()?;
    (painted.look == Look::Dots).then(|| {
        div()
            .flex_none()
            .size(rems(0.4))
            .rounded_full()
            .bg(palette.mark)
    })
}

/// The icon of a place in the sidebar.
pub(crate) fn place_icon(is_open: bool, cx: &App) -> Hsla {
    match palette(cx) {
        Some(palette) if is_open => palette.mark,
        Some(_) | None => accent(cx),
    }
}

/// Background of the selected note, in the yellow that Apple Notes uses.
pub(crate) fn selected_note(cx: &App) -> Background {
    if let Some(palette) = palette(cx) {
        return palette.selected;
    }
    solid_background(if cx.theme().mode.is_dark() {
        hsla(43. / 360., 0.72, 0.32, 1.)
    } else {
        hsla(47. / 360., 1., 0.70, 1.)
    })
}

/// Colour of folder icons.
pub(crate) fn accent(cx: &App) -> Hsla {
    if let Some(palette) = palette(cx) {
        return palette.accent;
    }
    if cx.theme().mode.is_dark() {
        hsla(45. / 360., 0.95, 0.56, 1.)
    } else {
        hsla(41. / 360., 1., 0.44, 1.)
    }
}

/// One of Notion's colours, for text and icons.
pub(crate) fn tint(color: Color, cx: &App) -> Hsla {
    tints(cx)[color as usize]
}

fn tints(cx: &App) -> [Hsla; 9] {
    let tints = if cx.theme().mode.is_dark() {
        DARK_TEXT
    } else {
        LIGHT_TEXT
    };
    match palette(cx) {
        Some(palette) => palette.tints(tints),
        None => tints.map(|color| rgb(color).into()),
    }
}

/// The nine colours behind text.
fn background_tints(cx: &App) -> [Hsla; 9] {
    if palette(cx).is_some() {
        // See-through, so that they fit whatever is behind them.
        return tints(cx).map(|tint| tint.opacity(0.24));
    }
    let tints = if cx.theme().mode.is_dark() {
        DARK_BACKGROUND
    } else {
        LIGHT_BACKGROUND
    };
    tints.map(|color| rgb(color).into())
}

/// The blue of links. The theme's own link colour is the same as normal text.
pub(crate) fn link(cx: &App) -> Hsla {
    if let Some(palette) = palette(cx) {
        return palette.link;
    }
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
    let tints = tints(cx);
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
    EditorStyle {
        font: page_font(look.font, cx),
        heading_font: match look.font {
            PageFont::Default => heading_font(cx),
            PageFont::Serif | PageFont::Mono => None,
        },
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
        text_tints: tints(cx),
        background_tints: background_tints(cx),
    }
}
