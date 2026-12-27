//! The colours of each look, and the sums that keep text on them readable.

use gpui::{Background, Hsla, Rgba, SharedString, pattern_slash, rgb, solid_background};
use gpui_component::{ThemeConfig, ThemeConfigColors, ThemeMode};
use tars_media::{DOT_FONT, Rgb, Tone};

use crate::settings::{Frost, Look};

/// What text needs at least, by the usual rules for readable text.
const TEXT: f32 = 4.5;
/// Hand lettering that comes with Windows.
const HAND: &str = "Segoe Print";
const DRAWN: &str = "Bahnschrift";

/// Everything a look draws with. The classic look has none, and keeps the
/// colours of the widgets.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Palette {
    pub(super) is_dark: bool,
    /// Behind the panes.
    pub(super) window: Hsla,
    /// A pane as one solid colour. Glass has it only roughly.
    pub(super) pane: Hsla,
    /// On the picture behind a pane of glass.
    pub(super) glass: Hsla,
    pub(super) popover: Hsla,
    pub(super) ink: Hsla,
    pub(super) faint: Hsla,
    pub(super) line: Hsla,
    /// Around a pane.
    pub(super) edge: Hsla,
    /// A grid or dots that are hardly there.
    pub(super) grid: Hsla,
    /// Behind quiet parts such as code.
    pub(super) fill: Hsla,
    /// Under the mouse.
    pub(super) hover: Hsla,
    pub(super) selected: Background,
    pub(super) selection: Hsla,
    /// Folders and other small icons.
    pub(super) accent: Hsla,
    /// The one that is open.
    pub(super) mark: Hsla,
    pub(super) link: Hsla,
    /// The main button.
    pub(super) button: Hsla,
    pub(super) on_button: Hsla,
    pub(super) danger: Hsla,
    pub(super) radius: usize,
    pub(super) radius_lg: usize,
    pub(super) font: Option<&'static str>,
    pub(super) heading_font: Option<&'static str>,
}

fn hex(value: u32) -> Hsla {
    rgb(value).into()
}

fn from_media(Rgb(red, green, blue): Rgb) -> Hsla {
    rgb((u32::from(red) << 16) | (u32::from(green) << 8) | u32::from(blue)).into()
}

fn luminance(color: Hsla) -> f32 {
    let Rgba { r, g, b, .. } = color.into();
    let whole = |part: f32| (part * 255.).round() as u8;
    tars_media::luminance(Rgb(whole(r), whole(g), whole(b)))
}

/// How well one solid colour can be read on another, from 1 to 21.
pub(super) fn contrast(one: Hsla, other: Hsla) -> f32 {
    let (one, other) = (luminance(one), luminance(other));
    (one.max(other) + 0.05) / (one.min(other) + 0.05)
}

fn mix(from: Hsla, to: Hsla, amount: f32) -> Hsla {
    let (from, to) = (Rgba::from(from), Rgba::from(to));
    let part = |from: f32, to: f32| from + (to - from) * amount;
    Rgba {
        r: part(from.r, to.r),
        g: part(from.g, to.g),
        b: part(from.b, to.b),
        a: part(from.a, to.a),
    }
    .into()
}

/// The colour as it looks in front of another one.
fn over(front: Hsla, behind: Hsla) -> Hsla {
    mix(behind, front.alpha(1.), front.a)
}

/// The same colour, made lighter or darker until it can be read.
pub(super) fn readable(color: Hsla, on: Hsla, is_dark: bool) -> Hsla {
    let end = if is_dark {
        gpui::white()
    } else {
        gpui::black()
    };
    // Only its lightness changes, so that it stays the same colour.
    (0..=40)
        .map(|step| Hsla {
            l: color.l + (end.l - color.l) * (step as f32 / 40.),
            ..color
        })
        .find(|color| contrast(*color, on) >= TEXT)
        .unwrap_or(end)
}

/// Black or white, whichever can be read best.
pub(super) fn text_on(color: Hsla) -> Hsla {
    let (black, white) = (gpui::black(), gpui::white());
    if contrast(white, color) >= contrast(black, color) {
        white
    } else {
        black
    }
}

