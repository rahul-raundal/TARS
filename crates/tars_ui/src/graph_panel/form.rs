//! The settings of a graph.

use gpui::{
    AnyElement, ClickEvent, Context, Entity, SharedString, Subscription, WeakEntity, Window, div,
    prelude::*, rems,
};
use gpui_component::{
    ActiveTheme as _, Icon, Sizable as _, WindowExt as _,
    button::{Button, ButtonVariants as _},
    h_flex,
    input::{Input, InputEvent, InputState},
    menu::{DropdownMenu as _, PopupMenuItem},
    slider::{Slider, SliderEvent, SliderState},
    switch::Switch,
    v_flex,
};
use gpui_kit_assets::IconName;
use tars_core::Color;
use tars_graph::{GraphSettings, Group};

use super::{GraphPanel, Scope};
use crate::theme;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Section {
    Filters,
    Groups,
    Display,
    Forces,
}

impl Section {
    const fn label(self) -> &'static str {
        match self {
            Self::Filters => "Filters",
            Self::Groups => "Groups",
            Self::Display => "Display",
            Self::Forces => "Forces",
        }
    }
}

/// A number that a slider changes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Amount {
    Depth,
    TextFade,
    DotSize,
    LineWidth,
    Center,
    Repel,
    Link,
    Distance,
}

impl Amount {
    const ALL: [Self; 8] = [
        Self::Depth,
        Self::TextFade,
        Self::DotSize,
        Self::LineWidth,
        Self::Center,
        Self::Repel,
        Self::Link,
        Self::Distance,
    ];

    const fn label(self) -> &'static str {
        match self {
            Self::Depth => "Depth",
            Self::TextFade => "Text fade",
            Self::DotSize => "Dot size",
            Self::LineWidth => "Line thickness",
            Self::Center => "Centre force",
            Self::Repel => "Repel force",
            Self::Link => "Link force",
            Self::Distance => "Link distance",
        }
    }

    /// The lowest and highest value, and the size of a step.
    const fn range(self) -> (f32, f32, f32) {
        match self {
            Self::Depth => (1., 5., 1.),
            Self::TextFade => (-3., 3., 0.1),
            Self::DotSize | Self::LineWidth => (0.1, 5., 0.1),
            Self::Center | Self::Link => (0., 1., 0.01),
            Self::Repel => (0., 20., 0.5),
            Self::Distance => (30., 500., 5.),
        }
    }

    fn get(self, settings: &GraphSettings) -> f32 {
        match self {
            Self::Depth => f32::from(settings.around.depth),
            Self::TextFade => settings.text_fade,
            Self::DotSize => settings.dot_size,
            Self::LineWidth => settings.line_width,
            Self::Center => settings.center,
            Self::Repel => settings.repel,
            Self::Link => settings.link,
            Self::Distance => settings.distance,
        }
    }

    const fn set(self, settings: &mut GraphSettings, value: f32) {
        let slot = match self {
            // The slider only has whole numbers from 1 to 5.
            Self::Depth => {
                settings.around.depth = value.round() as u8;
                return;
            }
            Self::TextFade => &mut settings.text_fade,
            Self::DotSize => &mut settings.dot_size,
            Self::LineWidth => &mut settings.line_width,
            Self::Center => &mut settings.center,
            Self::Repel => &mut settings.repel,
            Self::Link => &mut settings.link,
            Self::Distance => &mut settings.distance,
        };
        *slot = value;
    }
}

/// The widgets that hold a state of their own.
pub(super) struct Form {
    search: Entity<InputState>,
    /// In the order of the groups in the settings.
    groups: Vec<Entity<InputState>>,
    /// In the order of [`Amount::ALL`].
    sliders: Vec<Entity<SliderState>>,
    _subscriptions: Vec<Subscription>,
}

