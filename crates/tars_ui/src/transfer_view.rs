//! The windows for exporting, importing and printing notes.

use std::path::PathBuf;

use gpui::{
    AnyElement, App, Context, Div, Entity, PathPromptOptions, SharedString, Task, WeakEntity,
    Window, div, prelude::*, rems,
};
use gpui_component::{
    ActiveTheme as _, Disableable as _, WindowExt as _,
    button::{Button, ButtonVariants as _},
    h_flex,
    switch::Switch,
    v_flex,
};
use tars_core::{FolderId, PageId, safe_file_name};
use tars_transfer::{Format, ImportKind, Lost, Paper, PaperLook};

use crate::{
    database::select,
    dates,
    library::{
        Library, LibraryEvent,
        files::downloads,
        transfer::{ExportScope, ExportTo, Exported, ImportDone, LeftOut},
    },
    main_window, print_window,
};

/// The most names of files that a window lists.
const MOST_NAMES: usize = 8;

/// What a window for exports or imports is doing.
enum Step<T> {
    Ready,
    /// Dropping the task would stop it halfway, so the window stays open.
    Working {
        _task: Task<()>,
    },
    Failed(SharedString),
    Done(T),
}

impl<T> Step<T> {
    const fn is_working(&self) -> bool {
        matches!(self, Self::Working { .. })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ExportAs {
    Markdown,
    Html,
    Pdf,
}

impl ExportAs {
    const fn label(self) -> &'static str {
        match self {
            Self::Markdown => "Markdown and CSV",
            Self::Html => "HTML",
            Self::Pdf => "PDF",
        }
    }

    const fn about(self) -> &'static str {
        match self {
            Self::Markdown => {
                "For other notes apps, and for bringing notes back into Tars. Databases become \
                 tables that spreadsheets can open."
            }
            Self::Html => "Looks most like the notes. Any browser can open it.",
            Self::Pdf => "For reading, printing and sending.",
        }
    }
}

fn count(number: usize, name: &str) -> String {
    let plural = if number == 1 { "" } else { "s" };
    format!("{number} {name}{plural}")
}

fn line(label: &'static str) -> Div {
    h_flex()
        .min_h(rems(1.9))
        .gap_2()
        .child(div().flex_none().w(rems(7.)).child(label))
}

fn small(text: impl Into<SharedString>, cx: &App) -> Div {
    div()
        .text_sm()
        .text_color(cx.theme().muted_foreground)
        .child(text.into())
}

fn failure(text: SharedString, cx: &App) -> Div {
    div().text_sm().text_color(cx.theme().danger).child(text)
}

fn close_button(label: &'static str) -> Button {
    Button::new("close-transfer")
        .label(label)
        .on_click(|_, window, cx| window.close_dialog(cx))
}

/// Everything that is not in an export, or looks different there.
fn what_is_missing(lost: &[(Lost, usize)], left_out: LeftOut) -> Vec<SharedString> {
    let mut lines = Vec::new();
    if left_out.locked > 0 {
        let notes = count(left_out.locked, "locked note");
        lines.push(format!("Left out: {notes}. Export each one by itself.").into());
    }
    if left_out.archived > 0 {
        let notes = count(left_out.archived, "archived note");
        lines.push(format!("Left out: {notes}").into());
    }
    lines.extend(lost.iter().map(|(lost, times)| match times {
        0 | 1 => SharedString::from(lost.label()),
        _ => format!("{} ({times} times)", lost.label()).into(),
    }));
    lines
}

// Export

struct ExportForm {
    library: Entity<Library>,
    scope: ExportScope,
    name: String,
    format: ExportAs,
    /// `None` if there are no other pages inside, so there is nothing to ask.
    with_inside: Option<bool>,
    look: PaperLook,
    step: Step<Exported>,
}

impl ExportForm {
    fn scope(&self) -> ExportScope {
        match self.scope {
            ExportScope::Page { page, .. } => ExportScope::Page {
                page,
                with_inside: self.with_inside.unwrap_or(false),
            },
            scope @ (ExportScope::Folder(_) | ExportScope::All) => scope,
        }
    }

