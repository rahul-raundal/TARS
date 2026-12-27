use std::{collections::HashMap, fs, sync::Arc, time::Duration};

use futures_channel::mpsc;
use gpui::{
    AnyWindowHandle, App, Bounds, Context, Entity, Focusable as _, Global, SharedString,
    Subscription, Task, TitlebarOptions, Window, WindowBounds, WindowOptions, div, prelude::*, px,
    size,
};
use gpui_base::Root;
use gpui_component::{
    ActiveTheme as _, Sizable as _, Theme, TitleBar,
    button::{Button, ButtonVariants as _},
    v_flex,
};
use gpui_webview::WebView;
use tars_core::{BlockId, StoredFile};
use tars_editor::NewFile;
use wry::{
    NewWindowResponse, PermissionKind, PermissionResponse, WebContext, WebViewBuilder,
    WebViewBuilderExtWindows as _,
};

use super::{
    DrawingPlace,
    page::{ADDRESS, Drawn, Host, Message, ORIGIN, SCHEME},
};
use crate::{
    library::{Library, LibraryEvent, files::Drawing},
    note_window::watch_use,
    theme,
};

/// How often a drawing goes into its note while the user draws.
const KEEP_EVERY: Duration = Duration::from_secs(30);
/// How long the page may take to send the last changes when its window closes.
const LONGEST_FINISH: Duration = Duration::from_secs(5);

/// The windows that are open, so that no drawing is open twice.
#[derive(Default)]
struct OpenDrawings(HashMap<BlockId, AnyWindowHandle>);
impl Global for OpenDrawings {}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum PageState {
    Loading,
    Ready,
    /// There is nothing to draw on.
    Unusable(&'static str),
}

enum Closing {
    No,
    /// Waits for the last changes.
    Asked {
        _limit: Task<()>,
    },
    /// Closes as soon as everything is in the note.
    Keeping,
    Done,
}

struct DrawWindow {
    place: DrawingPlace,
    /// What the file of the drawing is called.
    name: SharedString,
    /// Whether the note shows a drawing yet.
    has_picture: bool,
    view: Option<Entity<WebView>>,
    page: PageState,
    /// Drawn since the note last got the drawing.
    unkept: Option<Drawn>,
    keeping: Option<Task<()>>,
    /// The picture that [`Self::keeping`] stores.
    stored_now: Option<Arc<[u8]>>,
    keep_later: Option<Task<()>>,
    failure: Option<SharedString>,
    closing: Closing,
    /// Holds what the web view stores, for as long as it is there.
    _context: WebContext,
    _messages: Task<()>,
    _subscriptions: [Subscription; 4],
}

impl DrawWindow {
    fn new(
        place: DrawingPlace,
        file: Option<&StoredFile>,
        picture: Option<Arc<[u8]>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let mut context = WebContext::new(Some(place.library.read(cx).web_folder()));
        let (messages, mut received) = mpsc::unbounded();
        let (popups, mut opened) = mpsc::unbounded::<String>();
        let host = Host {
            picture,
            is_dark: cx.theme().is_dark(),
            messages,
        };
        let builder = WebViewBuilder::new_with_web_context(&mut context)
            .with_custom_protocol(SCHEME.into(), move |_, request| host.answer(request))
            .with_url(ADDRESS)
            .with_devtools(false)
            .with_clipboard(true)
            // Loading the page again would lose what was drawn last.
            .with_browser_accelerator_keys(false)
            .with_hotkeys_zoom(false)
            .with_permission_handler(|kind| match kind {
                PermissionKind::ClipboardRead => PermissionResponse::Allow,
                _ => PermissionResponse::Deny,
            })
            .with_navigation_handler(|url| url.starts_with(ORIGIN) || url.starts_with(ADDRESS))
            .with_new_window_req_handler(move |url, _| {
                if url.starts_with("https://") || url.starts_with("http://") {
                    // An error means that the window is closing.
                    popups.unbounded_send(url).ok();
                }
                NewWindowResponse::Deny
            })
            .with_download_started_handler(|_, _| false);
        let (view, page) = match WebView::build(builder, window, cx) {
            Ok(view) => (Some(cx.new(|_| view)), PageState::Loading),
            Err(error) => {
                tracing::error!("could not make a web view: {error}");
                let why = "Drawing needs Microsoft Edge WebView2, which is missing.";
                (None, PageState::Unusable(why))
            }
        };
        let messages = cx.spawn_in(window, async move |this, cx| {
            while let Ok(message) = received.recv().await {
                let taken = this.update_in(cx, |this, window, cx| this.take(message, window, cx));
                if taken.is_err() {
                    // The window was closed.
                    return;
                }
            }
        });
        // Links in a drawing open in the user's browser, one a second.
        cx.spawn(async move |_, cx| {
            while let Ok(url) = opened.recv().await {
                cx.update(|cx| cx.open_url(&url));
                cx.background_executor().timer(Duration::from_secs(1)).await;
                while opened.try_recv().is_ok() {}
            }
        })
        .detach();
        let this = cx.weak_entity();
        window.on_window_should_close(cx, move |window, cx| {
            // An error here means that there is nothing left to keep.
            this.update(cx, |this, cx| this.may_close(window, cx))
                .unwrap_or(true)
        });
        let subscriptions = [
            cx.observe_window_activation(window, |this, window, cx| {
                if window.is_window_active() {
                    if let Some(view) = &this.view {
                        view.update(cx, |view, cx| view.focus_handle(cx).focus(window, cx));
                    }
                } else {
                    // The user may look at the note now.
                    this.keep(window, cx);
                }
            }),
            cx.observe_global::<Theme>(|this, cx| {
                let is_dark = cx.theme().is_dark();
                this.run(&format!("window.tarsDark?.({is_dark})"), cx);
                cx.notify();
            }),
            cx.on_app_quit(|this, cx| {
                this.keep_at_once(cx);
                async {}
            }),
            cx.subscribe_in(&place.library, window, |this, _, event, window, cx| {
                if matches!(event, LibraryEvent::NotesLocked)
                    && this.place.library.read(cx).is_sealed(this.place.page)
                {
                    this.keep_at_once(cx);
                    window.defer(cx, |window, _| window.remove_window());
                }
            }),
        ];
        Self {
            place,
            name: file.map_or(StoredFile::NEW_DRAWING.into(), |file| {
                SharedString::from(file.name.clone())
            }),
            has_picture: file.is_some(),
            view,
            page,
            unkept: None,
            keeping: None,
            stored_now: None,
            keep_later: None,
            failure: None,
            closing: Closing::No,
            _context: context,
            _messages: messages,
            _subscriptions: subscriptions,
        }
    }

