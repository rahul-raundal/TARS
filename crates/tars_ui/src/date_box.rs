//! The box that changes a date in the text of a note.

use gpui::{App, Context, Entity, EventEmitter, Subscription, Window, div, prelude::*, rems};
use gpui_component::{
    Sizable as _,
    button::{Button, ButtonVariants as _},
    calendar::{Calendar, CalendarEvent, CalendarState, Date as Picked},
    h_flex,
    input::{Input, InputEvent, InputState},
    menu::{DropdownMenu as _, PopupMenuItem},
    switch::Switch,
    v_flex,
};
use jiff::civil::{Date, Time};
use tars_core::{Remind, parse_moment};
use tars_editor::DateRequest;

use crate::{
    actions::{self, CloseDateBox},
    dates,
};

/// A date in a note, with a time and a reminder if it has them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct NoteMoment {
    pub(crate) date: Date,
    pub(crate) time: Option<Time>,
    pub(crate) remind: Option<Remind>,
}

pub(crate) enum DateBoxEvent {
    Changed(NoteMoment),
    Closed,
}

pub(crate) struct DateBox {
    moment: NoteMoment,
    typed: Entity<InputState>,
    calendar: Entity<CalendarState>,
    _subscriptions: [Subscription; 2],
}

impl EventEmitter<DateBoxEvent> for DateBox {}

impl DateBox {
    pub(crate) fn new(request: &DateRequest, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let moment = NoteMoment {
            date: request.date,
            time: request.time,
            remind: request.remind,
        };
        let typed = cx.new(|cx| InputState::new(window, cx).default_value(text(moment)));
        let calendar = cx.new(|cx| CalendarState::new(window, cx));
        calendar.update(cx, |calendar, cx| {
            calendar.set_date(Picked::Single(Some(moment.date)), window, cx);
        });
        typed.update(cx, |typed, cx| typed.focus(window, cx));
        let subscriptions = [
            cx.subscribe_in(&typed, window, |this, typed, event, window, cx| {
                if let InputEvent::PressEnter { .. } = event {
                    let typed = typed.read(cx).value();
                    if let Some((date, time)) = parse_moment(&typed, dates::now_here()) {
                        this.change(
                            NoteMoment {
                                date,
                                time,
                                ..this.moment
                            },
                            window,
                            cx,
                        );
                    }
                    cx.emit(DateBoxEvent::Closed);
                }
            }),
            cx.subscribe_in(
                &calendar,
                window,
                |this, _, CalendarEvent::Selected(picked), window, cx| {
                    if let Some(date) = picked.start() {
                        this.change(
                            NoteMoment {
                                date,
                                ..this.moment
                            },
                            window,
                            cx,
                        );
                    }
                },
            ),
        ];
        Self {
            moment,
            typed,
            calendar,
            _subscriptions: subscriptions,
        }
    }

    fn change(&mut self, moment: NoteMoment, window: &mut Window, cx: &mut Context<Self>) {
        self.moment = moment;
        self.typed
            .update(cx, |typed, cx| typed.set_value(text(moment), window, cx));
        self.calendar.update(cx, |calendar, cx| {
            calendar.set_date(Picked::Single(Some(moment.date)), window, cx);
        });
        cx.emit(DateBoxEvent::Changed(moment));
        cx.notify();
    }
}

fn text(moment: NoteMoment) -> String {
    let date = dates::typed(moment.date);
    match moment.time {
        Some(time) => format!("{date} {}", time.strftime("%H:%M")),
        None => date,
    }
}

/// A button that shows when the user is reminded, and changes it.
pub(crate) fn remind_button(
    now: Option<Remind>,
    has_time: bool,
    on_change: impl Fn(Option<Remind>, &mut Window, &mut App) + Clone + 'static,
) -> impl IntoElement {
    let label = now.map_or_else(|| "None".into(), |remind| remind.label(has_time));
    Button::new("remind")
        .ghost()
        .small()
        .label(label)
        .dropdown_menu(move |menu, _, _| {
            let choices = Remind::choices(has_time).iter().copied().map(Some);
            std::iter::once(None)
                .chain(choices)
                .fold(menu, |menu, choice| {
                    let on_change = on_change.clone();
                    let label = choice.map_or_else(|| "None".into(), |one| one.label(has_time));
                    menu.item(
                        PopupMenuItem::new(label)
                            .checked(choice == now)
                            .on_click(move |_, window, cx| on_change(choice, window, cx)),
                    )
                })
        })
}

impl Render for DateBox {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let has_time = self.moment.time.is_some();
        let this = cx.weak_entity();
        v_flex()
            .debug_selector(|| "date-box".into())
            .key_context(actions::DATE_BOX)
            .on_action(cx.listener(|_, _: &CloseDateBox, _, cx| cx.emit(DateBoxEvent::Closed)))
            .on_mouse_down_out(cx.listener(|_, _, _, cx| cx.emit(DateBoxEvent::Closed)))
            .p_2()
            .gap_2()
            .text_sm()
            .child(
                Input::new(&self.typed)
                    .small()
                    .w(rems(17.))
                    .aria_label("Date"),
            )
            .child(Calendar::new(&self.calendar).small())
            .child(
                h_flex()
                    .px_1()
                    .justify_between()
                    .child("Include time")
                    .child(
                        Switch::new("include-time")
                            .small()
                            .checked(has_time)
                            .on_click(cx.listener(|this, is_on: &bool, window, cx| {
                                let time = is_on.then(|| Time::constant(9, 0, 0, 0));
                                // The choices differ with and without a time.
                                let remind = this.moment.remind.map(|_| Remind::default());
                                let date = this.moment.date;
                                this.change(NoteMoment { date, time, remind }, window, cx);
                            })),
                    ),
            )
            .child(
                h_flex()
                    .px_1()
                    .justify_between()
                    .child(div().child("Remind"))
                    .child(remind_button(
                        self.moment.remind,
                        has_time,
                        move |remind, window, cx| {
                            // An error here means the box was closed.
                            this.update(cx, |this, cx| {
                                this.change(
                                    NoteMoment {
                                        remind,
                                        ..this.moment
                                    },
                                    window,
                                    cx,
                                );
                            })
                            .ok();
                        },
                    )),
            )
    }
}