impl Palette {
    /// `tone` is the picture behind the glass, once it is known.
    pub(super) fn of(look: Look, is_dark: bool, frost: Frost, tone: Option<&Tone>) -> Option<Self> {
        match look {
            Look::Classic => None,
            Look::Dots => Some(Self::dots(is_dark)),
            Look::Glass => Some(Self::glass(is_dark, frost, tone)),
            Look::Blueprint => Some(Self::blueprint(is_dark)),
        }
    }

    fn dots(is_dark: bool) -> Self {
        let red = hex(0xd71921);
        let pick = |dark: u32, light: u32| hex(if is_dark { dark } else { light });
        let pane = pick(0x0e0e0e, 0xffffff);
        let fill = pick(0x1f1f1f, 0xececec);
        Self {
            is_dark,
            window: pick(0x000000, 0xe4e4e4),
            pane,
            glass: pane,
            popover: pick(0x1a1a1a, 0xffffff),
            ink: pick(0xffffff, 0x0a0a0a),
            faint: pick(0x9b9b9b, 0x626262),
            line: pick(0x2b2b2b, 0xdedede),
            edge: pick(0x222222, 0xd8d8d8),
            grid: pick(0x2a2a2a, 0xc4c4c4),
            fill,
            hover: pick(0x1c1c1c, 0xf1f1f1),
            selected: solid_background(pick(0x2a2a2a, 0xe6e6e6)),
            selection: red.opacity(0.35),
            accent: pick(0xc9c9c9, 0x3c3c3c),
            mark: red,
            link: readable(red, pane, is_dark),
            button: pick(0xffffff, 0x0a0a0a),
            on_button: pick(0x0a0a0a, 0xffffff),
            danger: readable(red, pane, is_dark),
            radius: 12,
            radius_lg: 22,
            font: None,
            heading_font: Some(DOT_FONT),
        }
    }

    fn blueprint(is_dark: bool) -> Self {
        let pick = |dark: u32, light: u32| hex(if is_dark { dark } else { light });
        let ink = pick(0xf2f6ff, 0x16307c);
        let pane = pick(0x142f7d, 0xf7f9fe);
        Self {
            is_dark,
            window: pick(0x10276b, 0xe9eef9),
            pane,
            glass: pane,
            popover: pick(0x1a388e, 0xffffff),
            ink,
            faint: pick(0xb4c6f2, 0x4d64a6),
            line: ink.opacity(0.32),
            edge: ink.opacity(0.85),
            grid: ink.opacity(if is_dark { 0.055 } else { 0.07 }),
            fill: ink.opacity(0.10),
            hover: ink.opacity(0.10),
            selected: pattern_slash(ink.opacity(if is_dark { 0.26 } else { 0.2 }), 1.2, 5.),
            selection: ink.opacity(0.28),
            accent: pick(0xdbe6ff, 0x2a4bad),
            mark: pick(0xffffff, 0x16307c),
            link: readable(pick(0x9fd0ff, 0x1d4fd0), pane, is_dark),
            button: pick(0xf2f6ff, 0x16307c),
            on_button: pick(0x142f7d, 0xffffff),
            danger: readable(pick(0xff9b8a, 0xc23b2a), pane, is_dark),
            radius: 2,
            radius_lg: 3,
            font: Some(DRAWN),
            heading_font: Some(HAND),
        }
    }

