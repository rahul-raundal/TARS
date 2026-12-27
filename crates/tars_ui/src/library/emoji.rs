//! Pictures that the user made into emoji.

use std::{path::PathBuf, sync::Arc};

use gpui::{AppContext as _, Context, Task};
use tars_core::FileHash;
use tars_editor::{Failure, NewFile};
use tars_store::CustomEmoji;

use super::Library;

/// How many a menu offers.
const MOST_OFFERED: usize = 20;
const LONGEST_NAME: usize = 40;

/// The name that an emoji gets for what was typed, such as `party_parrot`.
fn emoji_name(typed: &str) -> String {
    let words = typed
        .split(|char: char| !(char.is_alphanumeric() || char == '-' || char == '_'))
        .filter(|word| !word.is_empty());
    let name = words.collect::<Vec<_>>().join("_").to_lowercase();
    name.chars().take(LONGEST_NAME).collect()
}

impl Library {
    pub(crate) fn emoji(&self) -> &[CustomEmoji] {
        &self.emoji
    }

    /// Emoji whose name fits, those that start with it first.
    pub(crate) fn emoji_like(&self, typed: &str) -> Vec<(Arc<str>, FileHash)> {
        let typed = emoji_name(typed);
        let mut found: Vec<_> = self
            .emoji
            .iter()
            .filter(|emoji| emoji.name.contains(&typed))
            .collect();
        found.sort_by_key(|emoji| !emoji.name.starts_with(&typed));
        found
            .into_iter()
            .take(MOST_OFFERED)
            .map(|emoji| (emoji.name.as_str().into(), emoji.hash.clone()))
            .collect()
    }

    /// Makes a picture into an emoji. Without a name, it gets that of the file.
    pub(crate) fn add_emoji(
        &self,
        typed: &str,
        path: PathBuf,
        cx: &mut Context<Self>,
    ) -> Task<Result<(), Failure>> {
        let from_file = path.file_stem().unwrap_or_default().to_string_lossy();
        let name = Some(emoji_name(typed)).filter(|name| !name.is_empty());
        let name = name.unwrap_or_else(|| emoji_name(&from_file));
        if name.is_empty() {
            return Task::ready(Err("Give the emoji a name first.".into()));
        }
        let picture = path.clone();
        let is_picture =
            cx.background_spawn(async move { tars_media::thumbnail(&picture, 16).is_ok() });
        cx.spawn(async move |this, cx| {
            if !is_picture.await {
                return Err("This is not a picture that Tars can show.".into());
            }
            let gone = |_| Failure::from("Tars is closing.");
            let added = this
                .update(cx, |this, cx| this.add_file(NewFile::Path(path), cx))
                .map_err(gone)?;
            let emoji = CustomEmoji {
                name,
                hash: added.await?.hash,
            };
            this.update(cx, |this, cx| {
                this.emoji.retain(|old| old.name != emoji.name);
                let at = this.emoji.partition_point(|old| old.name < emoji.name);
                this.emoji.insert(at, emoji.clone());
                this.write(cx, move |database| database.save_custom_emoji(&emoji));
                cx.notify();
            })
            .map_err(gone)
        })
    }

    /// Notes that have the emoji keep it.
    pub(crate) fn delete_emoji(&mut self, name: &str, cx: &mut Context<Self>) {
        self.emoji.retain(|emoji| emoji.name != name);
        let name = name.to_owned();
        self.write(cx, move |database| database.delete_custom_emoji(&name));
        cx.notify();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn emoji_names_are_one_simple_word() {
        assert_eq!(emoji_name(" Party  Parrot! "), "party_parrot");
        assert_eq!(emoji_name(":ok-hand:"), "ok-hand");
        assert!(!emoji_name("नमस्ते").is_empty());
        assert_eq!(emoji_name("…"), "");
        assert_eq!(emoji_name(&"a".repeat(99)).len(), LONGEST_NAME);
    }
}