impl Form {
    pub(super) fn new(
        settings: &GraphSettings,
        window: &mut Window,
        cx: &mut Context<GraphPanel>,
    ) -> Self {
        let mut subscriptions = Vec::new();
        let mut input = |text: &str, hint: &'static str, window: &mut Window| {
            let text = text.to_owned();
            cx.new(|cx| {
                InputState::new(window, cx)
                    .placeholder(hint)
                    .default_value(text)
            })
        };
        let search = input(&settings.search, "Words, #tag or folder:name", window);
        let groups: Vec<_> = settings
            .groups
            .iter()
            .map(|group| input(&group.search, "Words, #tag or folder:name", window))
            .collect();
        subscriptions.push(cx.subscribe(&search, |this, search, event, cx| {
            if matches!(event, InputEvent::Change) {
                let text = search.read(cx).value().to_string();
                this.change_settings(cx, |settings| settings.search = text);
            }
        }));
        for (index, group) in groups.iter().enumerate() {
            subscriptions.push(cx.subscribe(group, move |this, search, event, cx| {
                if matches!(event, InputEvent::Change) {
                    let text = search.read(cx).value().to_string();
                    this.change_settings(cx, |settings| {
                        if let Some(group) = settings.groups.get_mut(index) {
                            group.search = text;
                        }
                    });
                }
            }));
        }
        let sliders = Amount::ALL.map(|amount| {
            let (min, max, step) = amount.range();
            let value = amount.get(settings);
            let slider = cx.new(|_| {
                SliderState::new()
                    .min(min)
                    .max(max)
                    .step(step)
                    .default_value(value)
            });
            subscriptions.push(
                cx.subscribe(&slider, move |this, _, event, cx| match event {
                    SliderEvent::Change(value) => {
                        this.try_settings(cx, |settings| amount.set(settings, value.end()));
                    }
                    SliderEvent::Release(value) => {
                        this.change_settings(cx, |settings| amount.set(settings, value.end()));
                    }
                }),
            );
            slider
        });
        Self {
            search,
            groups,
            sliders: sliders.into(),
            _subscriptions: subscriptions,
        }
    }
}

fn color_label(color: Color) -> String {
    let (first, rest) = color.name().split_at(1);
    first.to_uppercase() + rest
}

