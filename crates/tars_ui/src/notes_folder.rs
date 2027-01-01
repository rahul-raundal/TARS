//! Where the notes are kept: the window that asks for a folder, and the one that
//! is shown while the notes move. The app crate knows which folder is in use.

use std::{
    path::{Path, PathBuf},
    rc::Rc,
    sync::{
        Arc,
        atomic::{AtomicU8, Ordering},
    },
    time::Duration,
};

use anyhow::Result;
use gpui::{
    App, Bounds, Context, Global, PathPromptOptions, SharedString, Task, Window, WindowBounds,
    WindowHandle, WindowOptions, div, prelude::*, px, relative, size,
};
use gpui_base::Root;
use gpui_component::{
    ActiveTheme as _, Disableable as _, TitleBar, WindowExt as _,
    button::{Button, ButtonVariants as _},
    h_flex, v_flex,
};

/// How often the window looks how far the copy is.
const PROGRESS_EVERY: Duration = Duration::from_millis(100);

/// What Tars would do with a folder that the user chose.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FolderChoice {
    /// It has notes, which Tars would open.
    HasNotes(PathBuf),
    /// Tars would put new notes here. It can be a folder inside of the chosen one.
    Free(PathBuf),
}

impl FolderChoice {
    fn folder(&self) -> &Path {
        match self {
            Self::HasNotes(folder) | Self::Free(folder) => folder,
        }
    }
}

/// Knows which folder is in use. Problems are told in words for the user.
pub trait NotesFolder {
    /// What opening `chosen` would do.
    fn check(&self, chosen: &Path) -> Result<FolderChoice, SharedString>;
    /// Where the notes would be after moving them to `chosen`.
    fn check_move(&self, chosen: &Path) -> Result<PathBuf, SharedString>;
    /// Notes down that the notes move when Tars starts the next time, and that it
    /// starts again once it has ended.
    fn move_at_restart(&self, folder: &Path) -> Result<(), SharedString>;
}

struct InUse(Rc<dyn NotesFolder>);

impl Global for InUse {}

/// Lets the user move the notes from the settings.
pub fn set_notes_folder(cx: &mut App, folder: Rc<dyn NotesFolder>) {
    cx.set_global(InUse(folder));
}

pub(crate) fn notes_folder(cx: &App) -> Option<Rc<dyn NotesFolder>> {
    cx.try_global::<InUse>().map(|folder| folder.0.clone())
}

/// Lets the user choose a folder. `None` if they didn't.
pub(crate) fn ask_for_folder(cx: &mut App) -> Task<Option<PathBuf>> {
    let paths = cx.prompt_for_paths(PathPromptOptions {
        files: false,
        directories: true,
        multiple: false,
        prompt: Some("Choose Folder".into()),
    });
    cx.spawn(async move |_| match paths.await {
        Ok(Ok(paths)) => paths.and_then(|paths| paths.into_iter().next()),
        Ok(Err(error)) => {
            tracing::error!("could not ask for a folder: {error:#}");
            None
        }
        // The dialog went away without an answer.
        Err(_) => None,
    })
}

/// Why Tars asks for a folder.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WhyAsk {
    FirstStart,
    /// The notes were in this folder, and aren't any more.
    Missing(PathBuf),
}

/// Opens the notes in a folder, and their window.
pub type OpenFolder = Rc<dyn Fn(PathBuf, &mut App) -> Task<Result<(), SharedString>>>;

/// A window that is being opened. Dropping it cancels that.
pub type OpenWindow = Task<Result<WindowHandle<Root>>>;

enum Opening {
    No,
    Running,
    Failed(SharedString),
}

struct FolderWindow {
    why: WhyAsk,
    folders: Rc<dyn NotesFolder>,
    open: OpenFolder,
    choice: Option<FolderChoice>,
    opening: Opening,
}

