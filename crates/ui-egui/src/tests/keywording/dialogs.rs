//! What the keyword dialogs cost while they are open.

use serde_json::json;

use super::{T, ask, two_selected};

/// Rename Keyword's "used by n photos" scans the library once per change to it, not every frame the dialog is open;
/// Create Smart Album's live count is made on a worker, once for its rules, and never on a frame.
#[test]
fn open_dialogs_count_once_per_library_change() {
    let (mut h, ids) = two_selected();
    h.app.ui.dialog = Some(crate::state::Dialog::RenameKeyword { from: "beach".into(), to: "beach".into() });
    let before = h.app.caches.dialog_count_scans;
    for _ in 0..10 {
        h.step();
    }
    assert_eq!(h.app.caches.dialog_count_scans, before + 1, "unchanged frames reuse the count");
    ask(&mut h, "engine.execute", json!({"command": "photo.setMeta", "params": {"ids": [ids[1]], "keywords": ["sea"]}}));
    h.step();
    assert_eq!(h.app.caches.dialog_count_scans, before + 2, "a library change counts again");
    h.app.ui.dialog = Some(crate::state::Dialog::NewSmartAlbum { name: "Beach".into(), parent: None });
    for _ in 0..10 {
        h.step();
    }
    assert!(h.step_until(T, |h| h.app.caches.new_smart_album_count.last().is_some()), "the worker's count arrives");
    for _ in 0..10 {
        h.step();
    }
    assert_eq!(h.app.caches.new_smart_album_count.jobs, 1, "counted once for its rules, on a worker");
    assert_eq!(h.app.caches.new_smart_album_count.ui_thread_scans, 0);
    assert_eq!(h.app.caches.dialog_count_scans, before + 2, "no frame counted the photos");
}
