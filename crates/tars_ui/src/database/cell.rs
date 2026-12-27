//! Draws the values of properties.

use gpui::{
    AnyElement, App, Div, Entity, FontStyle, FontWeight, HighlightStyle, Hsla, ObjectFit,
    SharedString, StrikethroughStyle, StyledText, UnderlineStyle, Window, div, img, prelude::*, px,
    relative, rems,
};
use gpui_component::{ActiveTheme as _, h_flex, progress::ProgressCircle, v_flex};
use tars_core::{Color, PageId, PropertyId};
use tars_data::{
    CellFile, Choice, NumberShow, PageLink, Piece, Property, PropertyKind, PropertyType, Value,
};

use crate::{
    dates,
    icons::{SmallPicture, page_icon, symbol, thumbnail},
    library::Library,
    theme,
};

/// The icon in front of a property's name.
pub(crate) const fn type_icon(kind: PropertyType) -> &'static str {
    match kind {
        PropertyType::Title => "type",
        PropertyType::Text => "text-align-start",
        PropertyType::Number => "hash",
        PropertyType::Select => "circle-chevron-down",
        PropertyType::MultiSelect => "list",
        PropertyType::Status => "loader",
        PropertyType::Date => "calendar",
        PropertyType::Checkbox => "square-check",
        PropertyType::Url => "link",
        PropertyType::Email => "at-sign",
        PropertyType::Phone => "phone",
        PropertyType::Files => "paperclip",
        PropertyType::CreatedTime | PropertyType::EditedTime => "clock",
        PropertyType::UniqueId => "id-card",
        PropertyType::Relation => "arrow-up-right",
        PropertyType::Rollup => "search",
        PropertyType::Formula => "sigma",
        PropertyType::Button => "square-mouse-pointer",
        PropertyType::Place => "map-pin",
    }
}

/// The background of an option, which both light and dark text can be read on.
pub(crate) fn tag_color(color: Color, cx: &App) -> Hsla {
    let amount = if cx.theme().mode.is_dark() {
        0.35
    } else {
        0.22
    };
    theme::tint(color, cx).opacity(amount)
}

pub(crate) const fn color_label(color: Color) -> &'static str {
    match color {
        Color::Grey => "Grey",
        Color::Brown => "Brown",
        Color::Orange => "Orange",
        Color::Yellow => "Yellow",
        Color::Green => "Green",
        Color::Blue => "Blue",
        Color::Purple => "Purple",
        Color::Pink => "Pink",
        Color::Red => "Red",
    }
}

pub(super) fn tag(name: impl Into<SharedString>, color: Color, cx: &App) -> Div {
    div()
        .flex_none()
        .max_w_full()
        .px(rems(0.4))
        .rounded(px(3.))
        .bg(tag_color(color, cx))
        .text_color(cx.theme().foreground)
        .truncate()
        .child(name.into())
}

/// An option of a select, or of a status, which has a dot.
pub(super) fn choice_tag(choice: &Choice, is_status: bool, cx: &App) -> Div {
    let name = SharedString::from(choice.name.clone());
    if !is_status {
        return tag(name, choice.color, cx);
    }
    h_flex()
        .flex_none()
        .max_w_full()
        .gap(rems(0.35))
        .px(rems(0.5))
        .rounded_full()
        .bg(tag_color(choice.color, cx))
        .text_color(cx.theme().foreground)
        .child(
            div()
                .flex_none()
                .size(rems(0.5))
                .rounded_full()
                .bg(theme::tint(choice.color, cx)),
        )
        .child(div().min_w_0().truncate().child(name))
}

pub(crate) fn checkbox(is_checked: bool, cx: &App) -> Div {
    let theme = cx.theme();
    let accent = theme::link(cx);
    div()
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .size(rems(1.))
        .rounded(px(3.))
        .border_1()
        .map(|square| {
            if is_checked {
                square
                    .bg(accent)
                    .border_color(accent)
                    .child(symbol("check", 0.8, theme.background))
            } else {
                square.border_color(theme.muted_foreground)
            }
        })
}

/// Whether a file is likely a picture, going by its name.
fn is_picture(name: &str) -> bool {
    let end = name.rsplit_once('.').map(|(_, end)| end.to_lowercase());
    matches!(
        end.as_deref(),
        Some("png" | "jpg" | "jpeg" | "gif" | "webp" | "bmp" | "avif" | "tif" | "tiff")
    )
}

