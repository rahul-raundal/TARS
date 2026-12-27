//! What happens on its own: reminders, repeating templates, automations and
//! locking notes when nobody is there.

use std::{collections::HashMap, mem, time::Duration};

use gpui::{App, Context, Entity, Task};
use jiff::civil::DateTime;
use tars_core::{PageId, PropertyId};
use tars_data::{Automation, Happened, Repeat, Step, When};
use tars_store::{Due, ScheduleRun};

use super::{
    Library,
    calendars::Refresh,
    databases::{NewRow, Template, clock},
};
use crate::{
    button_run::run_automation,
    dates,
    desktop::{self, Notice},
};

/// How often the time is looked at.
const TICK: Duration = Duration::from_secs(20);
/// Changes to a page in this time belong together.
const TOGETHER: Duration = Duration::from_secs(3);
/// Where the time up to which reminders were shown is kept.
const REMINDED: &str = "reminded_until";

/// What an automation has to do now.
struct Ready {
    name: String,
    row: Option<PageId>,
    steps: Vec<Step>,
}

/// A repeating template or automation whose time has come.
enum DueRun {
    Template { database: PageId, template: PageId },
    Automation { name: String, steps: Vec<Step> },
}

/// What happens by time and by itself in a [`Library`].
#[derive(Default)]
pub(super) struct Automatic {
    /// When each schedule ran last, by its database and its name there.
    runs: HashMap<(PageId, String), DateTime>,
    /// What happened to rows in the last few seconds.
    happened: HashMap<(PageId, PageId), Happened>,
    waiting: Option<Task<()>>,
    /// Whether an automation makes the changes now. They start no other one.
    is_running: bool,
}

impl Automatic {
    pub(super) fn new(runs: Vec<ScheduleRun>) -> Self {
        let runs = runs.into_iter();
        Self {
            runs: runs
                .map(|run| ((run.database, run.schedule), run.at))
                .collect(),
            ..Self::default()
        }
    }
}

/// Looks at the time again and again, for as long as the library is there.
pub(crate) fn start_clock(library: &Entity<Library>, cx: &App) {
    let library = library.downgrade();
    cx.spawn(async move |cx| {
        while let Some(library) = library.upgrade() {
            cx.update(|cx| tick(&library, dates::now_here(), cx)).await;
            drop(library);
            cx.background_executor().timer(TICK).await;
        }
    })
    .detach();
}

/// Does everything whose time has come.
pub(crate) fn tick(library: &Entity<Library>, now: DateTime, cx: &mut App) -> Task<()> {
    library.update(cx, |library, cx| {
        library.lock_if_idle(cx);
        library.read_pdfs(cx);
        library.refresh_calendars(Refresh::WhenDue, cx);
    });
    let reminded = remind(library, now, cx);
    let runs = library.update(cx, |library, cx| library.due_runs(now, cx));
    let library = library.clone();
    cx.spawn(async move |cx| {
        reminded.await;
        for run in runs {
            match run {
                DueRun::Template { database, template } => {
                    let read = library.update(cx, |library, cx| library.read_rows(&[database], cx));
                    read.await;
                    library.update(cx, |library, cx| {
                        let Some(view) = library
                            .schema(database)
                            .and_then(|schema| Some(schema.views.first()?.id))
                        else {
                            return;
                        };
                        let new = NewRow {
                            template: Template::Is(template),
                            ..NewRow::default()
                        };
                        library.add_row(database, view, new, cx);
                    });
                }
                DueRun::Automation { name, steps } => {
                    let done =
                        cx.update(|cx| run_automation(library.clone(), &name, None, steps, cx));
                    done.await;
                }
            }
        }
    })
}

/// Shows the reminders since the last time, also those from while Tars was
/// closed.
fn remind(library: &Entity<Library>, now: DateTime, cx: &mut App) -> Task<()> {
    let due = library.read(cx).store.run(move |database| {
        let last = database.setting::<DateTime>(REMINDED)?;
        // The first time, only what comes from now on.
        let due = database.due_reminders(last.unwrap_or(now), now)?;
        // The clock of the computer may have been set back.
        if last != Some(now) {
            database.save_setting(REMINDED, &now)?;
        }
        Ok(due)
    });
    let library = library.clone();
    cx.spawn(async move |cx| match due.await {
        Ok(due) => cx.update(|cx| {
            let notice = notice_of(&due, library.read(cx));
            if let Some(notice) = notice {
                desktop::notify(&library, notice, cx);
            }
        }),
        Err(error) => tracing::error!(
            error = &error as &dyn std::error::Error,
            "could not look for reminders"
        ),
    })
}