    /// Runs a script in the page.
    fn run(&self, script: &str, cx: &App) {
        if let Some(view) = &self.view
            && let Err(error) = view.read(cx).raw().evaluate_script(script)
        {
            tracing::error!("could not reach the drawing page: {error}");
        }
    }

    fn take(&mut self, message: Message, window: &mut Window, cx: &mut Context<Self>) {
        match message {
            Message::Ready => self.page = PageState::Ready,
            Message::Unreadable => {
                self.page = PageState::Unusable("This picture has no drawing that can be read.");
            }
            Message::Drawn(drawn) => {
                self.unkept = Some(drawn);
                self.failure = None;
                // Tars doesn't see the mouse and the keys of a web view.
                let library = &self.place.library;
                library.update(cx, |library, cx| library.was_used(cx));
                if window.is_window_active() {
                    self.keep_soon(window, cx);
                } else {
                    self.keep(window, cx);
                }
            }
            Message::Save => self.keep(window, cx),
            Message::Close => {
                if self.may_close(window, cx) {
                    window.remove_window();
                }
            }
            Message::Finished => self.finish(window, cx),
            Message::Failed => {
                self.closing = Closing::No;
                self.failure = Some("Your last change could not be saved.".into());
            }
        }
        cx.notify();
    }

    fn keep_soon(&mut self, window: &Window, cx: &Context<Self>) {
        if self.keep_later.is_none() {
            self.keep_later = Some(cx.spawn_in(window, async move |this, cx| {
                cx.background_executor().timer(KEEP_EVERY).await;
                // An error here only means the window is closing.
                this.update_in(cx, |this, window, cx| this.keep(window, cx))
                    .ok();
            }));
        }
    }

