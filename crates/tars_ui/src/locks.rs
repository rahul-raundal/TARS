//! Asking for the password of locked notes.

use gpui::{
    App, Context, Entity, EventEmitter, SharedString, Subscription, Window, div, prelude::*, rems,
};
use gpui_component::{
    ActiveTheme as _, Icon, Sizable as _, WindowExt as _,
    button::{Button, ButtonVariants as _},
    h_flex,
    input::{Input, InputEvent, InputState},
    v_flex,
};
use gpui_kit_assets::IconName;
use tars_core::PageId;

use crate::library::Library;

pub(crate) const NO_WAY_BACK: &str = "Tars can't recover a forgotten password. Without it, your locked notes \
     stay locked for good. The text is encrypted. Pictures and files in it are hidden, but not \
     encrypted.";

/// What to do once the password is known.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Then {
    Nothing,
    Lock(PageId),
    UnlockForGood(PageId),
}

impl Then {
    fn run(self, library: &Entity<Library>, cx: &mut App) {
        library.update(cx, |library, cx| match self {
            Self::Nothing => {}
            Self::Lock(page) => library.lock_note(page, cx),
            Self::UnlockForGood(page) => library.unlock_note_for_good(page, cx),
        });
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Purpose {
    /// Sets the password for notes that are locked from now on.
    New(Then),
    Enter(Then),
    Change,
}

enum State {
    Ready,
    Busy,
    Refused(SharedString),
}

/// The password was right, or was set.
pub(crate) struct PasswordDone;

/// Asks for a password, or for a new one.
pub(crate) struct PasswordForm {
    library: Entity<Library>,
    purpose: Purpose,
    old: Entity<InputState>,
    password: Entity<InputState>,
    again: Entity<InputState>,
    hint: Entity<InputState>,
    state: State,
    /// Whether the user wants to know what to do without the password.
    forgot: bool,
    _subscriptions: Vec<Subscription>,
}

impl EventEmitter<PasswordDone> for PasswordForm {}

impl PasswordForm {
    /// Asks for the password of the open note.
    pub(crate) fn enter(
        library: Entity<Library>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        Self::new(library, Purpose::Enter(Then::Nothing), window, cx)
    }

    fn new(
        library: Entity<Library>,
        purpose: Purpose,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let input = |label: &'static str, masked, window: &mut Window, cx: &mut Context<Self>| {
            cx.new(|cx| {
                InputState::new(window, cx)
                    .placeholder(label)
                    .masked(masked)
            })
        };
        let old = input("Old password", true, window, cx);
        let password = input("Password", true, window, cx);
        let again = input("Password again", true, window, cx);
        let hint = input("Hint (recommended)", false, window, cx);
        let subscriptions = [&old, &password, &again, &hint]
            .into_iter()
            .map(|input| {
                cx.subscribe_in(input, window, |this, _, event, window, cx| match event {
                    InputEvent::PressEnter { .. } => this.submit(window, cx),
                    InputEvent::Change => {
                        if matches!(this.state, State::Refused(_)) {
                            this.state = State::Ready;
                            cx.notify();
                        }
                    }
                    InputEvent::Focus | InputEvent::Blur => {}
                })
            })
            .collect();
        let this = Self {
            library,
            purpose,
            old,
            password,
            again,
            hint,
            state: State::Ready,
            forgot: false,
            _subscriptions: subscriptions,
        };
        this.focus(window, cx);
        this
    }

    pub(crate) fn focus(&self, window: &mut Window, cx: &mut Context<Self>) {
        let first = match self.purpose {
            Purpose::Change => &self.old,
            Purpose::New(_) | Purpose::Enter(_) => &self.password,
        };
        first.update(cx, |input, cx| input.focus(window, cx));
    }

    fn refuse(&mut self, why: impl Into<SharedString>, cx: &mut Context<Self>) {
        self.state = State::Refused(why.into());
        cx.notify();
    }

    fn submit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if matches!(self.state, State::Busy) {
            return;
        }
        let text = |input: &Entity<InputState>| input.read(cx).value().to_string();
        let password = text(&self.password);
        let (old, again, hint) = (text(&self.old), text(&self.again), text(&self.hint));
        if password.is_empty() {
            return self.refuse("Type a password.", cx);
        }
        let is_new = match self.purpose {
            Purpose::New(_) | Purpose::Change => true,
            Purpose::Enter(_) => false,
        };
        if is_new && password != again {
            return self.refuse("The two passwords are not the same.", cx);
        }
        self.state = State::Busy;
        cx.notify();
        let library = self.library.clone();
        let purpose = self.purpose;
        let answer = library.update(cx, |library, cx| match purpose {
            Purpose::New(_) => {
                let added = library.add_password(password, hint, cx);
                cx.spawn(async move |_, _| added.await.map(|()| true))
            }
            Purpose::Enter(_) => library.unlock(password, cx),
            Purpose::Change => library.change_password(old, password, hint, cx),
        });
        cx.spawn_in(window, async move |this, cx| {
            let answer = answer.await;
            // An error here only means the form was closed.
            this.update_in(cx, |this, window, cx| match answer {
                Ok(true) => {
                    match purpose {
                        Purpose::New(then) | Purpose::Enter(then) => then.run(&this.library, cx),
                        Purpose::Change => {}
                    }
                    cx.emit(PasswordDone);
                }
                Ok(false) => {
                    let mut why = "This is not the password.".to_owned();
                    let hints = this.library.read(cx).password_hints();
                    if !hints.is_empty() {
                        why = format!("{why} Hint: {}", hints.join(" or "));
                    }
                    let input = match purpose {
                        Purpose::Change => &this.old,
                        Purpose::New(_) | Purpose::Enter(_) => &this.password,
                    };
                    input.update(cx, |input, cx| input.set_value("", window, cx));
                    this.focus(window, cx);
                    this.refuse(why, cx);
                }
                Err(error) => {
                    tracing::error!(
                        error = &error as &dyn std::error::Error,
                        "could not use a password"
                    );
                    this.refuse("Something went wrong. Nothing was changed.", cx);
                }
            })
            .ok();
        })
        .detach();
    }