/// One notification for everything that is due, as Windows only shows the last
/// one.
fn notice_of(due: &[Due], library: &Library) -> Option<Notice> {
    let title = |due: &Due| library.title(due.page).unwrap_or_default().to_string();
    let mut pages: Vec<_> = due.iter().map(|due| due.page).collect();
    pages.dedup();
    let first = due.first()?;
    if let [page] = pages[..] {
        return Some(Notice {
            title: "Reminder".into(),
            text: title(first).into(),
            page: Some(page),
        });
    }
    let titles: Vec<_> = due.iter().map(title).collect();
    Some(Notice {
        title: format!("{} reminders", due.len()).into(),
        text: titles.join("\n").into(),
        page: Some(first.page),
    })
}

impl Library {
    /// Finds what must run now, and remembers that it did.
    fn due_runs(&mut self, now: DateTime, cx: &mut Context<Self>) -> Vec<DueRun> {
        let mut schedules: Vec<(PageId, String, Repeat, DueRun)> = Vec::new();
        for page in self.databases.keys().copied() {
            // A linked database only shows what its source does.
            if self.is_linked(page) || !self.note(page).is_some_and(|note| note.is_listed()) {
                continue;
            }
            let Some(schema) = self.schema(page) else {
                continue;
            };
            for one in &schema.repeats {
                if self.note(one.template).is_some_and(|note| note.is_listed()) {
                    let run = DueRun::Template {
                        database: page,
                        template: one.template,
                    };
                    let name = one.template.to_string();
                    schedules.push((page, name, one.repeat.clone(), run));
                }
            }
            for automation in schema.automations.iter().filter(|one| one.is_on) {
                if let When::Every(repeat) = &automation.when {
                    let run = DueRun::Automation {
                        name: automation.name.to_string(),
                        steps: automation.steps.clone(),
                    };
                    let name = automation.id.to_string();
                    schedules.push((page, name, repeat.clone(), run));
                }
            }
        }
        let mut due = Vec::new();
        for (database, schedule, repeat, run) in schedules {
            let key = (database, schedule.clone());
            let last = self.automatic.runs.get(&key).copied();
            let at = match last {
                // A new one starts to count now.
                None => now,
                Some(last) => match repeat.last_between(last, now) {
                    Some(at) => {
                        due.push(run);
                        at
                    }
                    None => continue,
                },
            };
            self.automatic.runs.insert(key, at);
            let run = ScheduleRun {
                database,
                schedule,
                at,
            };
            self.write(cx, move |database| database.save_schedule_run(&run));
        }
        due
    }

    pub(crate) fn set_automatic(&mut self, is_running: bool) {
        self.automatic.is_running = is_running;
    }

    /// Notes that a row was added or edited, for the automations.
    pub(super) fn row_changed(
        &mut self,
        row: PageId,
        added: bool,
        edited: Option<PropertyId>,
        cx: &Context<Self>,
    ) {
        if self.automatic.is_running {
            return;
        }
        let Some(note) = self.note(row).filter(|note| !note.is_template) else {
            return;
        };
        let Some(database) = note.parent.filter(|parent| self.is_database(*parent)) else {
            return;
        };
        let waits = |automation: &Automation| {
            automation.is_on && matches!(automation.when, When::Page { .. })
        };
        let schema = self.schema(database);
        if !schema.is_some_and(|schema| schema.automations.iter().any(waits)) {
            return;
        }
        let happened = self.automatic.happened.entry((database, row)).or_default();
        happened.added |= added;
        happened.edited.extend(edited);
        if self.automatic.waiting.is_some() {
            return;
        }
        self.automatic.waiting = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(TOGETHER).await;
            // An error here only means the app is closing.
            let Ok((ready, library)) = this.update(cx, |this, cx| {
                this.automatic.waiting = None;
                (this.ready_automations(), cx.entity())
            }) else {
                return;
            };
            cx.update(|cx| {
                cx.spawn(async move |cx| {
                    for one in ready {
                        let run = cx.update(|cx| {
                            run_automation(library.clone(), &one.name, one.row, one.steps, cx)
                        });
                        run.await;
                    }
                })
                .detach();
            });
        }));
    }

    fn ready_automations(&mut self) -> Vec<Ready> {
        let clock = clock();
        let mut ready = Vec::new();
        for ((database, page), happened) in mem::take(&mut self.automatic.happened) {
            let (Some(schema), Some(row)) = (self.schema(database), self.row(page)) else {
                continue;
            };
            if !self.note(page).is_some_and(|note| note.is_listed()) {
                continue;
            }
            for automation in &schema.automations {
                let fits = |automation: &Automation| {
                    let fitting = automation.filter.fitting(schema, &clock, vec![&row]);
                    !fitting.is_empty()
                };
                if automation.follows(&happened) && fits(automation) {
                    ready.push(Ready {
                        name: automation.name.to_string(),
                        row: Some(page),
                        steps: automation.steps.clone(),
                    });
                }
            }
        }
        ready
    }
}