    /// Puts what was drawn in the note.
    fn keep(&mut self, window: &Window, cx: &mut Context<Self>) {
        self.keep_later = None;
        // One at a time, or an older picture could arrive last.
        if self.keeping.is_some() {
            return;
        }
        match self.unkept.take() {
            Some(Drawn::Picture(bytes)) => {
                self.stored_now = Some(bytes.clone());
                let file = self.store(&bytes, cx);
                self.keeping = Some(cx.spawn_in(window, async move |this, cx| {
                    let file = file.await;
                    // An error here means that the window was closed.
                    this.update_in(cx, |this, window, cx| this.kept(file, window, cx))
                        .ok();
                }));
            }
            // It may only be empty for a moment. The block goes when the window
            // closes.
            Some(Drawn::Nothing) if !matches!(self.closing, Closing::Keeping) => {
                self.unkept = Some(Drawn::Nothing);
            }
            Some(Drawn::Nothing) => {
                self.has_picture = false;
                self.close(window, cx);
            }
            None => self.close(window, cx),
        }
    }

    fn store(
        &self,
        bytes: &[u8],
        cx: &mut Context<Self>,
    ) -> Task<Result<StoredFile, SharedString>> {
        let new = NewFile::Bytes {
            name: self.name.clone(),
            bytes: bytes.to_vec(),
        };
        let library = &self.place.library;
        library.update(cx, |library, cx| library.add_file(new, cx))
    }

    fn kept(
        &mut self,
        file: Result<StoredFile, SharedString>,
        window: &Window,
        cx: &mut Context<Self>,
    ) {
        self.keeping = None;
        self.stored_now = None;
        match file {
            Ok(file) => {
                self.has_picture = true;
                self.set(Some(file), cx);
                if self.unkept.is_some() || matches!(self.closing, Closing::Keeping) {
                    self.keep(window, cx);
                }
            }
            Err(why) => {
                self.failure = Some(why);
                self.closing = Closing::No;
                // The page only sends what has changed since.
                self.run("window.tarsAgain?.()", cx);
            }
        }
        cx.notify();
    }

    /// Later, as the note may be in the middle of something.
    fn set(&self, file: Option<StoredFile>, cx: &mut Context<Self>) {
        let place = self.place.clone();
        cx.defer(move |cx| place.set(file, cx));
    }

    /// For when there is no time left: Tars quits, or the note is locked.
    fn keep_at_once(&mut self, cx: &mut Context<Self>) {
        self.keeping = None;
        self.keep_later = None;
        self.closing = Closing::Done;
        let stored_now = self.stored_now.take().map(Drawn::Picture);
        let drawing = match self.unkept.take().or(stored_now) {
            Some(Drawn::Picture(bytes)) => Drawing::Picture {
                name: self.name.clone(),
                bytes,
            },
            Some(Drawn::Nothing) => Drawing::Nothing,
            None if self.has_picture => return,
            None => Drawing::Nothing,
        };
        let (page, block) = (self.place.page, self.place.block);
        self.place.library.update(cx, |library, cx| {
            library.set_drawing(page, block, drawing, cx);
        });
    }

    // Closing

    /// Whether the window can close now. If not, it closes itself later.
    fn may_close(&mut self, window: &Window, cx: &mut Context<Self>) -> bool {
        match (&self.closing, self.page) {
            (Closing::Done, _) => true,
            (Closing::Asked { .. } | Closing::Keeping, _) => false,
            // Nothing was drawn yet.
            (Closing::No, PageState::Loading | PageState::Unusable(_)) => {
                self.leave(cx);
                true
            }
            (Closing::No, PageState::Ready) => {
                let limit = cx.spawn_in(window, async move |this, cx| {
                    cx.background_executor().timer(LONGEST_FINISH).await;
                    // An error here means that the window has closed.
                    this.update_in(cx, |this, window, cx| {
                        tracing::warn!("the drawing page did not answer in time");
                        this.finish(window, cx);
                    })
                    .ok();
                });
                self.closing = Closing::Asked { _limit: limit };
                self.run("window.tarsFinish()", cx);
                false
            }
        }
    }

    fn finish(&mut self, window: &Window, cx: &mut Context<Self>) {
        if matches!(self.closing, Closing::Asked { .. }) {
            self.closing = Closing::Keeping;
            self.keep(window, cx);
        }
    }

