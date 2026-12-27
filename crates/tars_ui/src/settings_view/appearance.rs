//! The section for the look of the app, and for the picture behind the glass.

use std::path::PathBuf;

use gpui::{
    Context, Div, FontWeight, Hsla, PathPromptOptions, Pixels, Role, SharedString, Stateful, div,
    img, pattern_slash, prelude::*, px, relative, rems, rgb,
};
use gpui_component::{
    ActiveTheme as _, Disableable as _, Icon, Sizable as _, button::Button, h_flex, v_flex,
};
use gpui_kit_assets::IconName;
use tars_media::DOT_FONT;

use super::{Adding, SettingsView};
use crate::{
    access::pressable,
    database::select,
    icons::{SmallPicture, backdrop_thumbnail},
    settings::{BackdropChoice, Frost, Look, ThemeChoice},
};

const PICTURE_WIDTH: f32 = 7.2;
const PICTURE_HEIGHT: f32 = 4.5;

/// The colours of the small window that shows what a look is like.
struct Sample {
    window: Hsla,
    pane: Hsla,
    edge: Hsla,
    ink: Hsla,
    mark: Hsla,
    font: Option<&'static str>,
    corners: Pixels,
    gap: Pixels,
}

impl Sample {
    fn of(look: Look, cx: &gpui::App) -> Self {
        let color = |hex: u32| Hsla::from(rgb(hex));
        match look {
            Look::Classic => Self {
                window: color(0xffffff),
                pane: gpui::transparent_black(),
                edge: gpui::transparent_black(),
                ink: color(0x2b2b2b),
                mark: color(0xffe066),
                font: None,
                corners: px(0.),
                gap: px(0.),
            },
            Look::Dots => Self {
                window: color(0x000000),
                pane: color(0x141414),
                edge: color(0x2b2b2b),
                ink: color(0xffffff),
                mark: color(0xd71921),
                font: Some(DOT_FONT),
                corners: px(7.),
                gap: px(4.),
            },
            Look::Glass => Self {
                window: color(0x4a607a),
                pane: gpui::black().opacity(0.42),
                edge: gpui::white().opacity(0.35),
                ink: color(0xffffff),
                mark: gpui::white().opacity(0.4),
                font: None,
                corners: px(6.),
                gap: px(5.),
            },
            Look::Blueprint => Self {
                window: color(0x10276b),
                pane: color(0x142f7d),
                edge: color(0xdbe6ff),
                ink: color(0xf2f6ff),
                mark: color(0xf2f6ff).opacity(0.6),
                font: cx
                    .text_system()
                    .all_font_names()
                    .iter()
                    .any(|name| name == "Segoe Print")
                    .then_some("Segoe Print"),
                corners: px(0.),
                gap: px(5.),
            },
        }
    }
}

impl SettingsView {
    /// The names of the user's pictures may have changed.
    pub(super) fn list_backdrops(&mut self, cx: &mut Context<Self>) {
        let names = self.library.update(cx, |library, cx| library.backdrops(cx));
        self.listing = Some(cx.spawn(async move |this, cx| {
            let names = names.await;
            // An error here only means that the settings were closed.
            this.update(cx, |this, cx| {
                this.backdrops = names;
                cx.notify();
            })
            .ok();
        }));
    }

