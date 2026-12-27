use gpui::{
    AnyElement, App, AppContext as _, Context, Div, Entity, SharedString, Subscription, Window,
    div, prelude::*, px, rems,
};
use gpui_component::{
    ActiveTheme as _, Disableable as _, Icon, Sizable as _, WindowExt as _,
    button::{Button, ButtonVariant, ButtonVariants as _},
    h_flex,
    input::{Input, InputEvent, InputState},
    switch::Switch,
    v_flex,
};
use gpui_kit_assets::IconName;
use tars_core::{CalendarId, Color};

use super::{Adding, SettingsView};
use crate::{
    database::{color_label, select},
    library::calendars::{CalendarState, Download, Refresh, ago},
    theme,
};

/// Where the link is in each app.
const PLACES: [(&str, &str); 3] = [
    (
        "Google",
        "On calendar.google.com, open Settings, choose the calendar on the left, and copy \
         “Secret address in iCal format”.",
    ),
    (
        "Outlook",
        "On outlook.com, open Settings, Calendar, Shared calendars. Publish a calendar and \
         copy the ICS link. A work account may not allow this.",
    ),
    (
        "iCloud",
        "In the Calendar app, share a calendar, turn on Public Calendar and copy the link.",
    ),
];

/// The name of a calendar while it is changed.
pub(super) struct CalendarName {
    id: CalendarId,
    input: Entity<InputState>,
    _events: Subscription,
}

impl SettingsView {
    /// Keeps one field for each calendar.
    pub(super) fn follow_calendars(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let calendars: Vec<_> = self
            .library
            .read(cx)
            .calendars()
            .iter()
            .map(|calendar| (calendar.info.id, calendar.info.name.clone()))
            .collect();
        self.calendar_names
            .retain(|name| calendars.iter().any(|(id, _)| *id == name.id));
        for (id, name) in calendars {
            if self.calendar_names.iter().any(|name| name.id == id) {
                continue;
            }
            let input = cx.new(|cx| InputState::new(window, cx).default_value(name));
            let events = cx.subscribe(&input, move |this, input, event, cx| match event {
                InputEvent::PressEnter { .. } | InputEvent::Blur => {
                    let name = input.read(cx).value().trim().to_owned();
                    if !name.is_empty() {
                        this.library.update(cx, |library, cx| {
                            library.change_calendar(id, cx, |calendar| calendar.name = name);
                        });
                    }
                }
                InputEvent::Change | InputEvent::Focus => {}
            });
            self.calendar_names.push(CalendarName {
                id,
                input,
                _events: events,
            });
        }
    }

