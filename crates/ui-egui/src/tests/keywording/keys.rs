//! Delete and Backspace while a control of the panel has the focus.

use serde_json::json;

use super::{SETTLE, T, all_have, ask, choose_a_set, give, has, keywords_of, none_has, rect, sixteen, two_selected};
use crate::headless::Headless;

/// The control with the keyboard focus, by the first name it is registered under that starts with `widget`.
pub(super) fn focused(h: &Headless, widget: &str) -> Option<String> {
    let stop = craft::ui::runtime::focus::focused_rec(&h.view.ctx)?.stop.id;
    h.app.widget_hits.iter().find(|(name, hit)| hit.id == stop && name.starts_with(widget)).map(|(name, _)| name.clone())
}

pub(super) fn key(h: &mut Headless, name: &str) {
    ask(h, "ui.key", json!({"key": name}));
}

/// The group with a single Tab stop that the control `name` is in.
fn group_of(name: &str) -> Option<&'static str> {
    let groups = [("keywordChip:", "applied"), ("keywordChipRemove:", "applied"), ("kwSet:", "set"), ("kwSuggest:", "suggestions")];
    groups.iter().find(|(start, _)| name.starts_with(start)).map(|(_, group)| *group)
}

/// Goes on with the arrow keys from the member of a group that Tab reached: along each line, and down from its start, until
/// a control whose name starts with `widget` has the focus.
fn arrows_to(h: &mut Headless, widget: &str) -> Option<String> {
    let on = |h: &Headless| ["keywordChip:", "keywordChipRemove:", "kwSet:", "kwSuggest:"].iter().find_map(|start| focused(h, start));
    if group_of(widget).is_none() || on(h).as_deref().and_then(group_of) != group_of(widget) {
        return None;
    }
    // (true when the focus moved)
    let go = |h: &mut Headless, arrow: &str| {
        let from = on(h);
        key(h, arrow);
        on(h) != from
    };
    key(h, "Home");
    loop {
        loop {
            if let Some(name) = focused(h, widget) {
                return Some(name);
            }
            if !go(h, "ArrowRight") {
                break;
            }
        }
        while go(h, "ArrowLeft") {}
        if !go(h, "ArrowDown") {
            return None;
        }
    }
}

/// Tab, from the Add keyword field on, and the arrow keys inside a group with a single Tab stop, until a control whose name
/// starts with `widget` has the focus.
pub(super) fn tab_to(h: &mut Headless, widget: &str) -> String {
    ask(h, "ui.clickWidget", json!({"id": "field:keyword"}));
    for _ in 0..120 {
        key(h, "Tab");
        if let Some(name) = focused(h, widget).or_else(|| arrows_to(h, widget)) {
            return name;
        }
    }
    panic!("Tab does not reach {widget}");
}

/// Whether the photos `ids` are in Recently Deleted.
pub(super) fn deleted(h: &Headless, ids: &[u64]) -> bool {
    ids.iter().all(|id| h.app.session.catalog.photo(lightcraft_catalog::PhotoId(*id)).unwrap().deleted)
}

