use gpui::{Context, Entity, SharedString, WeakEntity, Window, div, prelude::*, rems};
use gpui_component::{
    ActiveTheme as _, Icon, Sizable as _, WindowExt as _,
    button::{Button, ButtonVariants as _},
    h_flex,
    input::{Input, InputState},
    menu::{DropdownMenu as _, PopupMenuItem},
    v_flex,
};
use gpui_kit_assets::IconName;
use tars_core::{ChecklistRule, DateRange, FolderId, Matching, SmartRule, SmartRules, Tag};

use crate::library::Library;

/// Asks for the name and rules of a smart folder.
pub(crate) struct SmartFolderForm {
    library: Entity<Library>,
    /// `None` makes a new one.
    folder: Option<FolderId>,
    name: Entity<InputState>,
    rules: SmartRules,
    tags: Vec<Tag>,
    problem: Option<&'static str>,
}

const fn matching_label(matching: Matching) -> &'static str {
    match matching {
        Matching::All => "all",
        Matching::Any => "any",
    }
}

fn is_same_kind(a: &SmartRule, b: &SmartRule) -> bool {
    std::mem::discriminant(a) == std::mem::discriminant(b)
}

const fn kind_label(rule: &SmartRule) -> &'static str {
    match rule {
        SmartRule::Tag(_) => "Tag",
        SmartRule::Untagged => "Untagged notes only",
        SmartRule::Created(_) => "Date created",
        SmartRule::Edited(_) => "Date edited",
        SmartRule::Checklist(_) => "Checklists",
        SmartRule::Pinned => "Pinned notes only",
    }
}

/// What a rule looks for, or `None` if its kind says everything.
fn value_label(rule: &SmartRule) -> Option<String> {
    match rule {
        SmartRule::Tag(tag) => Some(tag.to_string()),
        SmartRule::Created(range) | SmartRule::Edited(range) => Some(range.label().into()),
        SmartRule::Checklist(rule) => Some(rule.label().into()),
        SmartRule::Untagged | SmartRule::Pinned => None,
    }
}

impl SmartFolderForm {
    /// Opens the form, for a new smart folder if `folder` is `None`.
    pub(crate) fn open(
        library: Entity<Library>,
        folder: Option<FolderId>,
        window: &mut Window,
        cx: &mut gpui::App,
    ) {
        let form = cx.new(|cx| Self::new(library, folder, window, cx));
        let (title, button) = if folder.is_some() {
            ("Edit Smart Folder", "Save")
        } else {
            ("New Smart Folder", "Create")
        };
        window.open_alert_dialog(cx, move |dialog, _, _| {
            let save = form.clone();
            dialog
                .confirm()
                .title(title)
                .ok_text(button)
                .child(form.clone())
                .on_ok(move |_, _, cx| save.update(cx, Self::save))
        });
    }