/// The first stored picture among some files.
pub(super) fn first_picture(files: &[CellFile]) -> Option<&tars_core::FileHash> {
    files.iter().find_map(|file| match file {
        CellFile::Stored(file) if is_picture(&file.name) => Some(&file.hash),
        CellFile::Stored(_) | CellFile::Link(_) => None,
    })
}

fn file_chip(
    file: &CellFile,
    library: &Entity<Library>,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    if let CellFile::Stored(stored) = file
        && is_picture(&stored.name)
        && let SmallPicture::Ready(image) = thumbnail(&stored.hash, library, window, cx)
    {
        return img(image)
            .flex_none()
            .h(rems(1.4))
            .w(rems(1.9))
            .rounded(px(3.))
            .object_fit(ObjectFit::Cover)
            .into_any_element();
    }
    let muted = cx.theme().muted_foreground;
    let icon = match file {
        CellFile::Stored(_) => "paperclip",
        CellFile::Link(_) => "link",
    };
    h_flex()
        .flex_none()
        .max_w(rems(10.))
        .gap_1()
        .px_1()
        .rounded(px(3.))
        .bg(cx.theme().muted)
        .child(symbol(icon, 0.75, muted))
        .child(
            div()
                .min_w_0()
                .truncate()
                .child(SharedString::from(file.name().clone())),
        )
        .into_any_element()
}

/// Whether a value may take several lines.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Lines {
    One,
    Wrap,
}

/// What a cell shows. Empty cells show nothing, except for a checkbox.
pub(crate) fn render_value(
    row: PageId,
    property: &Property,
    value: Option<&Value>,
    lines: Lines,
    library: &Entity<Library>,
    window: &mut Window,
    cx: &mut App,
) -> Option<AnyElement> {
    if property.kind == PropertyKind::Checkbox {
        return Some(checkbox(value.is_some(), cx).into_any_element());
    }
    let value = value?;
    let line = |text: String| {
        div()
            .min_w_0()
            .map(|area| match lines {
                Lines::One => area.truncate(),
                Lines::Wrap => area.w_full(),
            })
            .child(SharedString::from(text))
    };
    let several = |area: Div| match lines {
        Lines::One => area.overflow_hidden(),
        Lines::Wrap => area.flex_wrap(),
    };
    let shown = match value {
        Value::Text(text) => {
            let text = match lines {
                Lines::One => text.replace('\n', " "),
                Lines::Wrap => text.to_string(),
            };
            let is_link = property.kind == PropertyKind::Url;
            line(text)
                .when(is_link, |line| {
                    line.underline()
                        .text_decoration_color(cx.theme().muted_foreground)
                })
                .into_any_element()
        }
        Value::Number(number) => {
            let text = property.text(value, dates::today());
            let Some(format) = property.kind.number_format() else {
                return Some(line(text).into_any_element());
            };
            let filled = format.filled(*number);
            let color = theme::tint(format.color, cx);
            match format.show {
                NumberShow::Number => line(text).into_any_element(),
                NumberShow::Bar => h_flex()
                    .w_full()
                    .min_w_0()
                    .gap_2()
                    .child(line(text).flex_none())
                    .child(
                        div()
                            .flex_1()
                            .min_w(rems(2.))
                            .h(rems(0.3))
                            .rounded_full()
                            .bg(cx.theme().muted)
                            .child(div().h_full().w(relative(filled)).rounded_full().bg(color)),
                    )
                    .into_any_element(),
                NumberShow::Ring => h_flex()
                    .min_w_0()
                    .gap_2()
                    .child(line(text))
                    .child(
                        ProgressCircle::new(ring_id(row, property.id))
                            .value(filled * 100.)
                            .color(color)
                            .size(rems(1.1)),
                    )
                    .into_any_element(),
            }
        }
        Value::Choice(id) => {
            let choice = property.kind.choice(*id)?;
            let is_status = property.kind.kind() == PropertyType::Status;
            // The tag is only as wide as its name.
            h_flex()
                .min_w_0()
                .child(choice_tag(choice, is_status, cx))
                .into_any_element()
        }
        Value::Choices(ids) => {
            let choices = ids.iter().filter_map(|id| property.kind.choice(*id));
            let tags: Vec<_> = choices
                .map(|choice| choice_tag(choice, false, cx))
                .collect();
            several(h_flex().min_w_0().gap_1())
                .children(tags)
                .into_any_element()
        }
        Value::Date(_) => line(property.text(value, dates::today())).into_any_element(),
        // A checkbox of its own is drawn above.
        Value::Checked => checkbox(true, cx).into_any_element(),
        // Only what they lead to can be shown.
        Value::Pages(_) => return None,
        Value::Links(links) => {
            let chips: Vec<_> = links
                .iter()
                .map(|link| page_chip(link, library, cx))
                .collect();
            if chips.is_empty() {
                return None;
            }
            several(h_flex().min_w_0().gap_x_2().gap_y_0p5())
                .children(chips)
                .into_any_element()
        }
        Value::Rich(pieces) => rich(pieces, lines, window, cx),
        Value::Problem(problem) => h_flex()
            .min_w_0()
            .items_start()
            .gap_1()
            .text_color(cx.theme().danger)
            .child(
                div()
                    .pt_0p5()
                    .child(symbol("triangle-alert", 0.85, cx.theme().danger)),
            )
            .child(line(problem.to_string()))
            .into_any_element(),
        Value::Files(files) => {
            let chips: Vec<_> = files
                .iter()
                .map(|file| file_chip(file, library, window, cx))
                .collect();
            several(h_flex().min_w_0().gap_1())
                .children(chips)
                .into_any_element()
        }
    };
    Some(shown)
}

