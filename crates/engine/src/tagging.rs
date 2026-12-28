//! Tag Photos by Clicking: the keyword the interface is giving to photos, kept right while keywords are renamed, moved
//! and deleted. Not persisted.

use crate::{Result, Session};

#[derive(Debug, Default)]
pub(crate) struct Tagging {
    keyword: Option<String>,
    /// The names the keyword has had since tagging started, for undo and redo of a rename.
    names: Vec<String>,
}

impl Tagging {
    /// After a keyword command: `follow` says what the keyword is called now, `None` when it was deleted.
    pub(crate) fn follow(&mut self, follow: impl Fn(&str) -> Option<String>) {
        let Some(was) = self.keyword.take() else { return };
        self.keyword = follow(&was);
        if self.keyword.as_ref() != Some(&was) {
            self.names.push(was);
        }
    }
}

impl Session {
    /// The keyword being given to photos, by its whole path.
    pub fn tagging(&self) -> Option<&str> {
        self.tagging.keyword.as_deref()
    }

    /// Starts giving `keyword` to photos, or stops with `None`.
    pub fn set_tagging(&mut self, keyword: Option<String>) {
        self.tagging = Tagging { keyword, names: Vec::new() };
    }

    /// Runs an undo or a redo (`step`, which answers with the step's label). The keyword being given follows a rename
    /// taken back or done again, and a deletion done again ends tagging. A step that only takes the keyword off the last
    /// photo that has it leaves tagging as it is.
    pub(crate) fn following_tagging(&mut self, step: impl FnOnce(&mut Session) -> Result<String>) -> Result<String> {
        let known = self.tagging().is_some_and(|k| self.catalog.has_keyword(k));
        let label = step(self)?;
        if let Some(k) = self.tagging.keyword.clone().filter(|k| known && !self.catalog.has_keyword(k)) {
            if let Some(name) = self.tagging.names.iter().rev().find(|n| self.catalog.has_keyword(n)).cloned() {
                self.tagging.names.push(k);
                self.tagging.keyword = Some(name);
            } else if label.starts_with("Delete ") && (label.ends_with(" Keyword") || label.ends_with(" Keywords")) {
                self.set_tagging(None);
            }
        }
        Ok(label)
    }
}