    const fn button_label(&self) -> &'static str {
        match self.purpose {
            Purpose::New(Then::Lock(_)) => "Set Password and Lock",
            Purpose::New(Then::Nothing | Then::UnlockForGood(_)) => "Set Password",
            Purpose::Enter(Then::Nothing) => "Unlock",
            Purpose::Enter(Then::Lock(_)) => "Lock Note",
            Purpose::Enter(Then::UnlockForGood(_)) => "Remove Lock",
            Purpose::Change => "Change Password",
        }
    }
}

impl Render for PasswordForm {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.theme();
        let muted = theme.muted_foreground;
        let danger = theme.danger;
        let is_new = !matches!(self.purpose, Purpose::Enter(_));
        let is_busy = matches!(self.state, State::Busy);
        let field = |input: &Entity<InputState>, label: &'static str| {
            Input::new(input).aria_label(label).disabled(is_busy)
        };
        let problem = match &self.state {
            State::Refused(why) => Some(why.clone()),
            State::Ready | State::Busy => None,
        };
        v_flex()
            .w_full()
            .gap_2()
            .when(self.purpose == Purpose::Change, |form| {
                form.child(field(&self.old, "Old password"))
            })
            .child(field(&self.password, "Password").mask_toggle())
            .when(is_new, |form| {
                form.child(field(&self.again, "Password again"))
                    .child(field(&self.hint, "Hint"))
                    .child(div().text_sm().text_color(muted).child(NO_WAY_BACK))
            })
            .children(problem.map(|why| div().text_sm().text_color(danger).child(why)))
            .child(
                h_flex()
                    .justify_end()
                    .gap_2()
                    .when(!is_new, |row| {
                        row.child(
                            Button::new("forgot-password")
                                .ghost()
                                .small()
                                .label("Forgot it?")
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.forgot = !this.forgot;
                                    cx.notify();
                                })),
                        )
                        .child(div().flex_1())
                    })
                    .child(
                        Button::new("use-password")
                            .primary()
                            .small()
                            .loading(is_busy)
                            .label(self.button_label())
                            .debug_selector(|| "use-password".into())
                            .on_click(cx.listener(|this, _, window, cx| this.submit(window, cx))),
                    ),
            )
            .when(self.forgot, |form| {
                let library = self.library.clone();
                form.child(
                    v_flex()
                        .gap_2()
                        .text_sm()
                        .text_color(muted)
                        .child(NO_WAY_BACK)
                        .child(
                            "You can set another password for the notes that you lock from now on.",
                        )
                        .child(
                            h_flex().child(
                                Button::new("another-password")
                                    .small()
                                    .label("Set Another Password")
                                    .on_click(move |_, window, cx| {
                                        window.close_dialog(cx);
                                        ask(
                                            library.clone(),
                                            Purpose::New(Then::Nothing),
                                            window,
                                            cx,
                                        );
                                    }),
                            ),
                        ),
                )
            })
    }
}