    fn new(
        library: Entity<Library>,
        folder: Option<FolderId>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let read = library.read(cx);
        let tags: Vec<_> = read.tags().into_keys().cloned().collect();
        let old = folder.and_then(|id| read.folder(id));
        let name = old.map(|folder| folder.name.clone()).unwrap_or_default();
        let rules = old.and_then(|folder| folder.rules.clone());
        let name = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("Name")
                .default_value(name)
        });
        name.update(cx, |name, cx| name.focus(window, cx));
        let first = || match tags.first() {
            Some(tag) => SmartRule::Tag(tag.clone()),
            None => SmartRule::Edited(DateRange::Last7Days),
        };
        Self {
            library,
            folder,
            name,
            rules: rules.unwrap_or_else(|| SmartRules {
                matching: Matching::All,
                rules: vec![first()],
            }),
            tags,
            problem: None,
        }
    }

    /// Returns whether the form can close.
    fn save(&mut self, cx: &mut Context<Self>) -> bool {
        let name = self.name.read(cx).value().trim().to_owned();
        self.problem = if name.is_empty() {
            Some("Give the folder a name.")
        } else if self.rules.rules.is_empty() {
            Some("Add at least one rule.")
        } else {
            None
        };
        if self.problem.is_some() {
            cx.notify();
            return false;
        }
        let rules = self.rules.clone();
        self.library.update(cx, |library, cx| match self.folder {
            Some(folder) => library.change_smart_folder(folder, name, rules, cx),
            None => _ = library.create_smart_folder(name, rules, cx),
        });
        true
    }

    /// One rule of each kind. Tags can't be looked for until there are some.
    fn kinds(&self) -> Vec<SmartRule> {
        let tag = self.tags.first().cloned().map(SmartRule::Tag);
        tag.into_iter()
            .chain([
                SmartRule::Untagged,
                SmartRule::Created(DateRange::Last7Days),
                SmartRule::Edited(DateRange::Last7Days),
                SmartRule::Checklist(ChecklistRule::Unfinished),
                SmartRule::Pinned,
            ])
            .collect()
    }

    /// Every rule of the same kind as `rule`.
    fn values(&self, rule: &SmartRule) -> Vec<SmartRule> {
        let ranges = DateRange::ALL.into_iter();
        match rule {
            SmartRule::Tag(_) => self.tags.iter().cloned().map(SmartRule::Tag).collect(),
            SmartRule::Created(_) => ranges.map(SmartRule::Created).collect(),
            SmartRule::Edited(_) => ranges.map(SmartRule::Edited).collect(),
            SmartRule::Checklist(_) => ChecklistRule::ALL
                .into_iter()
                .map(SmartRule::Checklist)
                .collect(),
            SmartRule::Untagged | SmartRule::Pinned => Vec::new(),
        }
    }

    /// A menu item that changes the form.
    fn option(
        this: &WeakEntity<Self>,
        label: impl Into<SharedString>,
        is_on: bool,
        change: impl Fn(&mut Self) + 'static,
    ) -> PopupMenuItem {
        let this = this.clone();
        PopupMenuItem::new(label)
            .checked(is_on)
            .on_click(move |_, _, cx| {
                this.update(cx, |this, cx| {
                    change(this);
                    this.problem = None;
                    cx.notify();
                })
                // An error here only means the form was closed.
                .ok();
            })
    }

    /// A button with a menu of rules to put in place of one.
    fn rule_menu(
        id: (&'static str, usize),
        label: String,
        choices: Vec<(String, bool, SmartRule)>,
        cx: &Context<Self>,
    ) -> impl IntoElement + use<> {
        let this = cx.weak_entity();
        let index = id.1;
        Button::new(id)
            .small()
            .outline()
            .label(label)
            .dropdown_menu(move |menu, _, _| {
                choices.iter().fold(menu, |menu, (label, is_on, rule)| {
                    let rule = rule.clone();
                    menu.item(Self::option(&this, label.clone(), *is_on, move |this| {
                        if let Some(slot) = this.rules.rules.get_mut(index) {
                            *slot = rule.clone();
                        }
                    }))
                })
            })
    }

    fn rule_row(&self, index: usize, rule: &SmartRule, cx: &Context<Self>) -> impl IntoElement {
        let kinds = self
            .kinds()
            .into_iter()
            .map(|kind| {
                let is_on = is_same_kind(&kind, rule);
                (kind_label(&kind).to_owned(), is_on, kind)
            })
            .collect();
        let value = value_label(rule).map(|label| {
            let values = self
                .values(rule)
                .into_iter()
                .filter_map(|value| Some((value_label(&value)?, value == *rule, value)))
                .collect();
            Self::rule_menu(("rule-value", index), label, values, cx)
        });
        h_flex()
            .gap_2()
            .child(Self::rule_menu(
                ("rule-kind", index),
                kind_label(rule).to_owned(),
                kinds,
                cx,
            ))
            .children(value)
            .child(div().flex_1())
            .child(
                Button::new(("rule-remove", index))
                    .ghost()
                    .small()
                    .icon(Icon::new(IconName::X))
                    .tooltip("Remove this rule")
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.rules.rules.remove(index);
                        cx.notify();
                    })),
            )
    }
}

impl Render for SmartFolderForm {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let this = cx.weak_entity();
        let current = self.rules.matching;
        let matching = Button::new("matching")
            .small()
            .outline()
            .label(matching_label(current))
            .dropdown_menu(move |menu, _, _| {
                Matching::ALL.into_iter().fold(menu, |menu, matching| {
                    let label = matching_label(matching);
                    let is_on = matching == current;
                    menu.item(Self::option(&this, label, is_on, move |this| {
                        this.rules.matching = matching;
                    }))
                })
            });
        let rules: Vec<_> = self
            .rules
            .rules
            .iter()
            .enumerate()
            .map(|(index, rule)| self.rule_row(index, rule, cx))
            .collect();
        v_flex()
            .gap_3()
            .pt_2()
            .child(Input::new(&self.name))
            .child(
                h_flex()
                    .gap_2()
                    .text_sm()
                    .child("Show notes that match")
                    .child(matching)
                    .child("of these rules:"),
            )
            .child(v_flex().gap_2().children(rules))
            .child(
                h_flex().child(
                    Button::new("add-rule")
                        .ghost()
                        .small()
                        .icon(Icon::new(IconName::Plus))
                        .label("Add Rule")
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.rules.rules.extend(this.kinds().into_iter().next());
                            this.problem = None;
                            cx.notify();
                        })),
                ),
            )
            .children(self.problem.map(|problem| {
                div()
                    .text_sm()
                    .text_color(cx.theme().danger)
                    .max_w(rems(24.))
                    .child(problem)
            }))
    }
}