    /// Asks where the export goes, then makes it.
    fn choose_place(&mut self, cx: &mut Context<Self>) {
        let (format, look) = (self.format, self.look);
        let is_page = matches!(self.scope, ExportScope::Page { .. });
        // Many notes get a folder of their own.
        let own_folder = (!is_page).then(|| {
            let day = dates::today().strftime("%Y-%m-%d");
            safe_file_name(&format!("{} {day}", self.name))
        });
        let task = if format == ExportAs::Pdf {
            let name = format!("{}.pdf", safe_file_name(&self.name));
            let place = cx.prompt_for_new_path(&downloads(), Some(&name));
            cx.spawn(async move |this, cx| {
                // An error means that the dialog went away without an answer.
                let place = place.await.ok().and_then(Result::ok).flatten();
                let to = place.map(|path| ExportTo::Pdf(look, path));
                Self::run(&this, to, cx).await;
            })
        } else {
            let place = cx.prompt_for_paths(PathPromptOptions {
                files: false,
                directories: true,
                multiple: false,
                prompt: Some("Export Here".into()),
            });
            let format = match format {
                ExportAs::Markdown => Format::Markdown,
                ExportAs::Html | ExportAs::Pdf => Format::Html,
            };
            cx.spawn(async move |this, cx| {
                let place = place.await.ok().and_then(Result::ok).flatten();
                let folder = place.and_then(|paths| paths.into_iter().next());
                let to = folder.map(|folder| {
                    let folder = match own_folder {
                        Some(name) => folder.join(name),
                        None => folder,
                    };
                    ExportTo::Folder(format, folder)
                });
                Self::run(&this, to, cx).await;
            })
        };
        self.step = Step::Working { _task: task };
        cx.notify();
    }

    async fn run(this: &WeakEntity<Self>, to: Option<ExportTo>, cx: &mut gpui::AsyncApp) {
        let export = this.update(cx, |this, cx| {
            let Some(to) = to else {
                this.step = Step::Ready;
                cx.notify();
                return None;
            };
            let scope = this.scope();
            let work = this
                .library
                .update(cx, |library, cx| library.export(scope, to, cx));
            Some(work)
        });
        // An error here means that the window was closed.
        let Ok(Some(export)) = export else {
            return;
        };
        let done = export.await;
        this.update(cx, |this, cx| {
            this.step = match done {
                Ok(done) => Step::Done(done),
                Err(why) => Step::Failed(why),
            };
            cx.notify();
        })
        .ok();
    }

    fn options(&self, cx: &mut Context<Self>) -> Div {
        let formats = [ExportAs::Markdown, ExportAs::Html, ExportAs::Pdf];
        // Notes in several folders make no single document.
        let formats = formats
            .into_iter()
            .filter(|format| {
                *format != ExportAs::Pdf || matches!(self.scope, ExportScope::Page { .. })
            })
            .map(|format| (format.label().into(), format))
            .collect();
        v_flex()
            .gap_1()
            .child(line("Format").child(select(
                "export-format",
                &self.format,
                formats,
                cx,
                |this: &mut Self, format, _, cx| {
                    this.format = format;
                    cx.notify();
                },
            )))
            .child(small(self.format.about(), cx))
            .when(self.format == ExportAs::Pdf, |form| {
                let papers = Paper::ALL.map(|paper| (paper.label().into(), paper));
                let turned = [("Upright".into(), false), ("Sideways".into(), true)];
                let scales = PaperLook::SCALES.map(|scale| (format!("{scale}%").into(), scale));
                form.child(
                    line("Paper")
                        .child(select(
                            "export-paper",
                            &self.look.paper,
                            papers.into(),
                            cx,
                            |this: &mut Self, paper, _, cx| {
                                this.look.paper = paper;
                                cx.notify();
                            },
                        ))
                        .child(select(
                            "export-turned",
                            &self.look.is_landscape,
                            turned.into(),
                            cx,
                            |this: &mut Self, turned, _, cx| {
                                this.look.is_landscape = turned;
                                cx.notify();
                            },
                        )),
                )
                .child(line("Size").child(select(
                    "export-scale",
                    &self.look.scale,
                    scales.into(),
                    cx,
                    |this: &mut Self, scale, _, cx| {
                        this.look.scale = scale;
                        cx.notify();
                    },
                )))
            })
            .when_some(self.with_inside, |form, with_inside| {
                form.child(
                    line("").child(
                        Switch::new("export-inside")
                            .checked(with_inside)
                            .label("Also the pages inside")
                            .on_click(cx.listener(|this, on: &bool, _, cx| {
                                this.with_inside = Some(*on);
                                cx.notify();
                            })),
                    ),
                )
            })
    }

    fn result(done: &Exported, cx: &App) -> Div {
        let missing = what_is_missing(&done.lost, done.left_out);
        v_flex()
            .gap_2()
            .child(format!("Exported {}.", count(done.pages, "page")))
            .when(!missing.is_empty(), |result| {
                result
                    .child(small("What this format can't keep:", cx))
                    .child(
                        v_flex()
                            .id("what-is-lost")
                            .max_h(rems(14.))
                            .overflow_y_scroll()
                            .gap_0p5()
                            .children(missing.into_iter().map(|text| {
                                h_flex()
                                    .items_start()
                                    .gap_2()
                                    .text_sm()
                                    .child("•")
                                    .child(div().flex_1().child(text))
                            })),
                    )
            })
    }
}

