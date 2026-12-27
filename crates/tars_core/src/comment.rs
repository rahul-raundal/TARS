//! Comments on pages, blocks and text, as notes to oneself.

use std::sync::Arc;

use jiff::Timestamp;
use serde::{Deserialize, Serialize};

use crate::{BlockId, CommentId, now};

/// The comments of a page, oldest first.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Comments {
    #[serde(default)]
    pub threads: Vec<Thread>,
}

/// A comment with its replies.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Thread {
    /// The text it is about has this ID in its style.
    pub id: CommentId,
    pub about: About,
    /// The first is the comment and the others are replies. Empty if there are
    /// only reactions.
    #[serde(default)]
    pub comments: Vec<Comment>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub reactions: Vec<Arc<str>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub resolved_at: Option<Timestamp>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum About {
    Page,
    Block(BlockId),
    /// What the text was, in case it is deleted.
    Text {
        quote: Arc<str>,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Comment {
    pub id: CommentId,
    pub text: Arc<str>,
    pub created_at: Timestamp,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub edited_at: Option<Timestamp>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub reactions: Vec<Arc<str>>,
}

impl Comment {
    pub fn new(text: &str) -> Self {
        Self {
            id: CommentId::new(),
            text: text.trim().into(),
            created_at: now(),
            edited_at: None,
            reactions: Vec::new(),
        }
    }
}

impl Thread {
    pub fn new(about: About) -> Self {
        Self {
            id: CommentId::new(),
            about,
            comments: Vec::new(),
            reactions: Vec::new(),
            resolved_at: None,
        }
    }

    pub const fn is_open(&self) -> bool {
        self.resolved_at.is_none()
    }
}

/// Adds a reaction, or removes it if it is there.
pub fn toggle_reaction(reactions: &mut Vec<Arc<str>>, emoji: &str) {
    match reactions.iter().position(|one| **one == *emoji) {
        Some(at) => _ = reactions.remove(at),
        None => reactions.push(emoji.into()),
    }
}

impl Comments {
    pub const fn is_empty(&self) -> bool {
        self.threads.is_empty()
    }

    pub fn thread(&self, id: CommentId) -> Option<&Thread> {
        self.threads.iter().find(|thread| thread.id == id)
    }

    pub fn thread_mut(&mut self, id: CommentId) -> Option<&mut Thread> {
        self.threads.iter_mut().find(|thread| thread.id == id)
    }

    /// Removes a comment. Its thread goes with the first one, unless it still
    /// has reactions.
    pub fn delete(&mut self, thread: CommentId, comment: CommentId) {
        let Some(found) = self.thread_mut(thread) else {
            return;
        };
        if found.comments.first().is_some_and(|one| one.id == comment) {
            found.comments.clear();
        } else {
            found.comments.retain(|one| one.id != comment);
        }
        self.remove_empty();
    }

    pub fn remove_empty(&mut self) {
        self.threads
            .retain(|thread| !thread.comments.is_empty() || !thread.reactions.is_empty());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn replies_go_with_the_comment_they_answer() {
        let mut thread = Thread::new(About::Page);
        thread.comments = vec![Comment::new(" one "), Comment::new("two")];
        assert_eq!(&*thread.comments[0].text, "one");
        let (id, first, reply) = (thread.id, thread.comments[0].id, thread.comments[1].id);
        let mut comments = Comments {
            threads: vec![thread],
        };
        comments.delete(id, reply);
        assert_eq!(comments.threads[0].comments.len(), 1);
        toggle_reaction(&mut comments.thread_mut(id).unwrap().reactions, "👍");
        comments.delete(id, first);
        assert!(comments.thread(id).unwrap().comments.is_empty());
        toggle_reaction(&mut comments.thread_mut(id).unwrap().reactions, "👍");
        comments.remove_empty();
        assert!(comments.is_empty());
    }
}