    pub(super) fn add_calendar(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if matches!(self.adding_calendar, Adding::Busy) {
            return;
        }
        let link = self.calendar_link.read(cx).value();
        let added = self
            .library
            .update(cx, |library, cx| library.add_calendar(&link, cx));
        self.adding_calendar = Adding::Busy;
        cx.notify();
        cx.spawn_in(window, async move |this, cx| {
            let added = added.await;
            // An error here only means that the settings were closed.
            this.update_in(cx, |this, window, cx| {
                this.adding_calendar = match added {
                    Ok(_) => {
                        this.calendar_link
                            .update(cx, |input, cx| input.set_value("", window, cx));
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

    fn confirm_remove(&self, id: CalendarId, window: &mut Window, cx: &mut Context<Self>) {
        let library = self.library.clone();
        let list = library.read(cx).calendars().iter();
        let name = list
            .filter(|calendar| calendar.info.id == id)
            .map(|calendar| SharedString::from(format!("Remove “{}”?", calendar.info.name)))
            .next();
        let Some(title) = name else {
            return;
        };
        window.open_alert_dialog(cx, move |dialog, _, _| {
            let library = library.clone();
            dialog
                .confirm()
                .title(title.clone())
                .description(
                    "Nothing changes in the calendar itself. Your notes about its events stay.",
                )
                .ok_text("Remove Calendar")
                .ok_variant(ButtonVariant::Danger)
                .on_ok(move |_, _, cx| {
                    library.update(cx, |library, cx| library.remove_calendar(id, cx));
                    true
                })
        });
    }

    /// How the last download went.
    fn state_of(calendar: &CalendarState, cx: &App) -> Div {
        let host = tars_calendar::Address::read(&calendar.info.address)
            .map(|address| address.host().to_owned())
            .unwrap_or_default();
        let updated = calendar.info.fetched_at.map(ago);
        let theme = cx.theme();
        let (text, color) = match (&calendar.download, updated) {
            (Download::Running, _) => (format!("{host} · updating…"), theme.muted_foreground),
            (Download::Failed(why), Some(updated)) => (
                format!("{host} · {why} These events are from {updated}."),
                theme.danger,
            ),
            (Download::Failed(why), None) => (format!("{host} · {why}"), theme.danger),
            (Download::Waiting | Download::Done, Some(updated)) => {
                let text = format!("{host} · updated {updated}");
                (text, theme.muted_foreground)
            }
            (Download::Waiting | Download::Done, None) => (host, theme.muted_foreground),
        };
        let unreadable = match calendar.unreadable() {
            0 => String::new(),
            1 => " · 1 event could not be read".into(),
            many => format!(" · {many} events could not be read"),
        };
        div()
            .pb_2()
            .text_xs()
            .text_color(color)
            .child(SharedString::from(text + &unreadable))
    }

    fn calendar_row(&self, calendar: &CalendarState, cx: &Context<Self>) -> AnyElement {
        let id = calendar.info.id;
        let name = self.calendar_names.iter().find(|name| name.id == id);
        let colors = Color::ALL.map(|color| (color_label(color).into(), color));
        v_flex()
            .border_b_1()
            .border_color(cx.theme().border)
            .pt_1()
            .child(
                h_flex()
                    .min_h(rems(2.25))
                    .gap_2()
                    .child(
                        div()
                            .flex_none()
                            .size(rems(0.8))
                            .rounded(px(3.))
                            .bg(theme::tint(calendar.info.color, cx)),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .children(name.map(|name| Input::new(&name.input).small())),
                    )
                    .child(select(
                        SharedString::from(format!("calendar-color-{id}")),
                        &calendar.info.color,
                        colors.into(),
                        cx,
                        move |this: &mut Self, color, _, cx| {
                            this.library.update(cx, |library, cx| {
                                library.change_calendar(id, cx, |calendar| calendar.color = color);
                            });
                        },
                    ))
                    .child(
                        Switch::new(SharedString::from(format!("calendar-shown-{id}")))
                            .checked(calendar.info.is_shown)
                            .tooltip("Show its events")
                            .on_click(cx.listener(move |this, on: &bool, _, cx| {
                                let on = *on;
                                this.library.update(cx, |library, cx| {
                                    library.change_calendar(id, cx, |calendar| {
                                        calendar.is_shown = on;
                                    });
                                });
                            })),
                    )
                    .child(
                        Button::new(SharedString::from(format!("remove-calendar-{id}")))
                            .ghost()
                            .xsmall()
                            .icon(Icon::new(IconName::Trash))
                            .tooltip("Remove")
                            .debug_selector(|| "remove-calendar".into())
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.confirm_remove(id, window, cx);
                            })),
                    ),
            )
            .child(Self::state_of(calendar, cx))
            .into_any_element()
    }

    pub(super) fn calendars(&self, cx: &Context<Self>) -> Div {
        let calendars = self.library.read(cx).calendars();
        let is_updating = calendars
            .iter()
            .any(|calendar| calendar.download == Download::Running);
        let has_some = !calendars.is_empty();
        let rows: Vec<_> = calendars
            .iter()
            .map(|calendar| self.calendar_row(calendar, cx))
            .collect();
        let is_busy = matches!(self.adding_calendar, Adding::Busy);
        let problem = match &self.adding_calendar {
            Adding::Failed(why) => Some(why.clone()),
            Adding::No | Adding::Busy => None,
        };
        let help = PLACES.map(|(app, place)| v_flex().child(app).child(Self::note(place, cx)));
        v_flex()
            .child(Self::note(
                "Shows the events of other calendars in Tars. Tars only reads them, and looks \
                 for changes every half hour. Google and Outlook can take some hours to put a \
                 change into the link.",
                cx,
            ))
            .child(
                h_flex()
                    .gap_2()
                    .pb_2()
                    .child(
                        div()
                            .flex_1()
                            .debug_selector(|| "calendar-link".into())
                            .child(Input::new(&self.calendar_link).small()),
                    )
                    .child(
                        Button::new("add-calendar")
                            .small()
                            .primary()
                            .label("Add")
                            .loading(is_busy)
                            .disabled(is_busy)
                            .debug_selector(|| "add-calendar".into())
                            .on_click(
                                cx.listener(|this, _, window, cx| this.add_calendar(window, cx)),
                            ),
                    ),
            )
            .children(problem.map(|why| {
                div()
                    .pb_2()
                    .text_sm()
                    .text_color(cx.theme().danger)
                    .child(why)
            }))
            .children(rows)
            .when(has_some, |area| {
                area.child(
                    h_flex().py_2().justify_end().child(
                        Button::new("update-calendars")
                            .small()
                            .ghost()
                            .icon(Icon::new(IconName::RefreshCw))
                            .label("Look for Changes Now")
                            .loading(is_updating)
                            .disabled(is_updating)
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.library.update(cx, |library, cx| {
                                    library.refresh_calendars(Refresh::Now, cx);
                                });
                            })),
                    ),
                )
            })
            .child(
                div()
                    .pt_3()
                    .pb_1()
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .child("Where to find the link"),
            )
            .children(help)
            .child(Self::note(
                "Anyone who has such a link can read the calendar. Tars keeps it on this \
                 computer with your notes, and only sends it to the website it belongs to.",
                cx,
            ))
    }
}