impl Render for ExportForm {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let is_working = self.step.is_working();
        let buttons = h_flex().justify_end().gap_2();
        if let Step::Done(done) = &self.step {
            let path = done.path.clone();
            return v_flex().gap_4().child(Self::result(done, cx)).child(
                buttons.child(close_button("Done")).child(
                    Button::new("show-export")
                        .primary()
                        .label("Show in Folder")
                        .on_click(move |_, window, cx| {
                            cx.reveal_path(&path);
                            window.close_dialog(cx);
                        }),
                ),
            );
        }
        let why = match &self.step {
            Step::Failed(why) => Some(why.clone()),
            Step::Ready | Step::Working { .. } | Step::Done(_) => None,
        };
        v_flex()
            .gap_4()
            .child(self.options(cx))
            .children(why.map(|why| failure(why, cx)))
            .child(
                buttons.child(close_button("Cancel")).child(
                    Button::new("start-export")
                        .primary()
                        .label("Export…")
                        .loading(is_working)
                        .disabled(is_working)
                        .debug_selector(|| "start-export".into())
                        .on_click(cx.listener(|this, _, _, cx| this.choose_place(cx))),
                ),
            )
    }
}

/// Opens the window that exports notes. The page must be readable.
pub(crate) fn open_export(
    library: &Entity<Library>,
    scope: ExportScope,
    window: &mut Window,
    cx: &mut App,
) {
    let notes = library.read(cx);
    let (name, title) = match scope {
        ExportScope::Page { page, .. } => {
            let name = notes.title(page).unwrap_or_default();
            (name.to_string(), "Export Note")
        }
        ExportScope::Folder(folder) => {
            let name = notes.folder_name(folder).unwrap_or_default();
            (name, "Export Folder")
        }
        ExportScope::All => ("Tars notes".into(), "Export All Notes"),
    };
    let with_inside = match scope {
        ExportScope::Page { page, .. } => notes.has_pages_inside(page).then_some(true),
        ExportScope::Folder(_) | ExportScope::All => None,
    };
    let form = cx.new(|_| ExportForm {
        library: library.clone(),
        scope,
        name,
        format: ExportAs::Markdown,
        with_inside,
        look: PaperLook::default(),
        step: Step::Ready,
    });
    window.open_dialog(cx, move |dialog, _, _| {
        dialog
            .title(title)
            .w(gpui::px(460.))
            // The form has buttons of its own.
            .on_ok(|_, _, _| false)
            .child(form.clone())
    });
}

/// Shows a note as it looks on paper, with the print window of Windows.
pub(crate) fn print(library: &Entity<Library>, page: PageId, cx: &mut App) {
    let scope = ExportScope::Page {
        page,
        with_inside: false,
    };
    let title: SharedString = library.read(cx).title(page).unwrap_or_default().into();
    let made = library.update(cx, |library, cx| library.export(scope, ExportTo::Print, cx));
    let library = library.downgrade();
    cx.spawn(async move |cx| {
        let made = made.await;
        // An error here only means the app is closing.
        library
            .update(cx, |library, cx| match made {
                Ok(made) => {
                    let web_folder = library.web_folder();
                    // Opened later, as a window can't open while notes change.
                    cx.defer(move |cx| print_window::open(title, made.path, web_folder, cx));
                }
                Err(why) => cx.emit(LibraryEvent::Notice(why)),
            })
            .ok();
    })
    .detach();
}

// Import

struct ImportForm {
    library: Entity<Library>,
    into: Option<FolderId>,
    step: Step<ImportDone>,
}

impl ImportForm {
    fn choose(&mut self, kind: ImportKind, cx: &mut Context<Self>) {
        let paths = cx.prompt_for_paths(PathPromptOptions {
            files: kind != ImportKind::Folder,
            directories: kind == ImportKind::Folder,
            multiple: kind == ImportKind::Files,
            prompt: Some("Import".into()),
        });
        let task = cx.spawn(async move |this, cx| {
            // An error means that the dialog went away without an answer.
            let paths = paths.await.ok().and_then(Result::ok).flatten();
            // An error here means that the window was closed.
            this.update(cx, |this, cx| match paths {
                Some(paths) => this.start(kind, paths, cx),
                None => {
                    this.step = Step::Ready;
                    cx.notify();
                }
            })
            .ok();
        });
        self.step = Step::Working { _task: task };
        cx.notify();
    }