    fn choose_backdrop(cx: &mut Context<Self>) {
        let paths = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some("Use Picture".into()),
        });
        cx.spawn(async move |this, cx| {
            // An error means that the dialog went away without an answer.
            let paths = paths.await.ok().and_then(Result::ok).flatten();
            let Some(path) = paths.and_then(|paths| paths.into_iter().next()) else {
                return;
            };
            // An error here only means that the settings were closed.
            this.update(cx, |this, cx| this.add_backdrop(path, cx)).ok();
        })
        .detach();
    }

    pub(super) fn add_backdrop(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        let added = self
            .library
            .update(cx, |library, cx| library.add_backdrop(path, cx));
        self.adding_backdrop = Adding::Busy;
        cx.notify();
        cx.spawn(async move |this, cx| {
            let added = added.await;
            // An error here only means that the settings were closed.
            this.update(cx, |this, cx| {
                this.adding_backdrop = match added {
                    Ok(name) => {
                        this.change(cx, |settings| {
                            settings.backdrop = BackdropChoice::Own(name);
                        });
                        this.list_backdrops(cx);
                        Adding::No
                    }
                    Err(why) => Adding::Failed(why),
                };
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn remove_backdrop(&mut self, name: &str, cx: &mut Context<Self>) {
        // First something else, so that the file is no longer needed.
        self.change(cx, |settings| settings.backdrop = BackdropChoice::default());
        let removed = self
            .library
            .update(cx, |library, cx| library.remove_backdrop(name, cx));
        cx.spawn(async move |this, cx| {
            removed.await;
            // An error here only means that the settings were closed.
            this.update(cx, |this, cx| this.list_backdrops(cx)).ok();
        })
        .detach();
    }

    /// Something to choose by its picture.
    fn tile(
        id: impl Into<SharedString>,
        label: SharedString,
        is_chosen: bool,
        picture: Div,
        cx: &Context<Self>,
    ) -> Stateful<Div> {
        let theme = cx.theme();
        let line = if is_chosen { theme.link } else { theme.border };
        v_flex()
            .id(id.into())
            .map(|tile| pressable(tile, Role::RadioButton, label.clone(), cx))
            .aria_selected(is_chosen)
            .w(rems(PICTURE_WIDTH))
            .gap_1()
            .cursor_pointer()
            .child(
                picture
                    .relative()
                    .w_full()
                    .h(rems(PICTURE_HEIGHT))
                    .overflow_hidden()
                    .rounded(px(8.))
                    .child(
                        // On top, so that it is never covered by a picture.
                        div()
                            .absolute()
                            .inset_0()
                            .rounded(px(8.))
                            .map(|frame| {
                                if is_chosen {
                                    frame.border_2()
                                } else {
                                    frame.border_1()
                                }
                            })
                            .border_color(line),
                    ),
            )
            .child(
                h_flex()
                    .gap_1()
                    .text_sm()
                    .when(is_chosen, |line| {
                        line.font_weight(FontWeight::SEMIBOLD)
                            .child(Icon::new(IconName::Check).xsmall())
                    })
                    .child(div().min_w_0().truncate().child(label)),
            )
    }

    /// A window with a sidebar and a note, as small as a stamp.
    fn sample(&self, look: Look, window: &mut gpui::Window, cx: &mut Context<Self>) -> Div {
        let sample = Sample::of(look, cx);
        let pane = || {
            v_flex()
                .h_full()
                .p_1p5()
                .gap_1()
                .bg(sample.pane)
                .rounded(sample.corners)
                .border_1()
                .border_color(sample.edge)
        };
        let line = |width: f32| {
            div()
                .w(relative(width))
                .h(px(2.))
                .bg(sample.ink.opacity(0.55))
        };
        let mark = div().w_full().h(px(8.)).rounded(sample.corners / 2.);
        let mark = match look {
            Look::Blueprint => mark.bg(pattern_slash(sample.mark, 1., 3.)),
            Look::Classic | Look::Glass => mark.bg(sample.mark),
            Look::Dots => mark.w(px(8.)).rounded_full().bg(sample.mark),
        };
        let backdrop = (look == Look::Glass)
            .then(|| self.settings(cx).backdrop.clone())
            .and_then(|choice| self.picture(&choice, window, cx));
        div().bg(sample.window).children(backdrop).child(
            h_flex()
                .absolute()
                .inset_0()
                .p(sample.gap)
                .gap(sample.gap)
                .child(
                    pane()
                        .w(relative(0.34))
                        .child(line(0.7))
                        .child(mark)
                        .child(line(0.9))
                        .child(line(0.6)),
                )
                .child(
                    pane()
                        .flex_1()
                        .child(
                            div()
                                .when_some(sample.font, |title, font| title.font_family(font))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_size(px(13.))
                                .line_height(px(16.))
                                .text_color(sample.ink)
                                .child("Aa"),
                        )
                        .child(line(0.95))
                        .child(line(0.8))
                        .child(line(0.88)),
                ),
        )
    }

    fn picture(
        &self,
        choice: &BackdropChoice,
        window: &mut gpui::Window,
        cx: &mut Context<Self>,
    ) -> Option<impl IntoElement + use<>> {
        match backdrop_thumbnail(choice, &self.library, window, cx) {
            SmallPicture::Ready(image) => Some(
                img(image)
                    .absolute()
                    .inset_0()
                    .size_full()
                    .rounded(px(8.))
                    .object_fit(gpui::ObjectFit::Cover),
            ),
            SmallPicture::Loading | SmallPicture::Failed => None,
        }
    }

    pub(super) fn appearance(&self, window: &mut gpui::Window, cx: &mut Context<Self>) -> Div {
        let settings = self.settings(cx).clone();
        let looks = Look::ALL.map(|look| {
            let sample = self.sample(look, window, cx);
            Self::tile(
                format!("look-{look:?}"),
                look.label().into(),
                settings.look == look,
                sample,
                cx,
            )
            .debug_selector(move || format!("look-{look:?}"))
            .on_click(cx.listener(move |this, _, _, cx| {
                this.change(cx, |settings| settings.look = look);
            }))
        });
        let colors = ThemeChoice::of(settings.look);
        let now = if colors.contains(&settings.theme) {
            settings.theme
        } else {
            ThemeChoice::System
        };
        let colors = colors
            .iter()
            .map(|theme| (theme.label(settings.look).into(), *theme))
            .collect();
        let line = Self::line("Colours").child(select(
            "theme",
            &now,
            colors,
            cx,
            |this: &mut Self, theme, _, cx| {
                this.change(cx, |settings| settings.theme = theme);
            },
        ));
        v_flex()
            .gap_2()
            .child(h_flex().flex_wrap().items_start().gap_2p5().children(looks))
            .child(line)
            .when(settings.look == Look::Glass, |section| {
                section
                    .child(self.backdrop_tiles(&settings.backdrop, window, cx))
                    .child(self.frost(settings.frost, cx))
            })
    }

    fn frost(&self, now: Frost, cx: &mut Context<Self>) -> Div {
        let frosts = Frost::ALL.map(|frost| (frost.label().into(), frost));
        v_flex()
            .child(Self::line("Glass").child(select(
                "frost",
                &now,
                frosts.into(),
                cx,
                |this: &mut Self, frost, _, cx| {
                    this.change(cx, |settings| settings.frost = frost);
                },
            )))
            .child(Self::note(
                "Behind a bright picture the glass gets darker, so that text can be read.",
                cx,
            ))
    }

    fn backdrop_tiles(
        &self,
        now: &BackdropChoice,
        window: &mut gpui::Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let own = self.backdrops.iter().cloned().map(BackdropChoice::Own);
        let choices: Vec<BackdropChoice> = BackdropChoice::SCENES.into_iter().chain(own).collect();
        let tiles: Vec<_> = choices
            .into_iter()
            .map(|choice| {
                let picture = self.picture(&choice, window, cx);
                let label = SharedString::from(choice.label().to_owned());
                let id = format!("backdrop-{choice:?}");
                Self::tile(
                    id.clone(),
                    label,
                    choice == *now,
                    div().bg(cx.theme().muted).children(picture),
                    cx,
                )
                .debug_selector(move || id)
                .on_click(cx.listener(move |this, _, _, cx| {
                    let choice = choice.clone();
                    this.change(cx, |settings| settings.backdrop = choice);
                }))
            })
            .collect();
        let (is_busy, problem) = match &self.adding_backdrop {
            Adding::No => (false, None),
            Adding::Busy => (true, None),
            Adding::Failed(why) => (false, Some(why.clone())),
        };
        let remove = match now {
            BackdropChoice::Own(name) => {
                let name = name.clone();
                Some(
                    Button::new("remove-backdrop")
                        .small()
                        .label("Remove")
                        .tooltip("Removes the copy in Tars. Your own file stays.")
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.remove_backdrop(&name, cx);
                        })),
                )
            }
            BackdropChoice::Clouds
            | BackdropChoice::Aurora
            | BackdropChoice::Hills
            | BackdropChoice::Silk => None,
        };
        v_flex()
            .gap_2()
            .child(
                Self::line("Background").children(remove).child(
                    Button::new("choose-backdrop")
                        .small()
                        .label(if is_busy {
                            "Copying…"
                        } else {
                            "Choose picture…"
                        })
                        .disabled(is_busy)
                        .on_click(cx.listener(|_, _, _, cx| Self::choose_backdrop(cx))),
                ),
            )
            .children(problem.map(|why| div().text_sm().text_color(cx.theme().danger).child(why)))
            .child(h_flex().flex_wrap().items_start().gap_2p5().children(tiles))
    }
}
