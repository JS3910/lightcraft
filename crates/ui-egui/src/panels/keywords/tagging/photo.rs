//! A photo in the grid while tagging is on: whether it has the keyword, and what a click on it does.

use lightcraft_catalog::PhotoId;
use lightcraft_catalog::keywords::{clean, one_line, same};
use serde_json::json;

use super::clicking;
use crate::LightcraftApp;
use crate::panels::detail::host::HostOutput;
use crate::thumb::Tagged;

/// Which photos of a thumbnail have the keyword being given: the photo itself, and for a closed stack all its photos the
/// view shows it with.
pub(in crate::panels) struct Target {
    keyword: String,
    have: Vec<u64>,
    lack: Vec<u64>,
}

impl Target {
    /// `None` while no click tags ([`clicking`]).
    pub(in crate::panels) fn of(app: &LightcraftApp, id: PhotoId) -> Option<Self> {
        let keyword = clicking(app)?.to_owned();
        let has = |id: &PhotoId| {
            let photo = app.session.catalog.photo(*id);
            photo.is_some_and(|p| p.meta.keywords.iter().any(|k| same(k, &keyword) || same(&clean(k), &keyword)))
        };
        let (have, lack): (Vec<_>, Vec<_>) = app.session.with_stacks(&[id]).into_iter().partition(has);
        let ids = |photos: Vec<PhotoId>| photos.iter().map(|p| p.0).collect();
        Some(Target { have: ids(have), lack: ids(lack), keyword })
    }

    /// The keyword's own name, without the levels above it.
    pub(super) fn name(&self) -> String {
        one_line(self.keyword.rsplit('|').next().unwrap_or(&self.keyword)).into_owned()
    }

    /// Whether a click takes the keyword off: only when no photo lacks it.
    pub(super) fn removes(&self) -> bool {
        self.lack.is_empty()
    }

    /// The photos a click changes.
    fn changes(&self) -> &[u64] {
        if self.removes() { &self.have } else { &self.lack }
    }

    /// How many photos a click changes, for a closed stack.
    pub(super) fn count(&self) -> Option<usize> {
        (self.have.len() + self.lack.len() > 1).then(|| self.changes().len())
    }

    /// The mark on the thumbnail: none on a photo without the keyword.
    pub(in crate::panels) fn mark(&self) -> Option<Tagged> {
        match (self.have.is_empty(), self.lack.is_empty()) {
            (true, _) => None,
            (false, true) => Some(Tagged::All),
            (false, false) => Some(Tagged::Some),
        }
    }

    /// What a screen reader says of the keyword after the photo's name.
    pub(in crate::panels) fn spoken(&self) -> String {
        let (name, have, total) = (self.name(), self.have.len(), self.have.len() + self.lack.len());
        if total > 1 {
            crate::i18n::tr_format!(", {n} of {total} have “{name}”", n = have, total = total, name = name)
        } else if have > 0 {
            crate::i18n::tr_format!(", has “{name}”", name = name)
        } else {
            crate::i18n::tr_format!(", doesn't have “{name}”", name = name)
        }
    }

    /// Acts on a click on the thumbnail `cell`, or Space or Enter on it: gives the keyword to the photos that lack it, or
    /// takes it off when all have it, as one undo step. The second press of a double-click does nothing, also when the
    /// first took its photo out of the view and another is in its place. A held key acts once.
    pub(in crate::panels) fn click(&self, app: &mut LightcraftApp, ctx: &egui::Context, cell: &HostOutput) {
        if !cell.clicked() || cell.double_clicked() {
            return;
        }
        if cell.by_key() {
            crate::shortcuts::use_up_held_keys(ctx);
        }
        let key = if self.removes() { "removeKeywords" } else { "addKeywords" };
        if let Err(e) = app.run("photo.setMeta", json!({"ids": self.changes(), key: [self.keyword]})) {
            app.toast_error(ctx, e);
        }
    }
}