    fn start(&mut self, kind: ImportKind, paths: Vec<PathBuf>, cx: &mut Context<Self>) {
        let into = self.into;
        let work = self
            .library
            .update(cx, |library, cx| library.import(kind, paths, into, cx));
        let task = cx.spawn(async move |this, cx| {
            let done = work.await;
            // An error here means that the window was closed.
            this.update(cx, |this, cx| {
                this.step = match done {
                    Ok(done) => Step::Done(done),
                    Err(why) => Step::Failed(why),
                };
                cx.notify();
            })
            .ok();
        });
        self.step = Step::Working { _task: task };
        cx.notify();
    }

    fn choices(&self, cx: &mut Context<Self>) -> Div {
        let is_working = self.step.is_working();
        let choices = [
            (
                ImportKind::Files,
                "import-files",
                "Files…",
                "Markdown, HTML, text, Word (.docx) and CSV files. A CSV file becomes a database.",
            ),
            (
                ImportKind::Folder,
                "import-folder",
                "Folder…",
                "A folder with notes, such as an Obsidian vault. Folders inside it are kept.",
            ),
            (
                ImportKind::Zip,
                "import-zip",
                "ZIP File…",
                "An export from Notion or Tars, as Markdown and CSV or as HTML.",
            ),
        ];
        let rows = choices.map(|(kind, id, label, about)| {
            h_flex()
                .gap_3()
                .child(
                    div().flex_none().w(rems(6.5)).child(
                        Button::new(id)
                            .w_full()
                            .label(label)
                            .disabled(is_working)
                            .debug_selector(move || id.into())
                            .on_click(cx.listener(move |this, _, _, cx| this.choose(kind, cx))),
                    ),
                )
                .child(small(about, cx).flex_1().min_w_0().whitespace_normal())
        });
        v_flex().gap_3().children(rows)
    }

    fn result(done: &ImportDone, cx: &App) -> Div {
        let more = done.unread.len().saturating_sub(MOST_NAMES);
        v_flex()
            .gap_2()
            .child(format!("Imported {}.", count(done.pages, "page")))
            .when(!done.unread.is_empty(), |result| {
                result
                    .child(failure(
                        format!("Could not read {}:", count(done.unread.len(), "file")).into(),
                        cx,
                    ))
                    .children(
                        done.unread
                            .iter()
                            .take(MOST_NAMES)
                            .map(|name| div().text_sm().truncate().child(name.clone())),
                    )
                    .when(more > 0, |result| {
                        result.child(small(format!("and {more} more"), cx))
                    })
            })
            .when(done.unused > 0, |result| {
                let files = count(done.unused, "file");
                let text = format!("Left out {files} that no page shows.");
                result.child(small(text, cx))
            })
    }
}

impl Render for ImportForm {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (body, buttons): (AnyElement, _) = match &self.step {
            Step::Done(done) => {
                let open = done.first.map(|page| {
                    Button::new("open-imported")
                        .primary()
                        .label("Open")
                        .on_click(move |_, window, cx| {
                            window.close_dialog(cx);
                            main_window::go_to(page, window, cx);
                        })
                });
                (
                    Self::result(done, cx).into_any_element(),
                    h_flex().child(close_button("Done")).children(open),
                )
            }
            Step::Ready | Step::Working { .. } | Step::Failed(_) => {
                let state = match &self.step {
                    Step::Failed(why) => Some(failure(why.clone(), cx)),
                    Step::Working { .. } => Some(small("Reading…", cx)),
                    Step::Ready | Step::Done(_) => None,
                };
                let body = v_flex()
                    .gap_3()
                    .child(self.choices(cx))
                    .children(state)
                    .child(small("Nothing is sent over the internet.", cx));
                let close = close_button("Cancel").disabled(self.step.is_working());
                (body.into_any_element(), h_flex().child(close))
            }
        };
        v_flex()
            .gap_4()
            .child(body)
            .child(buttons.justify_end().gap_2())
    }
}

/// Opens the window that imports files into a folder, or into Notes.
pub(crate) fn open_import(
    library: &Entity<Library>,
    into: Option<FolderId>,
    window: &mut Window,
    cx: &mut App,
) {
    let form = cx.new(|_| ImportForm {
        library: library.clone(),
        into,
        step: Step::Ready,
    });
    window.open_dialog(cx, move |dialog, _, _| {
        dialog
            .title("Import Notes")
            .w(gpui::px(520.))
            // The form has buttons of its own.
            .on_ok(|_, _, _| false)
            .child(form.clone())
    });
}
