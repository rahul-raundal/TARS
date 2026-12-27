//! Shows a note as it looks on paper, and prints it.

use std::path::PathBuf;

use gpui::{App, SharedString};

/// Opens a window with an HTML file and the print window of Windows. The folder
/// of the file is removed when the window closes.
#[cfg(windows)]
pub(crate) fn open(title: SharedString, page: PathBuf, web_folder: PathBuf, cx: &mut App) {
    windows::open(title, page, web_folder, cx);
}

/// Shows the file in the browser, which can print it.
#[cfg(not(windows))]
pub(crate) fn open(_: SharedString, page: PathBuf, _: PathBuf, cx: &mut App) {
    cx.open_with_system(&page);
}

/// The address of a file on this computer.
#[cfg_attr(
    not(any(windows, test)),
    expect(dead_code, reason = "only Windows shows web pages")
)]
fn file_address(path: &std::path::Path) -> String {
    use std::fmt::Write as _;

    let mut address = "file:///".to_owned();
    for char in path.to_string_lossy().chars() {
        match char {
            '\\' => address.push('/'),
            ':' | '/' | '-' | '_' | '.' | '~' => address.push(char),
            _ if char.is_ascii_alphanumeric() => address.push(char),
            _ => {
                for byte in char.encode_utf8(&mut [0; 4]).bytes() {
                    // Writing to a string can't fail.
                    let _ = write!(address, "%{byte:02X}");
                }
            }
        }
    }
    address
}

#[cfg(windows)]
mod windows {
    use std::path::{Path, PathBuf};

    use futures_channel::mpsc;
    use gpui::{
        App, Bounds, Context, Entity, SharedString, Task, TitlebarOptions, Window, WindowBounds,
        WindowOptions, div, prelude::*, px, size,
    };
    use gpui_base::Root;
    use gpui_component::{
        ActiveTheme as _, Sizable as _, TitleBar,
        button::{Button, ButtonVariants as _},
        h_flex, v_flex,
    };
    use gpui_webview::WebView;
    use wry::{NewWindowResponse, PageLoadEvent, WebContext, WebViewBuilder};

    use super::file_address;
    use crate::library::transfer::remove_printed;

    struct PrintWindow {
        title: SharedString,
        view: Option<Entity<WebView>>,
        /// Holds what the web view stores, for as long as it is there.
        _context: WebContext,
        _loaded: Task<()>,
    }

    impl PrintWindow {
        fn new(
            title: SharedString,
            page: &Path,
            web_folder: PathBuf,
            window: &mut Window,
            cx: &mut Context<Self>,
        ) -> Self {
            let mut context = WebContext::new(Some(web_folder));
            let address = file_address(page);
            let (done, mut loaded) = mpsc::unbounded::<()>();
            let builder = WebViewBuilder::new_with_web_context(&mut context)
                .with_url(&address)
                .with_devtools(false)
                // Links in the note go nowhere from here.
                .with_navigation_handler(|url| url.starts_with("file:"))
                .with_new_window_req_handler(|_, _| NewWindowResponse::Deny)
                .with_download_started_handler(|_, _| false)
                .with_on_page_load_handler(move |event, _| match event {
                    // An error means that the window is closing.
                    PageLoadEvent::Finished => drop(done.unbounded_send(())),
                    PageLoadEvent::Started => {}
                });
            let view = match WebView::build(builder, window, cx) {
                Ok(view) => Some(cx.new(|_| view)),
                Err(error) => {
                    tracing::error!("could not make a web view: {error}");
                    None
                }
            };
            let loaded = cx.spawn(async move |this, cx| {
                if loaded.recv().await.is_ok() {
                    // An error here means the window was closed.
                    this.update(cx, |this: &mut Self, cx| this.print(cx)).ok();
                }
            });
            Self {
                title,
                view,
                _context: context,
                _loaded: loaded,
            }
        }

        fn print(&self, cx: &App) {
            if let Some(view) = &self.view
                && let Err(error) = view.read(cx).raw().print()
            {
                tracing::error!("could not print: {error}");
            }
        }
    }

    impl Render for PrintWindow {
        fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            let muted = cx.theme().muted_foreground;
            v_flex()
                .size_full()
                .bg(cx.theme().background)
                .text_color(cx.theme().foreground)
                .child(
                    TitleBar::new().child(
                        h_flex()
                            .flex_1()
                            .min_w_0()
                            .px_2()
                            .gap_3()
                            .text_sm()
                            .child(
                                div()
                                    .flex_1()
                                    .truncate()
                                    .text_color(muted)
                                    .child(self.title.clone()),
                            )
                            .child(
                                Button::new("print-again")
                                    .small()
                                    .primary()
                                    .label("Print…")
                                    .on_click(cx.listener(|this, _, _, cx| this.print(cx))),
                            ),
                    ),
                )
                .child(match &self.view {
                    Some(view) => div().flex_1().min_h_0().child(view.clone()),
                    None => div()
                        .p_4()
                        .text_color(muted)
                        .child("Printing needs Microsoft Edge WebView2, which is missing."),
                })
        }
    }

    pub(super) fn open(title: SharedString, page: PathBuf, web_folder: PathBuf, cx: &mut App) {
        let bounds = Bounds::centered(None, size(px(980.), px(760.)), cx);
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            window_min_size: Some(size(px(480.), px(400.))),
            titlebar: Some(TitlebarOptions {
                title: Some(title.clone()),
                ..TitleBar::title_bar_options()
            }),
            ..TitleBar::window_options()
        };
        let folder = page.parent().map(Path::to_owned);
        let window = cx.open_window(options, move |window, cx| {
            let view = cx.new(|cx| PrintWindow::new(title, &page, web_folder, window, cx));
            cx.observe_release(&view, move |_, cx| {
                if let Some(folder) = folder {
                    cx.background_spawn(async move { remove_printed(&folder) })
                        .detach();
                }
            })
            .detach();
            cx.new(|cx| Root::new(view, window, cx))
        });
        cx.spawn(async move |_| {
            if let Err(error) = window.await {
                tracing::error!("could not open the print window: {error:#}");
            }
        })
        .detach();
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::*;

    #[test]
    fn addresses_of_files_keep_every_sign() {
        let address = file_address(Path::new(r"C:\a b\नो#1%.html"));
        assert_eq!(address, "file:///C:/a%20b/%E0%A4%A8%E0%A5%8B%231%25.html");
    }
}
