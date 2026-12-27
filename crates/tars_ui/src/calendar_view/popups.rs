use gpui::{
    AnyElement, App, Context, Div, MouseButton, Point, Role, SharedString, Window, anchored,
    deferred, div, prelude::*, px, rems,
};
use gpui_component::{
    ActiveTheme as _, Disableable as _, Icon, Sizable as _,
    button::{Button, ButtonVariants as _},
    checkbox::Checkbox,
    h_flex, v_flex,
};
use gpui_kit_assets::IconName;
use jiff::civil::Date;

use super::{CalendarView, Download, Popup, Refresh, ShownEvent};
use crate::{
    access::pressable,
    database::popup_box,
    library::calendars::{title_of, when},
    settings_view,
};

/// People after these are only counted.
const MOST_PEOPLE: usize = 8;

impl CalendarView {
    pub(super) fn popup_layer(
        &self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let (popup, place) = self.popup.as_ref()?;
        let content = match popup {
            Popup::Event(event) => self.event_details(event, cx),
            Popup::Day(day) => self.day_list(*day, cx),
            Popup::Calendars => self.calendar_list(cx),
        };
        let size = window.viewport_size();
        // A click next to the box closes it, and does nothing else.
        let backdrop = div()
            .w(size.width)
            .h(size.height)
            .occlude()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| this.close_popup(cx)),
            )
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(|this, _, _, cx| this.close_popup(cx)),
            )
            .on_scroll(|_, _, cx| cx.stop_propagation())
            .child(
                anchored()
                    .position(*place + Point::new(px(4.), px(4.)))
                    .snap_to_window_with_margin(px(8.))
                    .child(
                        content
                            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                            .on_mouse_down(MouseButton::Right, |_, _, cx| cx.stop_propagation()),
                    ),
            );
        let layer = deferred(anchored().position(Point::default()).child(backdrop));
        Some(layer.with_priority(1).into_any_element())
    }

    fn fact(icon: IconName, text: impl IntoElement, cx: &App) -> Div {
        h_flex()
            .items_start()
            .gap_2()
            .child(
                div().flex_none().pt(px(4.)).child(
                    Icon::new(icon)
                        .small()
                        .text_color(cx.theme().muted_foreground),
                ),
            )
            .child(div().flex_1().min_w_0().child(text))
    }

    fn event_details(&self, shown: &ShownEvent, cx: &mut Context<Self>) -> Div {
        let details = &shown.event.details;
        let text = |text: &std::sync::Arc<str>| SharedString::from(text.clone());
        let has_note = self.library.read(cx).event_note(&shown.event.key).is_some();
        let people = (!details.people.is_empty()).then(|| {
            let names = details.people.iter().take(MOST_PEOPLE).map(AsRef::as_ref);
            let names = names.collect::<Vec<&str>>().join(", ");
            let more = details.people.len().saturating_sub(MOST_PEOPLE);
            SharedString::from(if more > 0 {
                format!("{names} and {more} more")
            } else {
                names
            })
        });
        let event = shown.event.clone();
        let muted = cx.theme().muted_foreground;
        let facts = [
            details
                .place
                .as_ref()
                .map(|place| Self::fact(IconName::MapPin, text(place), cx)),
            people.map(|people| Self::fact(IconName::Users, people, cx)),
            Some(Self::fact(
                IconName::Calendar,
                shown.calendar_name.clone(),
                cx,
            )),
        ];
        let join = details.meeting.clone().map(|link| {
            Button::new("join-meeting")
                .small()
                .icon(Icon::new(IconName::Video))
                .label("Join")
                .on_click(move |_, _, cx| cx.open_url(&link))
        });
        popup_box(cx)
            .debug_selector(|| "event-details".into())
            .w(rems(22.))
            .p_3()
            .gap_2()
            .child(
                h_flex()
                    .items_start()
                    .gap_2()
                    .child(
                        div()
                            .flex_none()
                            .mt(rems(0.35))
                            .size(rems(0.7))
                            .rounded(px(3.))
                            .bg(Self::line_color(shown.color, cx)),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .text_base()
                            .font_weight(gpui::FontWeight::SEMIBOLD)
                            .child(title_of(&shown.event)),
                    ),
            )
            .child(
                div()
                    .text_color(muted)
                    .child(when(&shown.event.span))
                    .when(details.is_tentative, |line| line.child("Not confirmed yet")),
            )
            .children(facts.into_iter().flatten())
            .children(details.about.as_ref().map(|about| {
                div()
                    .id("about-event")
                    .max_h(rems(12.))
                    .overflow_y_scroll()
                    .pt_1()
                    .border_t_1()
                    .border_color(cx.theme().border)
                    .child(text(about))
            }))
            .child(
                h_flex().pt_1().gap_2().justify_end().children(join).child(
                    Button::new("event-note")
                        .small()
                        .primary()
                        .icon(Icon::new(IconName::SquarePen))
                        .label(if has_note { "Open Note" } else { "New Note" })
                        .debug_selector(|| "event-note".into())
                        .on_click(cx.listener(move |this, _, _, cx| this.open_note(&event, cx))),
                ),
            )
    }

    /// Everything on one day.
    fn day_list(&self, day: Date, cx: &mut Context<Self>) -> Div {
        let events = self
            .events
            .iter()
            .filter(|shown| shown.event.span.is_within(day, day))
            .enumerate();
        let rows: Vec<_> = events
            .map(|(index, shown)| {
                let title = title_of(&shown.event);
                let opened = shown.clone();
                h_flex()
                    .id(("day-event", index))
                    .map(|row| pressable(row, Role::Button, title.clone(), cx))
                    .px_2()
                    .py_1()
                    .gap_2()
                    .rounded(cx.theme().radius)
                    .cursor_pointer()
                    .hover(|row| row.bg(cx.theme().accent))
                    .child(
                        div()
                            .flex_none()
                            .size(rems(0.5))
                            .rounded_full()
                            .bg(Self::line_color(shown.color, cx)),
                    )
                    .children(shown.clock().map(|clock| {
                        div()
                            .flex_none()
                            .text_color(cx.theme().muted_foreground)
                            .child(clock)
                    }))
                    .child(div().flex_1().min_w_0().truncate().child(title))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if let Some((popup, _)) = &mut this.popup {
                            *popup = Popup::Event(Box::new(opened.clone()));
                            cx.notify();
                        }
                    }))
            })
            .collect();
        popup_box(cx)
            .debug_selector(|| "day-events".into())
            .w(rems(18.))
            .p_2()
            .gap_1()
            .child(
                div()
                    .px_2()
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .child(SharedString::from(day.strftime("%A, %-d %B").to_string())),
            )
            .child(
                v_flex()
                    .id("day-events")
                    .max_h(rems(20.))
                    .overflow_y_scroll()
                    .children(rows),
            )
    }

    fn calendar_list(&self, cx: &mut Context<Self>) -> Div {
        let library = self.library.read(cx);
        let is_busy = library
            .calendars()
            .iter()
            .any(|calendar| calendar.download == Download::Running);
        let rows: Vec<_> = library
            .calendars()
            .iter()
            .map(|calendar| {
                let id = calendar.info.id;
                let name = SharedString::from(calendar.info.name.clone());
                let problem = match &calendar.download {
                    Download::Failed(problem) => Some(problem.clone()),
                    Download::Waiting | Download::Running | Download::Done => None,
                };
                v_flex()
                    .px_2()
                    .py_1()
                    .child(
                        h_flex()
                            .gap_2()
                            .child(
                                Checkbox::new(SharedString::from(format!("show-calendar-{id}")))
                                    .checked(calendar.info.is_shown)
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
                                div()
                                    .flex_none()
                                    .size(rems(0.7))
                                    .rounded(px(3.))
                                    .bg(Self::line_color(calendar.info.color, cx)),
                            )
                            .child(div().flex_1().min_w_0().truncate().child(name)),
                    )
                    .children(problem.map(|problem| {
                        div()
                            .pl_6()
                            .text_xs()
                            .text_color(cx.theme().danger)
                            .child(problem)
                    }))
            })
            .collect();
        let library = self.library.clone();
        popup_box(cx)
            .debug_selector(|| "calendar-list".into())
            .w(rems(18.))
            .p_2()
            .gap_1()
            .child(
                v_flex()
                    .id("calendar-rows")
                    .max_h(rems(20.))
                    .overflow_y_scroll()
                    .children(rows),
            )
            .child(
                h_flex()
                    .pt_2()
                    .gap_1()
                    .border_t_1()
                    .border_color(cx.theme().border)
                    .child(
                        Button::new("change-calendars")
                            .ghost()
                            .small()
                            .icon(Icon::new(IconName::Settings))
                            .label("Add or Change…")
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.close_popup(cx);
                                settings_view::open_calendars(&library, window, cx);
                            })),
                    )
                    .child(div().flex_1())
                    .child(
                        Button::new("refresh-calendars")
                            .ghost()
                            .small()
                            .icon(Icon::new(IconName::RefreshCw))
                            .tooltip("Look for changes now")
                            .loading(is_busy)
                            .disabled(is_busy)
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.library.update(cx, |library, cx| {
                                    library.refresh_calendars(Refresh::Now, cx);
                                });
                            })),
                    ),
            )
    }
}