    fn glass(is_dark: bool, frost: Frost, tone: Option<&Tone>) -> Self {
        // Until the picture is there.
        let evening = Tone {
            average: Rgb(74, 96, 122),
            accent: None,
            darkest: Rgb(74, 96, 122),
            lightest: Rgb(74, 96, 122),
        };
        let tone = tone.unwrap_or(&evening);
        let average = from_media(tone.average);
        let (ink, shade) = if is_dark {
            (gpui::white(), mix(average, gpui::black(), 0.72))
        } else {
            let ink = mix(average, gpui::black(), 0.88);
            (ink, mix(average, gpui::white(), 0.86))
        };
        // The part of the picture where text is hardest to read.
        let worst = from_media(if is_dark { tone.lightest } else { tone.darkest });
        let start = match frost {
            Frost::Clear => 0.22,
            Frost::Balanced => 0.42,
            Frost::Frosted => 0.66,
        };
        let faint = ink.opacity(if is_dark { 0.78 } else { 0.74 });
        let selected = ink.opacity(if is_dark { 0.20 } else { 0.12 });
        let is_readable = |glass: Hsla| {
            let pane = over(glass, worst);
            contrast(over(faint, pane), pane) >= TEXT && contrast(ink, over(selected, pane)) >= TEXT
        };
        // The glass gets thicker until all text on it can be read.
        let glass = (0..=50)
            .map(|step| shade.opacity(start + (1. - start) * step as f32 / 50.))
            .find(|glass| is_readable(*glass))
            .unwrap_or(shade);
        let pane = over(glass, average);
        let hardest = over(glass, worst);
        // Blurring made it paler than it is in the picture.
        let accent = tone.accent.map_or(ink, |accent| {
            let accent = from_media(accent);
            Hsla {
                s: (accent.s * 1.5).min(0.95),
                ..accent
            }
        });
        Self {
            is_dark,
            window: average,
            pane,
            glass,
            popover: mix(shade, average, if is_dark { 0.22 } else { 0.06 }),
            ink,
            faint,
            line: ink.opacity(0.16),
            edge: gpui::white().opacity(if is_dark { 0.24 } else { 0.6 }),
            grid: ink.opacity(0.),
            fill: ink.opacity(0.10),
            hover: ink.opacity(0.10),
            selected: solid_background(selected),
            selection: accent.opacity(0.42),
            accent: readable(accent, hardest, is_dark),
            mark: readable(accent, hardest, is_dark),
            link: readable(accent, hardest, is_dark),
            button: ink,
            on_button: shade,
            danger: readable(hex(0xff6b61), hardest, is_dark),
            radius: 10,
            radius_lg: 18,
            font: None,
            heading_font: None,
        }
    }

    /// The nine colours of text, readable on this look.
    pub(super) fn tints(&self, tints: [u32; 9]) -> [Hsla; 9] {
        tints.map(|tint| readable(hex(tint), self.pane, self.is_dark))
    }