fn ask(library: Entity<Library>, purpose: Purpose, window: &mut Window, cx: &mut App) {
    let form = cx.new(|cx| PasswordForm::new(library, purpose, window, cx));
    window
        .subscribe(&form, cx, |_, PasswordDone, window, cx| {
            window.close_dialog(cx);
        })
        .detach();
    let title = match purpose {
        Purpose::New(_) => "Password for Locked Notes",
        Purpose::Enter(_) => "Enter Your Password",
        Purpose::Change => "Change Password",
    };
    window.open_dialog(cx, move |dialog, _, _| {
        dialog
            .title(title)
            .w(gpui::px(400.))
            // Enter is for the form, which closes the dialog itself.
            .on_ok(|_, _, _| false)
            .child(form.clone())
    });
}

/// Locks a note, after asking for what is needed.
pub(crate) fn lock(library: &Entity<Library>, page: PageId, window: &mut Window, cx: &mut App) {
    let then = Then::Lock(page);
    if library.read(cx).password_is_open() {
        then.run(library, cx);
    } else if library.read(cx).has_password() {
        ask(library.clone(), Purpose::Enter(then), window, cx);
    } else {
        ask(library.clone(), Purpose::New(then), window, cx);
    }
}

/// Makes a locked note an ordinary one again. The password is asked for even if
/// the note is open, as someone else may be at the computer.
pub(crate) fn unlock_for_good(
    library: &Entity<Library>,
    page: PageId,
    window: &mut Window,
    cx: &mut App,
) {
    let purpose = Purpose::Enter(Then::UnlockForGood(page));
    ask(library.clone(), purpose, window, cx);
}

pub(crate) fn change_password(library: &Entity<Library>, window: &mut Window, cx: &mut App) {
    let purpose = if library.read(cx).has_password() {
        Purpose::Change
    } else {
        Purpose::New(Then::Nothing)
    };
    ask(library.clone(), purpose, window, cx);
}

/// What is shown in place of a locked note.
pub(crate) fn locked_note(
    title: SharedString,
    form: Entity<PasswordForm>,
    cx: &App,
) -> impl IntoElement {
    v_flex()
        .size_full()
        .items_center()
        .pt(rems(6.))
        .gap_3()
        .child(
            Icon::new(IconName::Lock)
                .size(rems(2.5))
                .text_color(cx.theme().muted_foreground),
        )
        .child(
            div()
                .px_6()
                .max_w_full()
                .truncate()
                .text_lg()
                .font_weight(gpui::FontWeight::SEMIBOLD)
                .child(title),
        )
        .child(
            div()
                .text_sm()
                .text_color(cx.theme().muted_foreground)
                .child("This note is locked."),
        )
        .child(div().w(rems(18.)).child(form))
}
