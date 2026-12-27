//! Where and how the last import brought its files in, offered again by the next review.

use serde::{Deserialize, Serialize};

use super::ImportDialog;

/// The review's transfer choices as the last import used them, kept in the UI state between sessions.
/// Choices about one batch of photos (album, preset, keywords, batch edits, backup, DNG) are not among them.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct LastImport {
    pub copy: bool,
    pub move_files: bool,
    pub destination: String,
    pub organize: String,
    pub folder_template: String,
    pub rename: String,
}

impl LastImport {
    /// Open the review `d` with these choices. A camera or card keeps the transfer the scan gave it, whatever the last
    /// import did: a card is copied from, a camera's staged files are moved out of the staging folder.
    /// Copying into the library needs one on disk (`library_on_disk`): without it the review adds in place.
    pub(super) fn offer(&self, d: &mut ImportDialog, library_on_disk: bool) {
        d.destination.clone_from(&self.destination);
        d.organize.clone_from(&self.organize);
        d.folder_template.clone_from(&self.folder_template);
        d.rename.clone_from(&self.rename);
        if !d.from_device {
            let copy = self.copy && (library_on_disk || !self.destination.trim().is_empty());
            d.set_transfer(copy, self.move_files);
        }
    }

    /// Take over what the import `d` started with. Adding in place uses no folder or name, so those stay as they
    /// were; importing from a camera or card doesn't change how the next folder comes in.
    pub(super) fn note(&mut self, d: &ImportDialog) {
        if !d.from_device {
            self.copy = d.copy;
            self.move_files = d.copy && d.move_files;
        }
        if d.copy {
            self.destination = d.destination.trim().to_string();
            self.organize.clone_from(&d.organize);
            self.folder_template.clone_from(&d.folder_template);
            self.rename = d.rename.trim().to_string();
        }
    }
}
