//! Delete and Backspace while a control of the panel has the focus.

use serde_json::json;

use super::{SETTLE, all_have, ask, give, has, keywords_of, none_has, sixteen, two_selected};
use crate::headless::Headless;

/// The control with the keyboard focus, by the first name it is registered under that starts with `widget`.
fn focused(h: &Headless, widget: &str) -> Option<String> {
    let stop = craft::ui::runtime::focus::focused_rec(&h.view.ctx)?.stop.id;
    h.app.widget_hits.iter().find(|(name, hit)| hit.id == stop && name.starts_with(widget)).map(|(name, _)| name.clone())
}

fn key(h: &mut Headless, name: &str) {
    ask(h, "ui.key", json!({"key": name}));
}

/// Tab, from the Add keyword field on, until a control whose name starts with `widget` has the focus.
fn tab_to(h: &mut Headless, widget: &str) -> String {
    ask(h, "ui.clickWidget", json!({"id": "field:keyword"}));
    for _ in 0..120 {
        key(h, "Tab");
        if let Some(name) = focused(h, widget) {
            return name;
        }
    }
    panic!("Tab does not reach {widget}");
}

/// Whether the photos `ids` are in Recently Deleted.
fn deleted(h: &Headless, ids: &[u64]) -> bool {
    ids.iter().all(|id| h.app.session.catalog.photo(lightcraft_catalog::PhotoId(*id)).unwrap().deleted)
}

/// None of the photos `ids` went, and nothing asks to delete one.
fn photos_are_safe(h: &Headless, ids: &[u64]) -> bool {
    h.app.ui.dialog.is_none() && ids.iter().all(|id| !deleted(h, &[*id]))
}

/// [`two_selected`] with three keywords on both, and no question before a photo is deleted.
fn three_keywords() -> (Headless, Vec<u64>) {
    let (mut h, ids) = two_selected();
    give(&mut h, &ids, &["dusk", "Harbour", "waves"].map(String::from));
    h.app.ui.settings.confirm_delete = false;
    (h, ids)
}

// Given the focus on a keyword of two selected photos,
// when Delete or Backspace is pressed again and again,
// then each press takes one keyword off both, as one undo step, and the focus goes to the next keyword, at the end to
// the one before, and with none left to the Add keyword field. No photo is deleted.
#[test]
fn delete_takes_the_focused_keyword_off_and_goes_on_to_the_next() {
    for grouped in [false, true] {
        let (mut h, ids) = three_keywords();
        if grouped {
            h.app.ui.settings.keyword_chips = crate::state::KeywordChips::Grouped;
            h.settle(SETTLE);
        }
        tab_to(&mut h, "keywordChipRemove:Harbour");
        let undo = h.app.session.undo.len();
        key(&mut h, "Delete");
        assert!(none_has(&h, &ids, "Harbour") && all_have(&h, &ids, "dusk") && all_have(&h, &ids, "waves"));
        assert_eq!(h.app.session.undo.len(), undo + 1);
        assert_eq!(focused(&h, "keywordChip").as_deref(), Some("keywordChipRemove:waves"), "the next one");
        key(&mut h, "delete"); // (Backspace)
        assert!(none_has(&h, &ids, "waves"));
        assert_eq!(focused(&h, "keywordChip").as_deref(), Some("keywordChipRemove:dusk"), "the one before, at the end");
        key(&mut h, "Delete");
        assert!(ids.iter().all(|id| keywords_of(&h, *id).is_empty()));
        assert!(crate::panels::keywords::field_focused(&h.view.ctx), "no keyword is left: {:?}", focused(&h, ""));
        key(&mut h, "Delete");
        assert!(photos_are_safe(&h, &ids));
        for _ in 0..3 {
            ask(&mut h, "engine.execute", json!({"command": "edit.undo", "params": {}}));
        }
        assert!(["dusk", "Harbour", "waves"].iter().all(|k| all_have(&h, &ids, k)));
    }
}

// The name is as much the keyword as its × is, and Return on the × moves the focus on too: the Delete after it is not
// the photo's.
#[test]
fn the_focus_goes_on_from_a_keywords_name_and_after_return_on_its_cross() {
    let (mut h, ids) = three_keywords();
    tab_to(&mut h, "keywordChip:dusk");
    key(&mut h, "Delete");
    assert!(none_has(&h, &ids, "dusk"));
    assert_eq!(focused(&h, "keywordChip").as_deref(), Some("keywordChip:Harbour"));
    tab_to(&mut h, "keywordChipRemove:Harbour");
    key(&mut h, "Enter");
    assert!(none_has(&h, &ids, "Harbour"));
    assert_eq!(focused(&h, "keywordChip").as_deref(), Some("keywordChipRemove:waves"));
    key(&mut h, "Delete");
    assert!(none_has(&h, &ids, "waves"));
    assert!(photos_are_safe(&h, &ids));
}

