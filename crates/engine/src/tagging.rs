//! Tag Photos by Clicking: the keyword the interface is giving to photos, kept right while keywords are renamed, moved
//! and deleted. Not persisted.

use lightcraft_catalog::keywords::{SEP, clean, same};
use lightcraft_catalog::{Catalog, Meta, Op};
use serde_json::Value;

use crate::{Result, Session};

/// The undo step of Purge Unused Keywords.
pub(crate) const PURGE: &str = "Purge Unused Keywords";

/// The levels of `keyword` the library has, from the top, and what comes after them (`|dusk`), which a keyword still to
/// be made by its first photo has. `None` when the library has none of it.
fn known_part<'a>(catalog: &Catalog, keyword: &'a str) -> Option<(&'a str, &'a str)> {
    let ends = keyword.match_indices(SEP).map(|(at, _)| at).chain(std::iter::once(keyword.len()));
    let known = ends.filter_map(|at| keyword.split_at_checked(at)).take_while(|(levels, _)| catalog.has_keyword(levels));
    known.last()
}

#[derive(Debug, Default)]
pub(crate) struct Tagging {
    keyword: Option<String>,
    /// The names the keyword has had since tagging started, for undo and redo of a rename.
    names: Vec<String>,
    /// Every keyword given since the library opened, by each name it had, to know the undo steps of clicks by.
    given: Vec<String>,
}

impl Tagging {
    /// After a keyword command: `follow` says what the keyword is called now, `None` when it was deleted.
    pub(crate) fn follow(&mut self, follow: impl Fn(&str) -> Option<String>) {
        let Some(was) = self.keyword.take() else { return };
        self.keyword = follow(&was);
        if self.keyword.as_ref() != Some(&was) {
            self.names.push(was);
        }
        self.note_given();
    }

    fn note_given(&mut self) {
        if let Some(k) = self.keyword.as_ref().filter(|k| !self.given.contains(k)) {
            self.given.push(k.clone());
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
        self.tagging.keyword = keyword;
        self.tagging.names.clear();
        self.tagging.note_given();
    }

    /// Whether `op`, a step about to be undone or redone, can be a click of Tag Photos by Clicking: tagging is on, and all
    /// the step does is put one keyword on photos or take it off, the one being given or one given before. Such a step
    /// leaves the selection as it is, as the click did.
    pub(crate) fn tagged_by_click(&self, op: &Op) -> bool {
        if self.tagging().is_none() {
            return false;
        }
        let ops = match op {
            Op::Batch { ops } => ops.as_slice(),
            op => std::slice::from_ref(op),
        };
        let mut changed = Vec::new();
        for op in ops {
            let Op::SetMeta { id, meta } = op else { return false };
            let Some(now) = self.catalog.photo(*id).map(|p| &p.meta) else { return false };
            if **meta != (Meta { keywords: meta.keywords.clone(), ..now.clone() }) {
                return false;
            }
            changed.extend(now.keywords.iter().filter(|k| !meta.keywords.contains(k)).map(|k| clean(k)));
            changed.extend(meta.keywords.iter().filter(|k| !now.keywords.contains(k)).map(|k| clean(k)));
        }
        !changed.is_empty() && self.tagging.given.iter().any(|given| changed.iter().all(|k| same(k, given)))
    }

    /// Runs [`PURGE`] (`step`), which ends tagging when it takes the keyword being given out of the library. One the
    /// library doesn't have yet stays.
    pub(crate) fn purging_tagging(&mut self, step: impl FnOnce(&mut Session) -> Result<Value>) -> Result<Value> {
        let has = |s: &Session| s.tagging().is_some_and(|k| s.catalog.has_keyword(k));
        let had = has(self);
        let purged = step(self)?;
        if had && !has(self) {
            self.set_tagging(None);
        }
        Ok(purged)
    }

    /// Runs an undo or a redo (`step`, which answers with the step's label). The keyword being given follows a rename
    /// taken back or done again, its own or that of a keyword it is inside, and a deletion done again ends tagging. A
    /// step that only takes the keyword off the last photo that has it leaves tagging as it is.
    pub(crate) fn following_tagging(&mut self, step: impl FnOnce(&mut Session) -> Result<String>) -> Result<String> {
        let had = self.tagging().and_then(|k| known_part(&self.catalog, k)).map(|(known, new)| (known.to_owned(), new.to_lowercase()));
        let label = step(self)?;
        if let Some((_, new)) = had.filter(|(known, _)| !self.catalog.has_keyword(known))
            && let Some(k) = self.tagging.keyword.clone()
        {
            // the name it had while the library had the levels it has now; what the library lacks of it is in both
            let back = |n: &&String| n.to_lowercase().strip_suffix(&new).is_some_and(|levels| self.catalog.has_keyword(levels));
            if let Some(name) = self.tagging.names.iter().rev().find(back).cloned() {
                self.tagging.names.push(k);
                self.tagging.keyword = Some(name);
            } else if (label.starts_with("Delete ") && (label.ends_with(" Keyword") || label.ends_with(" Keywords")))
                || (new.is_empty() && label == PURGE)
            {
                self.set_tagging(None);
            }
        }
        Ok(label)
    }
}