impl FolderWindow {
    fn choose(&mut self, window: &Window, cx: &mut Context<Self>) {
        let chosen = ask_for_folder(cx);
        cx.spawn_in(window, async move |this, cx| {
            let Some(chosen) = chosen.await else {
                return;
            };
            // An error here only means that the window was closed.
            this.update(cx, |this, cx| {
                match this.folders.check(&chosen) {
                    Ok(choice) => {
                        this.choice = Some(choice);
                        this.opening = Opening::No;
                    }
                    Err(why) => this.opening = Opening::Failed(why),
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn try_again(&mut self, folder: &Path, window: &mut Window, cx: &mut Context<Self>) {
        match self.folders.check(folder) {
            Ok(FolderChoice::HasNotes(folder)) => self.start(folder, window, cx),
            Ok(FolderChoice::Free(_)) | Err(_) => {
                self.opening = Opening::Failed("Your notes still aren't there.".into());
                cx.notify();
            }
        }
    }

    fn start(&mut self, folder: PathBuf, window: &mut Window, cx: &mut Context<Self>) {
        if matches!(self.opening, Opening::Running) {
            return;
        }
        self.opening = Opening::Running;
        cx.notify();
        let opened = (self.open)(folder, cx);
        cx.spawn_in(window, async move |this, cx| {
            let opened = opened.await;
            // An error here only means that the window was closed.
            this.update_in(cx, |this, window, cx| match opened {
                Ok(()) => window.remove_window(),
                Err(why) => {
                    this.opening = Opening::Failed(why);
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
    }

    fn buttons(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let is_busy = matches!(self.opening, Opening::Running);
        let again = match &self.why {
            WhyAsk::Missing(folder) if self.choice.is_none() => Some(folder.clone()),
            WhyAsk::Missing(_) | WhyAsk::FirstStart => None,
        };
        let start = self.choice.clone().map(|choice| {
            let label = match (&choice, &self.why) {
                (FolderChoice::HasNotes(_), _) => "Open These Notes",
                (FolderChoice::Free(_), WhyAsk::FirstStart) => "Start",
                (FolderChoice::Free(_), WhyAsk::Missing(_)) => "Start Without Notes",
            };
            let folder = choice.folder().to_owned();
            Button::new("start")
                .primary()
                .label(label)
                .disabled(is_busy)
                .debug_selector(|| "start".into())
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.start(folder.clone(), window, cx);
                }))
        });
        h_flex()
            .justify_end()
            .gap_2()
            .child(
                Button::new("choose")
                    .label("Choose Folder…")
                    .disabled(is_busy)
                    .debug_selector(|| "choose".into())
                    .on_click(cx.listener(|this, _, window, cx| this.choose(window, cx))),
            )
            .children(again.map(|folder| {
                Button::new("again")
                    .primary()
                    .label("Try Again")
                    .disabled(is_busy)
                    .debug_selector(|| "again".into())
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.try_again(&folder, window, cx);
                    }))
            }))
            .children(start)
    }
}

impl Render for FolderWindow {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let buttons = self.buttons(cx).into_any_element();
        let (title, text): (_, SharedString) = match &self.why {
            WhyAsk::FirstStart => (
                "Where should Tars keep your notes?",
                "Everything goes into this folder, with pictures and other files. You can move it \
                 later in the settings."
                    .into(),
            ),
            WhyAsk::Missing(folder) => (
                "Tars can't find your notes",
                format!(
                    "They were in {}. If that is on a disk that isn't connected, connect it and \
                     try again.",
                    folder.display()
                )
                .into(),
            ),
        };
        let about = self.choice.as_ref().map(|choice| match choice {
            FolderChoice::HasNotes(_) => "There are already notes in this folder.",
            FolderChoice::Free(_) => "Tars starts here without any notes.",
        });
        let theme = cx.theme();
        v_flex()
            .size_full()
            .bg(theme.background)
            .text_color(theme.foreground)
            .child(TitleBar::new().child("Tars"))
            .child(
                v_flex()
                    .flex_1()
                    .gap_3()
                    .p_6()
                    .child(div().text_xl().child(title))
                    .child(div().text_color(theme.muted_foreground).child(text))
                    .children(self.choice.as_ref().map(|choice| {
                        let folder = choice.folder().display().to_string();
                        div()
                            .p_2()
                            .border_1()
                            .border_color(theme.border)
                            .rounded(theme.radius)
                            .child(SharedString::from(folder))
                    }))
                    .children(about.map(|about| {
                        div()
                            .text_sm()
                            .text_color(theme.muted_foreground)
                            .child(about)
                    }))
                    .children(match &self.opening {
                        Opening::No | Opening::Running => None,
                        Opening::Failed(why) => {
                            Some(div().text_sm().text_color(theme.danger).child(why.clone()))
                        }
                    })
                    .child(div().flex_1())
                    .child(buttons),
            )
    }
}

fn options(height: f32, cx: &App) -> WindowOptions {
    let bounds = Bounds::centered(None, size(px(560.), px(height)), cx);
    WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(bounds)),
        ..TitleBar::window_options()
    }
}

/// Opens the window that asks where the notes should be. It closes itself when
/// `open` has opened them. `suggested` is used unless the user chooses another one.
pub fn open_folder_window(
    why: WhyAsk,
    suggested: Option<&Path>,
    folders: Rc<dyn NotesFolder>,
    open: OpenFolder,
    cx: &mut App,
) -> OpenWindow {
    let choice = suggested.and_then(|suggested| match folders.check(suggested) {
        Ok(choice) => Some(choice),
        Err(why) => {
            tracing::warn!("the usual folder can't be used: {why}");
            None
        }
    });
    cx.open_window(options(360., cx), |window, cx| {
        window.set_window_title("Tars");
        let view = cx.new(|_| FolderWindow {
            why,
            folders,
            open,
            choice,
            opening: Opening::No,
        });
        cx.new(|cx| Root::new(view, window, cx))
    })
}

struct MovingWindow {
    folder: SharedString,
    percent: u8,
    _watch: Task<()>,
}

impl Render for MovingWindow {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        v_flex()
            .size_full()
            .bg(theme.background)
            .text_color(theme.foreground)
            .child(TitleBar::new().child("Tars"))
            .child(
                v_flex()
                    .flex_1()
                    .justify_center()
                    .gap_3()
                    .p_6()
                    .child(
                        div()
                            .text_xl()
                            .child(format!("Moving your notes… {}%", self.percent)),
                    )
                    .child(
                        div()
                            .text_color(theme.muted_foreground)
                            .child(self.folder.clone()),
                    )
                    .child(
                        div().h_2().w_full().rounded_full().bg(theme.muted).child(
                            div()
                                .h_full()
                                .rounded_full()
                                .bg(theme.primary)
                                .w(relative(f32::from(self.percent) / 100.)),
                        ),
                    ),
            )
    }
}

/// Opens a window that says how far the copy to `folder` is. `percent` is
/// written by the thread that copies.
pub fn open_moving_window(folder: &Path, percent: Arc<AtomicU8>, cx: &mut App) -> OpenWindow {
    let folder = folder.display().to_string().into();
    cx.open_window(options(220., cx), |window, cx| {
        window.set_window_title("Tars");
        let view = cx.new(|cx: &mut Context<MovingWindow>| MovingWindow {
            folder,
            percent: 0,
            _watch: cx.spawn(async move |this, cx| {
                loop {
                    cx.background_executor().timer(PROGRESS_EVERY).await;
                    let now = percent.load(Ordering::Relaxed).min(100);
                    let shown = this.update(cx, |this, cx| {
                        if this.percent != now {
                            this.percent = now;
                            cx.notify();
                        }
                    });
                    // The window was closed.
                    if shown.is_err() {
                        return;
                    }
                }
            }),
        });
        cx.new(|cx| Root::new(view, window, cx))
    })
}

/// Says in the main window that the notes are still where they were.
pub fn tell_move_failed(window: WindowHandle<Root>, why: SharedString, cx: &mut App) {
    let told = window.update(cx, |_, window, cx| {
        // The window is being updated, and dialogs are part of it.
        window.defer(cx, move |window, cx| {
            window.open_alert_dialog(cx, move |dialog, _, _| {
                dialog
                    .title("Your notes were not moved")
                    .description(format!(
                        "They are still in the old folder. What went wrong: {why}"
                    ))
            });
        });
    });
    if let Err(error) = told {
        tracing::error!("could not say that the notes were not moved: {error:#}");
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;

    use gpui::{TestAppContext, VisualTestContext};

    use super::*;

    /// Every folder with "old" in its name has notes, and "bad" can't be used.
    #[derive(Default)]
    struct Folders {
        opened: RefCell<Vec<PathBuf>>,
    }

    impl NotesFolder for Folders {
        fn check(&self, chosen: &Path) -> Result<FolderChoice, SharedString> {
            let name = chosen.to_string_lossy();
            if name.contains("bad") {
                Err("No.".into())
            } else if name.contains("old") {
                Ok(FolderChoice::HasNotes(chosen.to_owned()))
            } else {
                Ok(FolderChoice::Free(chosen.join("Tars")))
            }
        }

        fn check_move(&self, _: &Path) -> Result<PathBuf, SharedString> {
            Err("No.".into())
        }

        fn move_at_restart(&self, _: &Path) -> Result<(), SharedString> {
            Err("No.".into())
        }
    }

    async fn open(
        why: WhyAsk,
        suggested: Option<&str>,
        cx: &mut TestAppContext,
    ) -> (Rc<Folders>, VisualTestContext) {
        let folders = Rc::new(Folders::default());
        let window = cx
            .update(|cx| {
                crate::init(cx);
                let opened = folders.clone();
                let open: OpenFolder = Rc::new(move |folder, _| {
                    let result = if folder.ends_with("full/Tars") {
                        Err("The disk is full.".into())
                    } else {
                        opened.opened.borrow_mut().push(folder);
                        Ok(())
                    };
                    Task::ready(result)
                });
                let suggested = suggested.map(Path::new);
                open_folder_window(why, suggested, folders.clone(), open, cx)
            })
            .await
            .unwrap();
        let cx = VisualTestContext::from_window(window.into(), cx);
        cx.run_until_parked();
        (folders, cx)
    }

    fn click(name: &'static str, cx: &mut VisualTestContext) {
        let bounds = cx.debug_bounds(name).expect(name);
        cx.simulate_click(bounds.center(), gpui::Modifiers::default());
        cx.run_until_parked();
    }

    fn choose(folder: Option<&str>, cx: &mut VisualTestContext) {
        click("choose", cx);
        let folder = folder.map(PathBuf::from);
        cx.simulate_path_prompt_response(|options| {
            assert!(options.directories && !options.files);
            folder.map(|folder| vec![folder])
        });
        cx.run_until_parked();
    }

    #[gpui::test]
    async fn the_usual_folder_needs_one_click(cx: &mut TestAppContext) {
        let (folders, mut cx) = open(WhyAsk::FirstStart, Some("usual"), cx).await;
        // Closing the folder dialog changes nothing.
        choose(None, &mut cx);
        click("start", &mut cx);
        assert_eq!(*folders.opened.borrow(), [Path::new("usual/Tars")]);
        assert!(cx.windows().is_empty(), "the window closes itself");
    }

    #[gpui::test]
    async fn another_folder_can_be_chosen(cx: &mut TestAppContext) {
        let (folders, mut cx) = open(WhyAsk::FirstStart, Some("usual"), cx).await;
        choose(Some("full"), &mut cx);
        click("start", &mut cx);
        assert!(folders.opened.borrow().is_empty());
        // It can't be opened, so the window stays and asks for another one.
        choose(Some("bad"), &mut cx);
        choose(Some("old"), &mut cx);
        click("start", &mut cx);
        assert_eq!(*folders.opened.borrow(), [Path::new("old")]);
    }

    #[gpui::test]
    async fn missing_notes_are_never_replaced_by_empty_ones(cx: &mut TestAppContext) {
        let (folders, mut cx) = open(WhyAsk::Missing("gone".into()), None, cx).await;
        assert!(cx.debug_bounds("start").is_none());
        click("again", &mut cx);
        assert!(folders.opened.borrow().is_empty());
        choose(Some("old"), &mut cx);
        click("start", &mut cx);
        assert_eq!(*folders.opened.borrow(), [Path::new("old")]);
    }

    #[gpui::test]
    async fn notes_on_a_disk_that_is_back_open(cx: &mut TestAppContext) {
        let (folders, mut cx) = open(WhyAsk::Missing("old".into()), None, cx).await;
        click("again", &mut cx);
        assert_eq!(*folders.opened.borrow(), [Path::new("old")]);
    }
}