// Given the focus on any other control of the panel,
// when Delete or Backspace is pressed,
// then nothing happens, to the keywords or to the photo.
#[test]
fn delete_does_nothing_on_the_panels_other_controls() {
    let (mut h, ids) = three_keywords();
    for control in ["kwSet:", "kwSuggest:", "keywordRow:", "keywordCheck:", "keywordView:"] {
        let name = tab_to(&mut h, control);
        let (undo, listed) = (h.app.session.undo.len(), h.app.session.catalog.keywords().len());
        for press in ["Delete", "delete"] {
            key(&mut h, press);
            assert!(photos_are_safe(&h, &ids), "{press} on {name}");
            assert_eq!((h.app.session.undo.len(), h.app.session.catalog.keywords().len()), (undo, listed), "{press} on {name}");
            assert_eq!(focused(&h, control), Some(name.clone()), "{press} leaves the focus");
        }
    }
    assert!(["dusk", "Harbour", "waves"].iter().all(|k| all_have(&h, &ids, k)));
}

// A held Delete takes one keyword off, not all of them one by one.
#[test]
fn a_held_delete_takes_one_keyword_off() {
    let (mut h, ids) = three_keywords();
    tab_to(&mut h, "keywordChipRemove:dusk");
    for repeat in [false, true, true, true] {
        h.events.push(egui::Event::Key { key: egui::Key::Delete, physical_key: None, pressed: true, repeat, modifiers: egui::Modifiers::NONE });
        h.step();
    }
    h.settle(SETTLE);
    assert!(none_has(&h, &ids, "dusk") && all_have(&h, &ids, "Harbour") && all_have(&h, &ids, "waves"));
    assert!(photos_are_safe(&h, &ids));
}

// The key the user gave Delete Photo does in the panel what Delete does.
#[test]
fn the_users_own_delete_key_takes_the_focused_keyword_off() {
    let (mut h, ids) = three_keywords();
    crate::shortcuts::assign(&mut h.app.ui.settings.keymap, "photo.delete", Some("Shift+F9")).unwrap();
    tab_to(&mut h, "keywordChipRemove:dusk");
    ask(&mut h, "ui.key", json!({"key": "F9", "shift": true}));
    assert!(none_has(&h, &ids, "dusk"));
    tab_to(&mut h, "kwSuggest:");
    ask(&mut h, "ui.key", json!({"key": "F9", "shift": true}));
    assert!(photos_are_safe(&h, &ids));
}

// Given a list so long that it is shortened, with the focus on the last keyword shown,
// when Delete takes it off,
// then the focus is on a keyword that is shown.
#[test]
fn the_focus_stays_among_the_keywords_a_long_list_shows() {
    let (mut h, ids) = three_keywords();
    give(&mut h, &ids, &sixteen());
    let last = h.app.widgets.iter().filter_map(|(w, _)| w.strip_prefix("keywordChipRemove:")).next_back().map(str::to_string).expect("a keyword");
    assert!(has(&h, "keywordChipsMore"));
    tab_to(&mut h, &format!("keywordChipRemove:{last}"));
    key(&mut h, "Delete");
    assert!(none_has(&h, &ids, &last));
    let on = focused(&h, "keywordChip").unwrap_or_default();
    assert!(on.starts_with("keywordChipRemove:") && has(&h, &on), "{on}");
    assert!(photos_are_safe(&h, &ids));
}

// Once Esc lets go of the control, or the panel is closed under it, Delete is the photo's again.
#[test]
fn without_the_focus_in_the_panel_delete_is_the_photos() {
    for leave in ["Escape", "close"] {
        let (mut h, ids) = three_keywords();
        tab_to(&mut h, "keywordChipRemove:dusk");
        if leave == "close" {
            ask(&mut h, "ui.set", json!({"view": "photoGrid", "right": "none"}));
            h.app.ui.settings.confirm_delete = false;
        } else {
            key(&mut h, leave);
        }
        key(&mut h, "Delete");
        assert!(all_have(&h, &ids, "dusk"), "{leave}");
        assert!(h.step_until(SETTLE, |h| deleted(h, &ids)), "{leave}: both selected photos are deleted");
    }
}
