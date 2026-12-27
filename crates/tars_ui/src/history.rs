use tars_core::PageId;

const LONGEST: usize = 100;

/// The pages that were open in a window, for going back and forward.
#[derive(Debug, Clone, Default)]
pub(crate) struct History {
    pages: Vec<PageId>,
    /// Which one is open.
    at: usize,
}

impl History {
    /// Call when a page opens. Going back and then somewhere else forgets the
    /// pages that were ahead.
    pub(crate) fn visit(&mut self, page: PageId) {
        if self.pages.get(self.at) == Some(&page) {
            return;
        }
        self.pages.truncate(self.at + 1);
        self.pages.push(page);
        if self.pages.len() > LONGEST {
            self.pages.remove(0);
        }
        self.at = self.pages.len() - 1;
    }

    fn next(&self, forward: bool, exists: impl Fn(PageId) -> bool) -> Option<usize> {
        let open = self.pages.get(self.at)?;
        let fits = |index: &usize| self.pages[*index] != *open && exists(self.pages[*index]);
        if forward {
            (self.at + 1..self.pages.len()).find(fits)
        } else {
            (0..self.at).rev().find(fits)
        }
    }

    pub(crate) fn can_go(&self, forward: bool, exists: impl Fn(PageId) -> bool) -> bool {
        self.next(forward, exists).is_some()
    }

    /// Moves one page and returns it. Pages that are gone are skipped.
    pub(crate) fn go(&mut self, forward: bool, exists: impl Fn(PageId) -> bool) -> Option<PageId> {
        self.at = self.next(forward, exists)?;
        self.pages.get(self.at).copied()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn going_back_and_elsewhere_forgets_what_was_ahead() {
        let pages: Vec<_> = (0..4).map(|_| PageId::new()).collect();
        let mut history = History::default();
        for page in &pages[..3] {
            history.visit(*page);
            history.visit(*page);
        }
        assert_eq!(history.go(true, |_| true), None);
        assert_eq!(history.go(false, |_| true), Some(pages[1]));
        assert_eq!(history.go(true, |_| true), Some(pages[2]));
        // A page that is gone is skipped.
        assert_eq!(history.go(false, |page| page != pages[1]), Some(pages[0]));
        history.visit(pages[3]);
        assert!(!history.can_go(true, |_| true));
        assert_eq!(history.go(false, |_| true), Some(pages[0]));
    }
}
