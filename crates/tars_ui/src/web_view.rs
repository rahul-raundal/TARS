//! Shows a web page inside a note. Only Windows can do this.

use gpui::{App, Entity, Window};
use tars_editor::{Failure, WebPage};

use crate::library::Library;

#[cfg(windows)]
pub(crate) fn open(
    library: &Entity<Library>,
    url: &str,
    window: &mut Window,
    cx: &mut App,
) -> Result<WebPage, Failure> {
    use std::{rc::Rc, time::Duration};

    use futures_channel::mpsc;
    use gpui::{AppContext as _, Global};
    use gpui_webview::WebView;
    use wry::{NewWindowResponse, WebContext, WebViewBuilder};

    /// Every page shares its cookies with the others.
    struct SharedContext(WebContext);
    impl Global for SharedContext {}

    let mut shared = if cx.has_global::<SharedContext>() {
        cx.remove_global::<SharedContext>()
    } else {
        let folder = library.read(cx).web_folder();
        SharedContext(WebContext::new(Some(folder)))
    };
    let is_web = |url: &str| url.starts_with("https://") || url.starts_with("http://");
    let (popups, mut opened) = mpsc::unbounded::<String>();
    let builder = WebViewBuilder::new_with_web_context(&mut shared.0)
        .with_url(url)
        .with_devtools(false)
        .with_navigation_handler(move |url| is_web(&url) || url.starts_with("about:"))
        .with_new_window_req_handler(move |url, _| {
            if is_web(&url) {
                // An error means that the page is closing.
                popups.unbounded_send(url).ok();
            }
            NewWindowResponse::Deny
        })
        .with_download_started_handler(|_, _| false);
    let view = WebView::build(builder, window, cx);
    cx.set_global(shared);
    let view = view.map_err(|error| {
        tracing::error!("could not make a web view: {error}");
        Failure::from("Web pages can't be shown. Is Microsoft Edge WebView2 installed?")
    })?;
    // Links that want a window of their own open in the user's browser. One a
    // second is enough for clicks, and stops pages that open many.
    cx.spawn(async move |cx| {
        while let Ok(url) = opened.recv().await {
            cx.update(|cx| cx.open_url(&url));
            cx.background_executor().timer(Duration::from_secs(1)).await;
            while opened.try_recv().is_ok() {}
        }
    })
    .detach();
    let view = cx.new(|_| view);
    Ok(WebPage {
        view: view.clone().into(),
        show: Rc::new(move |shown, cx| {
            let changed = view.read(cx).set_visible(shown);
            if let Err(error) = changed {
                tracing::warn!("could not show or hide a web page: {error}");
            }
            view.update(cx, |_, cx| cx.notify());
        }),
    })
}

#[cfg(not(windows))]
pub(crate) fn open(
    _: &Entity<Library>,
    _: &str,
    _: &mut Window,
    _: &mut App,
) -> Result<WebPage, Failure> {
    Err("Web pages can only be shown on Windows.".into())
}