/// A page that a relation leads to.
fn page_chip(link: &PageLink, library: &Entity<Library>, cx: &App) -> Div {
    let muted = cx.theme().muted_foreground;
    let library = library.read(cx);
    let note = library.note(link.page);
    let icon = note.and_then(|note| note.icon.as_ref());
    h_flex()
        .flex_none()
        .max_w_full()
        .gap_1()
        .child(page_icon(icon, 0.9, muted, library, cx))
        .child(
            div()
                .min_w_0()
                .truncate()
                .underline()
                .text_decoration_color(muted.opacity(0.5))
                .child(SharedString::from(link.label().to_owned())),
        )
}

/// Text with the looks that a formula gave it.
fn rich(pieces: &[Piece], lines: Lines, window: &Window, cx: &App) -> AnyElement {
    let mut text = String::new();
    let mut looks = Vec::new();
    for piece in pieces {
        let start = text.len();
        match lines {
            Lines::One => text.push_str(&piece.text.replace('\n', " ")),
            Lines::Wrap => text.push_str(&piece.text),
        }
        let look = &piece.look;
        if look.is_plain() {
            continue;
        }
        let thin = |color| UnderlineStyle {
            thickness: px(1.),
            color,
            wavy: false,
        };
        let style = HighlightStyle {
            color: look.color.map(|color| theme::tint(color, cx)),
            font_weight: look.bold.then_some(FontWeight::BOLD),
            font_style: look.italic.then_some(FontStyle::Italic),
            background_color: look
                .background
                .map(|color| tag_color(color, cx))
                .or_else(|| look.code.then(|| cx.theme().muted)),
            underline: (look.underline || look.link.is_some()).then(|| thin(None)),
            strikethrough: look.strike.then(|| StrikethroughStyle {
                thickness: px(1.),
                color: None,
            }),
            ..HighlightStyle::default()
        };
        looks.push((start..text.len(), style));
    }
    div()
        .min_w_0()
        .map(|area| match lines {
            Lines::One => area.truncate(),
            Lines::Wrap => area.w_full(),
        })
        .child(StyledText::new(text).with_default_highlights(&window.text_style(), looks))
        .into_any_element()
}

fn ring_id(row: PageId, property: PropertyId) -> SharedString {
    format!("ring-{row}-{property}").into()
}

/// A box over the rest of the window, for menus and editors.
pub(crate) fn popup_box(cx: &App) -> Div {
    let theme = cx.theme();
    v_flex()
        .occlude()
        .bg(theme.popover)
        .text_color(theme.popover_foreground)
        .border_1()
        .border_color(theme.border)
        .rounded(theme.radius)
        .shadow_lg()
        .text_sm()
}
