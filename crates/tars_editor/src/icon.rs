//! The icon of a page.

use std::path::PathBuf;

use gpui::{AnyElement, Hsla, ObjectFit, Pixels, SharedString, div, img, prelude::*, px, svg};
use tars_core::{Color, FileHash, PageIcon};

/// The names of the icons that a page can have, which come with the app.
pub const SYMBOLS: [&str; 60] = [
    "file-text",
    "notebook-pen",
    "book-open",
    "bookmark",
    "calendar",
    "clock",
    "list-checks",
    "folder",
    "inbox",
    "mail",
    "message-circle",
    "phone",
    "users",
    "user",
    "building",
    "house",
    "map-pin",
    "map",
    "globe",
    "plane",
    "car",
    "train-front",
    "bike",
    "ship",
    "briefcase",
    "graduation-cap",
    "school",
    "presentation",
    "chart-pie",
    "chart-line",
    "calculator",
    "banknote",
    "credit-card",
    "shopping-cart",
    "package",
    "gift",
    "utensils",
    "coffee",
    "apple",
    "heart",
    "dumbbell",
    "stethoscope",
    "pill",
    "brain",
    "lightbulb",
    "rocket",
    "star",
    "flag",
    "target",
    "trophy",
    "music",
    "camera",
    "palette",
    "gamepad-2",
    "code",
    "bug",
    "database",
    "key",
    "leaf",
    "sun",
];

/// Draws the icon of a page, or a sheet of paper if it has none.
pub fn render_page_icon(
    icon: Option<&PageIcon>,
    size: Pixels,
    color: Hsla,
    tint: impl Fn(Color) -> Hsla,
    file: impl Fn(&FileHash) -> Option<PathBuf>,
) -> AnyElement {
    let symbol = |name: &str, color: Hsla| {
        svg()
            .path(SharedString::from(format!("icons/{name}.svg")))
            .flex_none()
            .size(size)
            .text_color(color)
            .into_any_element()
    };
    match icon {
        None => symbol("file-text", color),
        Some(PageIcon::Emoji(emoji)) => div()
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .size(size)
            .text_size(size * 0.85)
            .line_height(size)
            .child(SharedString::from(emoji.clone()))
            .into_any_element(),
        // A name from a newer version may not exist here.
        Some(PageIcon::Symbol { name, color: own }) => {
            let name = SYMBOLS
                .iter()
                .find(|known| **known == name.as_ref())
                .unwrap_or(&"file-text");
            symbol(name, own.map_or(color, tint))
        }
        Some(PageIcon::Image(hash)) => match file(hash) {
            Some(path) => img(path)
                .flex_none()
                .size(size)
                .rounded(px(3.))
                .object_fit(ObjectFit::Cover)
                .into_any_element(),
            None => symbol("file-text", color),
        },
    }
}