/// None of the photos `ids` went, and nothing asks to delete one.
pub(super) fn photos_are_safe(h: &Headless, ids: &[u64]) -> bool {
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
    choose_a_set(&mut h, &["dusk", "Rome"]);
    for control in ["kwSet:", "kwSuggest:", "keywordRow:", "button:keywordEditText"] {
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

/// Holds `key` for a few frames as a host sends it, a press for each repeat with none marked as one, and lets it go.
/// `typed` is the text each press types.
pub(super) fn hold(h: &mut Headless, key: egui::Key, typed: Option<&str>) {
    let event = |pressed: bool| egui::Event::Key { key, physical_key: Some(key), pressed, repeat: false, modifiers: egui::Modifiers::NONE };
    for _ in 0..5 {
        h.events.push(event(true));
        h.events.extend(typed.map(|text| egui::Event::Text(text.to_owned())));
        h.step();
    }
    h.events.push(event(false));
    h.settle(SETTLE);
}

// Given the focus on the × of a keyword,
// when Return, Space or Delete is held,
// then that one keyword goes, as one undo step, and the key does nothing where the focus went, be it the next × or the
// Add keyword field. Pressed again, it acts again.
#[test]
fn a_held_key_on_a_cross_takes_one_keyword_off() {
    for (key, typed) in [(egui::Key::Enter, None), (egui::Key::Space, Some(" ")), (egui::Key::Delete, None)] {
        let (mut h, ids) = three_keywords();
        tab_to(&mut h, "keywordChipRemove:dusk");
        let undo = h.app.session.undo.len();
        for (gone, next) in [("dusk", "keywordChipRemove:Harbour"), ("Harbour", "keywordChipRemove:waves"), ("waves", "")] {
            hold(&mut h, key, typed);
            assert!(none_has(&h, &ids, gone), "{key:?} on {gone}");
            if !next.is_empty() {
                assert_eq!(focused(&h, "keywordChip").as_deref(), Some(next), "{key:?}");
                assert!(has(&h, next), "{key:?} leaves the next one");
            }
        }
        assert_eq!(h.app.session.undo.len(), undo + 3, "{key:?}: one undo step each");
        assert!(crate::panels::keywords::field_focused(&h.view.ctx), "{key:?}: the focus stays in the field");
        assert!(h.app.ui.view.is_grid() && photos_are_safe(&h, &ids), "{key:?}");
        ask(&mut h, "ui.text", json!({"text": "Rome"}));
        key_enter_gives(&mut h, &ids, "Rome");
    }
}

/// Return gives the photos `ids` what the Add keyword field holds: `keyword` and nothing else.
fn key_enter_gives(h: &mut Headless, ids: &[u64], keyword: &str) {
    key(h, "Enter");
    assert!(ids.iter().all(|id| keywords_of(h, *id) == [keyword]), "{:?}", keywords_of(h, ids[0]));
}

// On Windows and Linux Ctrl+C, Ctrl+X and Ctrl+V reach the app as clipboard events, not as keys. Given to Delete Photo
// they too act on the keyword, once while held, and never reach the photo.
#[test]
fn a_clipboard_key_given_to_delete_photo_stays_in_the_panel() {
    let events = [("Cmd+C", egui::Event::Copy), ("Cmd+X", egui::Event::Cut), ("Cmd+V", egui::Event::Paste("text".into()))];
    for (shortcut, event) in events {
        let (mut h, ids) = three_keywords();
        crate::shortcuts::assign(&mut h.app.ui.settings.keymap, "photo.delete", Some(shortcut)).unwrap();
        for control in ["kwSuggest:", "keywordChipRemove:dusk"] {
            tab_to(&mut h, control);
            h.events.push(egui::Event::ModifiersChanged(egui::Modifiers::COMMAND));
            for _ in 0..3 {
                h.events.push(event.clone());
                h.step();
            }
            h.events.push(egui::Event::ModifiersChanged(egui::Modifiers::NONE));
            h.settle(SETTLE);
            assert!(photos_are_safe(&h, &ids), "{shortcut} on {control}");
        }
        assert!(none_has(&h, &ids, "dusk") && all_have(&h, &ids, "Harbour") && all_have(&h, &ids, "waves"), "{shortcut}");
    }
}

// Given the focus on a keyword,
// when another key takes that keyword off (Undo of adding it, its place in the keyword set, the keyword shortcut),
// then the focus goes on as after Delete, and the next Delete is not the photo's.
#[test]
fn the_focus_goes_on_when_another_key_takes_the_keyword_off() {
    for (press, params) in [
        ("Undo", json!({"key": "Z", "cmd": true})),
        ("the set's key", json!({"key": "1", "alt": true})),
        ("the keyword shortcut", json!({"key": "K", "shift": true})),
    ] {
        let (mut h, ids) = three_keywords();
        for (command, params) in [
            ("keyword.saveSet", json!({"name": "Travel", "keywords": ["Rome"]})),
            ("keyword.setShortcut", json!({"keywords": ["Rome"]})),
            ("photo.setMeta", json!({"ids": ids, "addKeywords": ["Rome"]})),
        ] {
            ask(&mut h, "engine.execute", json!({"command": command, "params": params}));
        }
        tab_to(&mut h, "keywordChipRemove:Rome");
        ask(&mut h, "ui.key", params);
        assert!(none_has(&h, &ids, "Rome"), "{press}");
        let on = focused(&h, "keywordChipRemove:").unwrap_or_else(|| panic!("{press}: the focus is on no keyword"));
        key(&mut h, "Delete");
        assert!(none_has(&h, &ids, on.trim_start_matches("keywordChipRemove:")), "{press}: Delete is the panel's, on {on}");
        assert!(photos_are_safe(&h, &ids), "{press}");
    }
}

// Given the focus on a suggestion,
// when the keyword shortcut gives its keyword to the photos, so that it is suggested no more,
// then the focus goes to the suggestion in its place, and the next Delete is not the photo's.
#[test]
fn the_focus_goes_on_when_a_suggestion_goes() {
    let (mut h, ids) = three_keywords();
    // (with a set chosen there is no Recently added: every row is a suggestion)
    choose_a_set(&mut h, &["dusk"]);
    let row = h.app.widgets.iter().map(|(name, _)| name).find(|name| name.starts_with("kwSuggest:")).cloned().expect("a suggestion");
    let keyword = row.trim_start_matches("kwSuggest:").to_owned();
    ask(&mut h, "engine.execute", json!({"command": "keyword.setShortcut", "params": {"keywords": [keyword]}}));
    assert_eq!(tab_to(&mut h, &row), row);
    ask(&mut h, "ui.key", json!({"key": "K", "shift": true}));
    assert!(all_have(&h, &ids, &keyword) && !has(&h, &row), "{row} is no suggestion any more");
    assert!(focused(&h, "kwSuggest:").is_some(), "the focus is on {:?}", focused(&h, ""));
    key(&mut h, "Delete");
    assert!(photos_are_safe(&h, &ids));
}

// Given the focus on a place of the keyword set,
// when a key chooses No set or a set without keywords, so that there are no places,
// then the focus goes to the set chooser, and the next Delete is not the photo's.
#[test]
fn the_focus_goes_to_the_chooser_when_the_places_go() {
    for empty_set in [false, true] {
        let (mut h, ids) = three_keywords();
        choose_a_set(&mut h, &["dusk"]);
        if empty_set {
            for (command, params) in [("keyword.saveSet", json!({"name": "Empty", "keywords": []})), ("keyword.useSet", json!({"name": "Coast"}))] {
                ask(&mut h, "engine.execute", json!({"command": command, "params": params}));
            }
        }
        tab_to(&mut h, "kwSet:1");
        ask(&mut h, "ui.key", json!({"key": "0", "alt": true}));
        assert!(!has(&h, "kwSet:1") && has(&h, "button:keywordSetEdit") == empty_set);
        assert_eq!(focused(&h, "keywordSet").as_deref(), Some("keywordSetCombo"), "an empty set: {empty_set}");
        key(&mut h, "Delete");
        assert!(photos_are_safe(&h, &ids));
    }
}

// Given the focus on a keyword the newly selected photo does not have, the focus doesn't jump to another control.
#[test]
fn another_selection_takes_the_focus_nowhere() {
    let (mut h, _) = three_keywords();
    let third = h.app.session.visible_cloned().get(2).map(|p| p.0).expect("a third photo");
    ask(&mut h, "engine.execute", json!({"command": "photo.setMeta", "params": {"ids": [third], "keywords": ["Rome"]}}));
    tab_to(&mut h, "keywordChipRemove:dusk");
    ask(&mut h, "engine.execute", json!({"command": "library.select", "params": {"ids": [third]}}));
    assert!(has(&h, "keywordChipRemove:Rome"));
    assert!(craft::ui::runtime::focus::focused_rec(&h.view.ctx).is_none(), "{:?}", focused(&h, ""));
}

// Given the focus on the only keyword and the Add keyword field scrolled out above the panel,
// when Delete takes the keyword off,
// then the panel scrolls to the field, which has the focus.
#[test]
fn the_add_keyword_field_is_in_sight_when_it_gets_the_focus() {
    let (mut h, ids) = two_selected();
    give(&mut h, &ids, &["waves".to_owned()]);
    ask(&mut h, "ui.resize", json!({"width": 1400, "height": 500}));
    tab_to(&mut h, "keywordChipRemove:waves");
    let panel = rect(&h, "panel:right_panel");
    ask(&mut h, "ui.move", json!({"x": panel.center().x, "y": panel.center().y}));
    let above = rect(&h, "field:keyword").bottom() - panel.top() + 10.0;
    ask(&mut h, "ui.scroll", json!({"dx": 0, "dy": -above}));
    let click = json!({"id": "field:keyword"});
    assert_eq!(h.request("ui.clickWidget", click.clone(), T)["ok"], false, "scrolled out: {:?}", rect(&h, "field:keyword"));
    assert_eq!(focused(&h, "keywordChip").as_deref(), Some("keywordChipRemove:waves"));
    key(&mut h, "Delete");
    assert!(crate::panels::keywords::field_focused(&h.view.ctx));
    ask(&mut h, "ui.clickWidget", click);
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