    /// The colours for the widgets.
    pub(super) fn config(&self, name: &'static str) -> ThemeConfig {
        let text = |color: Hsla| {
            let Rgba { r, g, b, a } = color.into();
            let whole = |part: f32| (part * 255.).round() as u8;
            let [r, g, b, a] = [r, g, b, a].map(whole);
            Some(SharedString::from(format!("#{r:02x}{g:02x}{b:02x}{a:02x}")))
        };
        let nothing = text(gpui::transparent_black());
        let mut colors = ThemeConfigColors::default();
        colors.background = text(self.pane);
        colors.foreground = text(self.ink);
        colors.muted = text(self.fill);
        colors.muted_foreground = text(self.faint);
        colors.border = text(self.line);
        colors.input = text(self.line);
        colors.ring = text(self.link);
        colors.caret = text(self.ink);
        colors.accent = text(self.hover);
        colors.accent_foreground = text(self.ink);
        colors.popover = text(self.popover);
        colors.popover_foreground = text(self.ink);
        colors.primary = text(self.button);
        colors.primary_hover = text(self.button.opacity(0.88));
        colors.primary_active = text(self.button.opacity(0.76));
        colors.primary_foreground = text(self.on_button);
        colors.secondary = text(self.fill);
        colors.secondary_hover = text(self.hover);
        colors.secondary_active = text(self.hover);
        colors.secondary_foreground = text(self.ink);
        colors.link = text(self.link);
        colors.selection = text(self.selection);
        colors.danger = text(self.danger);
        colors.danger_foreground = text(self.popover);
        colors.drag_border = text(self.link);
        colors.drop_target = text(self.link.opacity(0.25));
        colors.list = nothing.clone();
        colors.list_even = nothing.clone();
        colors.list_head = nothing.clone();
        colors.list_hover = text(self.hover);
        colors.list_active = text(self.hover);
        colors.list_active_border = text(self.link);
        colors.table = nothing.clone();
        colors.table_even = nothing.clone();
        colors.table_head = nothing.clone();
        colors.table_head_foreground = text(self.faint);
        colors.table_hover = text(self.hover);
        colors.table_row_border = text(self.line);
        colors.sidebar = nothing.clone();
        colors.sidebar_foreground = text(self.ink);
        colors.sidebar_border = text(self.line);
        colors.sidebar_accent = text(self.fill);
        colors.sidebar_accent_foreground = text(self.ink);
        colors.sidebar_primary = text(self.button);
        colors.sidebar_primary_foreground = text(self.on_button);
        colors.tab = nothing.clone();
        colors.tab_bar = nothing.clone();
        colors.tab_active = text(self.fill);
        colors.tab_foreground = text(self.faint);
        colors.tab_active_foreground = text(self.ink);
        colors.title_bar = nothing.clone();
        colors.title_bar_border = nothing.clone();
        colors.status_bar = nothing.clone();
        colors.switch = text(mix(self.pane, self.ink, 0.38));
        colors.switch_thumb = text(self.pane);
        colors.slider_bar = text(self.button);
        colors.progress_bar = text(self.button);
        colors.skeleton = text(self.fill);
        colors.group_box = text(self.fill);
        colors.scrollbar = nothing;
        colors.scrollbar_thumb = text(self.ink.opacity(0.35));
        colors.scrollbar_thumb_hover = text(self.ink.opacity(0.6));
        colors.overlay = text(gpui::black().opacity(0.45));
        colors.window_border = text(self.line);

        let mut config = ThemeConfig::default();
        config.name = name.into();
        config.mode = if self.is_dark {
            ThemeMode::Dark
        } else {
            ThemeMode::Light
        };
        config.radius = Some(self.radius);
        config.radius_lg = Some(self.radius_lg);
        config.font_family = self.font.map(Into::into);
        config.colors = colors;
        config
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn assert_readable(palette: &Palette, behind: Hsla, what: &str) {
        for (name, color) in [
            ("text", palette.ink),
            ("grey text", palette.faint),
            ("icons", palette.accent),
            ("links", palette.link),
            ("danger", palette.danger),
        ] {
            let ratio = contrast(over(color, behind), behind);
            assert!(ratio >= TEXT, "{name} on {what}: {ratio:.2}");
        }
    }

    #[test]
    fn text_can_be_read_in_every_look() {
        for look in [Look::Dots, Look::Blueprint] {
            for is_dark in [true, false] {
                let palette = Palette::of(look, is_dark, Frost::default(), None).unwrap();
                assert_readable(&palette, palette.pane, &format!("{look:?} {is_dark}"));
                let ratio = contrast(palette.on_button, palette.button);
                assert!(ratio >= TEXT, "the main button of {look:?}: {ratio}");
                let ratio = contrast(palette.ink, palette.popover);
                assert!(ratio >= TEXT, "menus of {look:?}: {ratio}");
            }
        }
        assert_eq!(Palette::of(Look::Classic, true, Frost::Clear, None), None);
    }

    #[test]
    fn text_on_glass_can_be_read_in_front_of_any_picture() {
        let shades = [0, 60, 128, 190, 255];
        let colors = shades.into_iter().flat_map(|red| {
            shades
                .into_iter()
                .flat_map(move |green| shades.map(|blue| Rgb(red, green, blue)))
        });
        for average in colors {
            // A picture that has both black and white parts.
            let tone = Tone {
                average,
                accent: Some(average),
                darkest: Rgb(0, 0, 0),
                lightest: Rgb(255, 255, 255),
            };
            for is_dark in [true, false] {
                for frost in Frost::ALL {
                    let palette = Palette::of(Look::Glass, is_dark, frost, Some(&tone)).unwrap();
                    let worst = if is_dark {
                        gpui::white()
                    } else {
                        gpui::black()
                    };
                    let what = format!("{average:?} {is_dark} {frost:?}");
                    assert_readable(&palette, over(palette.glass, worst), &what);
                    assert!(contrast(palette.ink, palette.popover) >= TEXT, "{what}");
                }
            }
        }
    }

    #[test]
    fn a_dark_picture_shines_through_more_than_a_bright_one() {
        let glass = |lightest| {
            let tone = Tone {
                average: Rgb(40, 50, 60),
                accent: None,
                darkest: Rgb(0, 0, 0),
                lightest,
            };
            Palette::glass(true, Frost::Clear, Some(&tone)).glass.a
        };
        assert!(glass(Rgb(60, 70, 80)) < 0.25);
        assert!(glass(Rgb(250, 250, 250)) > 0.5);
    }
}