    fn close(&mut self, window: &Window, cx: &mut Context<Self>) {
        if matches!(self.closing, Closing::Keeping) {
            self.leave(cx);
            window.defer(cx, |window, _| window.remove_window());
        }
    }

    /// The last thing to do before the window goes.
    fn leave(&mut self, cx: &mut Context<Self>) {
        self.closing = Closing::Done;
        if !self.has_picture {
            self.set(None, cx);
        }
    }

    fn discard(&mut self, window: &Window, cx: &mut Context<Self>) {
        self.closing = Closing::Keeping;
        self.close(window, cx);
    }
}

impl Render for DrawWindow {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let muted = cx.theme().muted_foreground;
        let place = self.place.library.read(cx).title(self.place.page);
        let title = match place {
            Some(note) if !note.is_empty() => format!("Drawing in {note}"),
            _ => "Drawing".into(),
        };
        let failure = self.failure.clone();
        let bar = theme::title_bar(cx)
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .px_2()
                    .truncate()
                    .text_sm()
                    .text_color(muted)
                    .child(title),
            )
            .when_some(failure, |bar, why| {
                bar.child(
                    div()
                        .px_2()
                        .text_sm()
                        .text_color(cx.theme().danger)
                        .child(why),
                )
                .child(
                    Button::new("close-anyway")
                        .small()
                        .danger()
                        .label("Close without saving")
                        .on_click(cx.listener(|this, _, window, cx| this.discard(window, cx))),
                )
            });
        watch_use(v_flex(), &self.place.library)
            .size_full()
            .relative()
            .text_color(cx.theme().foreground)
            .child(theme::window_surface(cx))
            .child(bar)
            .child(match (&self.view, self.page) {
                (_, PageState::Unusable(why)) => {
                    div().p_4().text_color(muted).child(why).into_any_element()
                }
                (Some(view), PageState::Loading | PageState::Ready) => div()
                    .flex_1()
                    .min_h_0()
                    .child(view.clone())
                    .into_any_element(),
                (None, PageState::Loading | PageState::Ready) => div().into_any_element(),
            })
    }
}

/// Brings the window of a drawing to the front, or opens one.
pub(crate) fn open(place: DrawingPlace, file: Option<StoredFile>, cx: &mut App) {
    let open = cx
        .default_global::<OpenDrawings>()
        .0
        .get(&place.block)
        .copied();
    if let Some(window) = open
        && window
            .update(cx, |_, window, _| window.activate_window())
            .is_ok()
    {
        return;
    }
    let path = file
        .as_ref()
        .map(|file| place.library.read(cx).file_path(&file.hash));
    let read = cx.background_spawn(async move { path.map(fs::read).transpose() });
    cx.spawn(async move |cx| {
        let picture = match read.await {
            Ok(picture) => picture.map(Arc::from),
            Err(error) => {
                tracing::error!("could not read a drawing: {error}");
                let notice = LibraryEvent::Notice("This drawing is missing.".into());
                return cx.update(|cx| {
                    place
                        .library
                        .update(cx, |_: &mut Library, cx| cx.emit(notice));
                });
            }
        };
        cx.update(|cx| open_window(place, file, picture, cx));
    })
    .detach();
}

fn open_window(
    place: DrawingPlace,
    file: Option<StoredFile>,
    picture: Option<Arc<[u8]>>,
    cx: &mut App,
) {
    let bounds = Bounds::centered(None, size(px(1180.), px(800.)), cx);
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(bounds)),
        window_min_size: Some(size(px(520.), px(420.))),
        titlebar: Some(TitlebarOptions {
            title: Some("Drawing".into()),
            ..TitleBar::title_bar_options()
        }),
        ..TitleBar::window_options()
    };
    let block = place.block;
    let window = cx.open_window(options, move |window, cx| {
        let view = cx.new(|cx| DrawWindow::new(place, file.as_ref(), picture, window, cx));
        let handle = window.window_handle();
        cx.default_global::<OpenDrawings>().0.insert(block, handle);
        cx.observe_release(&view, move |_, cx| {
            cx.default_global::<OpenDrawings>().0.remove(&block);
        })
        .detach();
        cx.new(|cx| Root::new(view, window, cx))
    });
    cx.spawn(async move |_| {
        if let Err(error) = window.await {
            tracing::error!("could not open a drawing window: {error:#}");
        }
    })
    .detach();
}