/// Switches: a label, whether it is on and how to change it.
type Toggle = (&'static str, bool, fn(&mut GraphSettings, bool));

impl GraphPanel {
    pub(super) fn render_form(&self, form: &Form, cx: &mut Context<Self>) -> AnyElement {
        let settings = &self.settings;
        let search = Input::new(&form.search).small().cleanable(true);
        let filters: [Toggle; 6] = [
            ("Tags", settings.tags, |settings, on| settings.tags = on),
            ("Attachments", settings.attachments, |settings, on| {
                settings.attachments = on;
            }),
            (
                "Existing pages only",
                settings.existing_only,
                |settings, on| settings.existing_only = on,
            ),
            ("Pages without links", settings.orphans, |settings, on| {
                settings.orphans = on
            }),
            ("Lines to sub-pages", settings.sub_pages, |settings, on| {
                settings.sub_pages = on
            }),
            ("Database relations", settings.relations, |settings, on| {
                settings.relations = on
            }),
        ];
        // Every dot around a page has a link, so that filter has no use there.
        let around = match self.scope {
            Scope::Everything => Vec::new(),
            Scope::AroundPage(_) => {
                let around = settings.around;
                let toggles: [Toggle; 3] = [
                    ("Incoming links", around.incoming, |settings, on| {
                        settings.around.incoming = on;
                    }),
                    ("Outgoing links", around.outgoing, |settings, on| {
                        settings.around.outgoing = on;
                    }),
                    ("Neighbour links", around.neighbors, |settings, on| {
                        settings.around.neighbors = on;
                    }),
                ];
                let toggles = toggles.map(|toggle| Self::toggle(toggle, cx));
                std::iter::once(Self::slider(form, Amount::Depth, cx))
                    .chain(toggles)
                    .collect()
            }
        };
        let is_around = matches!(self.scope, Scope::AroundPage(_));
        let filters = filters
            .into_iter()
            .filter(|(label, ..)| !(is_around && *label == "Pages without links"))
            .map(|toggle| Self::toggle(toggle, cx))
            .collect::<Vec<_>>();
        let filters = v_flex()
            .gap_2()
            .children(around)
            .child(search)
            .children(filters)
            .child(self.folders(cx));
        let groups = self.groups(form, cx);
        let arrows: Toggle = ("Arrows", settings.arrows, |settings, on| {
            settings.arrows = on;
        });
        let display = v_flex().gap_2().child(Self::toggle(arrows, cx)).children(
            [Amount::TextFade, Amount::DotSize, Amount::LineWidth]
                .map(|amount| Self::slider(form, amount, cx)),
        );
        let forces = v_flex().gap_2().children(
            [
                Amount::Center,
                Amount::Repel,
                Amount::Link,
                Amount::Distance,
            ]
            .map(|amount| Self::slider(form, amount, cx)),
        );
        v_flex()
            .p_2()
            .gap_1()
            .text_sm()
            .child(self.section(Section::Filters, filters, cx))
            .child(self.section(Section::Groups, groups, cx))
            .child(self.section(Section::Display, display, cx))
            .child(self.section(Section::Forces, forces, cx))
            .child(
                Button::new("graph-defaults")
                    .ghost()
                    .small()
                    .icon(Icon::new(IconName::RotateCcw))
                    .label("Restore defaults")
                    .on_click(cx.listener(|this, _, window, cx| this.restore(window, cx))),
            )
            .into_any_element()
    }

    fn section(
        &self,
        section: Section,
        content: impl IntoElement,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let is_open = !self.folded.contains(&section);
        let icon = if is_open {
            IconName::ChevronDown
        } else {
            IconName::ChevronRight
        };
        let content = is_open.then(|| div().px_2().pt_1().pb_2().child(content));
        v_flex()
            .child(
                h_flex()
                    .id(section.label())
                    .gap_1()
                    .px_1()
                    .py_1()
                    .rounded(cx.theme().radius)
                    .cursor_pointer()
                    .hover(|row| row.bg(cx.theme().accent))
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .child(Icon::new(icon).small())
                    .child(section.label())
                    .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                        if this.folded.contains(&section) {
                            this.folded.retain(|folded| *folded != section);
                        } else {
                            this.folded.push(section);
                        }
                        cx.notify();
                    })),
            )
            .children(content)
            .into_any_element()
    }

    fn toggle((label, is_on, set): Toggle, cx: &Context<Self>) -> AnyElement {
        h_flex()
            .justify_between()
            .child(label)
            .child(
                Switch::new(label)
                    .small()
                    .checked(is_on)
                    .accessibility_label(label)
                    .on_click(cx.listener(move |this, is_on: &bool, _, cx| {
                        this.change_settings(cx, |settings| set(settings, *is_on));
                    })),
            )
            .into_any_element()
    }

    fn slider(form: &Form, amount: Amount, cx: &Context<Self>) -> AnyElement {
        let index = Amount::ALL.iter().position(|other| *other == amount);
        let state = index.and_then(|index| form.sliders.get(index));
        v_flex()
            .gap_1()
            .child(
                div()
                    .text_xs()
                    .text_color(cx.theme().muted_foreground)
                    .child(amount.label()),
            )
            // Room for the knob at both ends.
            .children(state.map(|state| {
                div()
                    .px_2()
                    .child(Slider::new(state).accessibility_label(amount.label()))
            }))
            .into_any_element()
    }

    fn folders(&self, cx: &Context<Self>) -> impl IntoElement + use<> {
        let library = self.library.read(cx);
        let mut folders: Vec<_> = library
            .all_folders()
            .filter(|folder| folder.rules.is_none())
            .map(|folder| {
                let is_hidden = self.settings.hidden_folders.contains(&folder.id);
                (
                    folder.id,
                    SharedString::from(folder.name.clone()),
                    is_hidden,
                )
            })
            .collect();
        folders.sort_by_key(|(_, name, _)| name.to_lowercase());
        let hidden = folders.iter().filter(|(.., is_hidden)| *is_hidden).count();
        let label = match hidden {
            0 => "None".to_owned(),
            1 => "1 folder".to_owned(),
            count => format!("{count} folders"),
        };
        let this = cx.weak_entity();
        h_flex().justify_between().child("Hidden folders").child(
            Button::new("graph-folders")
                .outline()
                .xsmall()
                .label(label)
                .dropdown_menu(move |menu, _, _| {
                    if folders.is_empty() {
                        return menu.label("You have no folders");
                    }
                    folders.iter().fold(menu, |menu, (id, name, is_hidden)| {
                        let id = *id;
                        menu.item(Self::item(&this, name.clone(), *is_hidden, move |all| {
                            if all.hidden_folders.contains(&id) {
                                all.hidden_folders.retain(|hidden| *hidden != id);
                            } else {
                                all.hidden_folders.push(id);
                            }
                        }))
                    })
                }),
        )
    }

    fn item(
        this: &WeakEntity<Self>,
        label: impl Into<SharedString>,
        is_on: bool,
        change: impl Fn(&mut GraphSettings) + 'static,
    ) -> PopupMenuItem {
        let this = this.clone();
        PopupMenuItem::new(label)
            .checked(is_on)
            .on_click(move |_, _, cx| {
                // An error here only means the window is closing.
                this.update(cx, |this, cx| this.change_settings(cx, &change))
                    .ok();
            })
    }

    fn groups(&self, form: &Form, cx: &Context<Self>) -> impl IntoElement + use<> {
        let tints = theme::graph(cx).tints;
        let rows = self.settings.groups.iter().zip(&form.groups).enumerate();
        let rows: Vec<_> = rows
            .map(|(index, (group, input))| {
                let current = group.color;
                let this = cx.weak_entity();
                let dot = div()
                    .size(rems(0.85))
                    .rounded_full()
                    .bg(tints[current as usize]);
                h_flex()
                    .gap_1()
                    .child(
                        Button::new(("group-color", index))
                            .ghost()
                            .small()
                            .tooltip("Colour")
                            .child(dot)
                            .dropdown_menu(move |menu, _, _| {
                                Color::ALL.into_iter().fold(menu, |menu, color| {
                                    let tint = tints[color as usize];
                                    let icon = Icon::new(IconName::Circle).text_color(tint);
                                    menu.item(
                                        Self::item(
                                            &this,
                                            color_label(color),
                                            false,
                                            move |settings| {
                                                if let Some(group) = settings.groups.get_mut(index)
                                                {
                                                    group.color = color;
                                                }
                                            },
                                        )
                                        .icon(icon),
                                    )
                                })
                            }),
                    )
                    .child(div().flex_1().min_w_0().child(Input::new(input).small()))
                    .child(
                        Button::new(("group-remove", index))
                            .ghost()
                            .small()
                            .icon(Icon::new(IconName::X))
                            .tooltip("Remove this group")
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.change_groups(window, cx, |groups| {
                                    groups.remove(index);
                                });
                            })),
                    )
            })
            .collect();
        v_flex().gap_2().children(rows).child(
            Button::new("new-group")
                .outline()
                .small()
                .label("New group")
                .on_click(cx.listener(|this, _, window, cx| {
                    this.change_groups(window, cx, |groups| {
                        // The first colour that no other group has.
                        let is_free = |color: &Color| {
                            groups.iter().all(|group: &Group| group.color != *color)
                        };
                        let color = Color::ALL.into_iter().skip(1).find(is_free);
                        groups.push(Group {
                            search: String::new(),
                            color: color.unwrap_or(Color::Blue),
                        });
                    });
                    let added = this.form.as_ref().and_then(|form| form.groups.last());
                    if let Some(added) = added.cloned() {
                        added.update(cx, |input, cx| input.focus(window, cx));
                    }
                })),
        )
    }

    /// Adds or removes groups, which need other widgets then.
    pub(super) fn change_groups(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
        change: impl FnOnce(&mut Vec<Group>),
    ) {
        self.change_settings(cx, |settings| change(&mut settings.groups));
        self.form = Some(Form::new(&self.settings, window, cx));
    }

    fn restore(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.settings.groups.is_empty() {
            return self.restore_now(window, cx);
        }
        let this = cx.weak_entity();
        window.open_alert_dialog(cx, move |dialog, _, _| {
            let this = this.clone();
            dialog
                .confirm()
                .title("Restore the default graph settings?")
                .description("Your groups and their colours will be removed.")
                .ok_text("Restore Defaults")
                .on_ok(move |_, window, cx| {
                    // An error here only means the window is closing.
                    this.update(cx, |this, cx| this.restore_now(window, cx))
                        .ok();
                    true
                })
        });
    }

    pub(crate) fn restore_now(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.change_settings(cx, |settings| *settings = GraphSettings::default());
        self.form = Some(Form::new(&self.settings, window, cx));
    }
}
