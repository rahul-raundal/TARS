//! Notes that are encrypted with a password.

use std::time::Duration;

use gpui::{Context, Task};
use tars_core::{Checklist, PageFacts, PageId};
use tars_store::{Result, StoreError, Vault};

use super::{Library, LibraryEvent};

impl Library {
    pub(crate) fn is_sealed(&self, page: PageId) -> bool {
        self.note(page).is_some_and(|note| note.sealed)
    }

    /// Whether a password was ever set.
    pub(crate) fn has_password(&self) -> bool {
        !self.vaults.is_empty()
    }

    /// Whether notes can be locked now without asking for the password.
    pub(crate) fn password_is_open(&self) -> bool {
        self.vaults.first().is_some_and(|vault| vault.is_open)
    }

    /// Whether any locked note can be read now.
    pub(crate) fn has_open_locks(&self) -> bool {
        self.vaults.iter().any(|vault| vault.is_open)
    }

    /// The hints of the passwords that are not open.
    pub(crate) fn password_hints(&self) -> Vec<String> {
        self.vaults
            .iter()
            .filter(|vault| !vault.is_open && !vault.hint.is_empty())
            .map(|vault| vault.hint.clone())
            .collect()
    }

    fn set_vaults(&mut self, vaults: Vec<Vault>, cx: &mut Context<Self>) {
        self.vaults = vaults;
        cx.notify();
    }

    /// Sets the password for notes that are locked from now on.
    pub(crate) fn add_password(
        &self,
        password: String,
        hint: String,
        cx: &Context<Self>,
    ) -> Task<Result<()>> {
        let password = zeroize::Zeroizing::new(password);
        let added = self.store.run(move |database| {
            database.add_password(&password, hint.trim())?;
            database.vaults()
        });
        cx.spawn(async move |this, cx| {
            let vaults = added.await?;
            // An error here only means the app is closing.
            this.update(cx, |this, cx| this.set_vaults(vaults, cx)).ok();
            Ok(())
        })
    }

    /// Opens every note with this password. Gives `false` if none has it.
    pub(crate) fn unlock(&self, password: String, cx: &Context<Self>) -> Task<Result<bool>> {
        let password = zeroize::Zeroizing::new(password);
        let opened = self.store.run(move |database| {
            let is_right = database.unlock(&password)?;
            Ok((is_right, database.vaults()?))
        });
        cx.spawn(async move |this, cx| {
            let (is_right, vaults) = opened.await?;
            // An error here only means the app is closing.
            this.update(cx, |this, cx| {
                this.set_vaults(vaults, cx);
                if is_right {
                    this.was_used(cx);
                    cx.emit(LibraryEvent::NotesUnlocked);
                }
            })
            .ok();
            Ok(is_right)
        })
    }

    pub(crate) fn change_password(
        &self,
        old: String,
        new: String,
        hint: String,
        cx: &Context<Self>,
    ) -> Task<Result<bool>> {
        let (old, new) = (zeroize::Zeroizing::new(old), zeroize::Zeroizing::new(new));
        let changed = self.store.run(move |database| {
            let is_right = database.change_password(&old, &new, hint.trim())?;
            Ok((is_right, database.vaults()?))
        });
        cx.spawn(async move |this, cx| {
            let (is_right, vaults) = changed.await?;
            // An error here only means the app is closing.
            this.update(cx, |this, cx| this.set_vaults(vaults, cx)).ok();
            Ok(is_right)
        })
    }

    /// Closes every locked note, in every window. What is being typed in them
    /// is saved first.
    pub(crate) fn lock_all(&mut self, cx: &mut Context<Self>) {
        if !self.has_open_locks() {
            return;
        }
        for vault in &mut self.vaults {
            vault.is_open = false;
        }
        cx.emit(LibraryEvent::NotesLocked);
        cx.notify();
        // After the windows heard of it and queued what they had to save.
        let library = cx.weak_entity();
        cx.defer(move |cx| {
            // An error here only means the app is closing.
            library
                .update(cx, |library, cx| {
                    library.write(cx, |database| {
                        database.lock_all();
                        Ok(())
                    });
                })
                .ok();
        });
    }

    /// Encrypts a note. The password must be open.
    pub(crate) fn lock_note(&self, page: PageId, cx: &mut Context<Self>) {
        cx.emit(LibraryEvent::SaveNow);
        cx.spawn(async move |this, cx| {
            // An error here only means the app is closing.
            let Ok(locked) = this.read_with(cx, |this, _| {
                this.store.run(move |database| {
                    database.lock_note(page)?;
                    database.vaults()
                })
            }) else {
                return;
            };
            let locked = locked.await;
            this.update(cx, |this, cx| match locked {
                Ok(vaults) => {
                    this.set_facts(page, PageFacts::default());
                    if let Some(note) = this.notes.get_mut(&page) {
                        note.sealed = true;
                        note.preview.clear();
                        note.checklist = Checklist::None;
                    }
                    this.set_vaults(vaults, cx);
                    this.was_used(cx);
                }
                Err(StoreError::CannotLock(why)) => {
                    let text = format!("This note can't be locked: {why}.");
                    cx.emit(LibraryEvent::Notice(text.into()));
                }
                Err(error) => Self::save_failed(&error, cx),
            })
            .ok();
        })
        .detach();
    }

    /// Makes a locked note an ordinary one. Its password must be open.
    pub(crate) fn unlock_note_for_good(&self, page: PageId, cx: &mut Context<Self>) {
        cx.emit(LibraryEvent::SaveNow);
        cx.spawn(async move |this, cx| {
            // An error here only means the app is closing.
            let Ok(unlocked) = this.read_with(cx, |this, _| {
                this.store.run(move |database| {
                    let facts = database.unlock_note_for_good(page)?;
                    let preview = tars_core::preview(&database.blocks(page)?);
                    Ok((facts, preview, database.vaults()?))
                })
            }) else {
                return;
            };
            let unlocked = unlocked.await;
            this.update(cx, |this, cx| match unlocked {
                Ok((facts, preview, vaults)) => {
                    if let Some(note) = this.notes.get_mut(&page) {
                        note.sealed = false;
                        note.preview = preview;
                    }
                    this.set_facts(page, facts);
                    this.set_vaults(vaults, cx);
                }
                Err(error) => Self::save_failed(&error, cx),
            })
            .ok();
        })
        .detach();
    }

    // Locking on its own

    /// Call for whatever the user does in a window.
    pub(crate) fn was_used(&mut self, cx: &Context<Self>) {
        self.used_at = Some(cx.background_executor().now());
    }

    /// Locks everything once nobody used Tars for as long as the settings say.
    pub(super) fn lock_if_idle(&mut self, cx: &mut Context<Self>) {
        let minutes = self.settings.lock_after_minutes;
        let limit = Duration::from_secs(u64::from(minutes) * 60);
        let now = cx.background_executor().now();
        let is_idle = self
            .used_at
            .is_none_or(|used| now.saturating_duration_since(used) >= limit);
        if minutes > 0 && is_idle {
            self.lock_all(cx);
        }
    }
}
