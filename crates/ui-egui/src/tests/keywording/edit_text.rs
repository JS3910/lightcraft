//! Edit as Text: the selection's keywords as one text.

use serde_json::json;

use super::boxes::{focused, tree};
use super::keys::{hold, tab_to};
use super::{SETTLE, T, all_have, ask, has, keywords_of, none_has, on_screen, rect, toast, two_selected, two_selected_in};
use crate::headless::Headless;

const BUTTON: &str = "button:keywordEditText";
const FIELD: &str = "field:enterKeywords";
const DONE: &str = "button:keywordEditTextDone";

fn click(h: &mut Headless, id: &str) {
    ask(h, "ui.clickWidget", json!({"id": id}));
}

fn key(h: &mut Headless, key: &str) {
    ask(h, "ui.key", json!({"key": key}));
}

fn undo(h: &mut Headless) {
    ask(h, "engine.execute", json!({"command": "edit.undo", "params": {}}));
}

/// Opens Edit as Text and puts `text` in place of everything in it.
fn enter(h: &mut Headless, text: &str) {
    if !has(h, FIELD) {
        click(h, BUTTON);
    }
    assert!(enter_focused(h), "the open box has the cursor");
    ask(h, "ui.key", json!({"key": "A", "cmd": true}));
    key(h, "Backspace");
    if !text.is_empty() {
        ask(h, "ui.text", json!({"text": text}));
    }
}

fn enter_focused(h: &Headless) -> bool {
    crate::text_field::focused(&h.view.ctx, FIELD)
}

/// The text in the open box, read by copying all of it.
fn enter_text(h: &mut Headless) -> String {
    ask(h, "ui.key", json!({"key": "A", "cmd": true}));
    ask(h, "ui.clipboard", json!({"action": "copy"}));
    let r = h.request("ui.inspect", json!({}), T);
    r["result"]["copied"].as_str().unwrap_or_default().to_string()
}

/// Moves the mouse to `at` and presses its button, or lets it go.
fn press(h: &mut Headless, at: egui::Pos2, pressed: bool) {
    let button = egui::Event::PointerButton { pos: at, button: egui::PointerButton::Primary, pressed, modifiers: egui::Modifiers::NONE };
    h.events.extend([egui::Event::PointerMoved(at), button]);
    h.step();
}

/// Long enough after a click that it can't become a double-click.
fn wait_out_a_double_click(h: &mut Headless) {
    for _ in 0..30 {
        h.step();
    }
}

/// Edit as Text shows the keywords of two selected photos as one text in place of the capsules, with the cursor in it;
/// Return applies an edit to both as one undo step and brings the capsules back. Shift+Return separates keywords.
#[test]
fn edit_as_text_edits_the_selections_keywords() {
    let (mut h, ids) = two_selected();
    click(&mut h, BUTTON);
    assert!(enter_focused(&h) && !has(&h, "keywordChip:beach") && !has(&h, BUTTON), "the text is in place of the capsules");
    assert_eq!(enter_text(&mut h), "beach, Weddings*", "a keyword only some photos have is marked");
    ask(&mut h, "ui.key", json!({"key": "End", "cmd": true}));
    ask(&mut h, "ui.text", json!({"text": ", harbor"}));
    ask(&mut h, "ui.key", json!({"key": "Enter", "shift": true}));
    assert!(enter_focused(&h) && none_has(&h, &ids, "harbor"), "Shift+Return does not apply it");
    ask(&mut h, "ui.text", json!({"text": "pier"}));
    key(&mut h, "Enter");
    assert_eq!(keywords_of(&h, ids[0]), ["beach", "Weddings", "harbor", "pier"]);
    assert_eq!(keywords_of(&h, ids[1]), ["beach", "harbor", "pier"], "Weddings stays on the photo that had it");
    assert!(has(&h, "keywordChip:harbor") && has(&h, BUTTON) && !has(&h, FIELD), "the capsules are back");
    undo(&mut h);
    assert_eq!(keywords_of(&h, ids[0]), ["beach", "Weddings"], "one undo takes the edit back");
    assert_eq!(keywords_of(&h, ids[1]), ["beach"]);
}

/// Done applies the text too, and leaves the arrow keys with the photos after the mouse. A text that changes nothing makes
/// no undo step.
#[test]
fn done_applies_the_text() {
    let (mut h, ids) = two_selected();
    enter(&mut h, "beach, Weddings*, sea");
    click(&mut h, DONE);
    assert!(all_have(&h, &ids, "sea") && !has(&h, FIELD));
    let steps = h.app.session.undo.len();
    click(&mut h, BUTTON);
    click(&mut h, DONE);
    assert!(!has(&h, FIELD));
    assert_eq!(h.app.session.undo.len(), steps);
    for _ in 0..30 {
        h.step();
    }
    let first = h.app.session.active();
    key(&mut h, "ArrowRight");
    assert_ne!(h.app.session.active(), first, "the arrows move between photos");
}

/// A keyword left out of the text is taken off every selected photo, a partial one keeps its photos
/// while its asterisk stays, and without its asterisk it goes to all of them.
#[test]
fn removes_and_makes_a_partial_keyword_common() {
    let (mut h, ids) = two_selected();
    enter(&mut h, "Weddings*");
    ask(&mut h, "ui.key", json!({"key": "Enter"}));
    assert_eq!(keywords_of(&h, ids[0]), ["Weddings"]);
    assert!(keywords_of(&h, ids[1]).is_empty(), "beach went from both");
    enter(&mut h, "Weddings");
    ask(&mut h, "ui.key", json!({"key": "Enter"}));
    assert_eq!(keywords_of(&h, ids[1]), ["Weddings"], "without its asterisk it goes to both");
    enter(&mut h, "");
    ask(&mut h, "ui.key", json!({"key": "Enter"}));
    assert!(ids.iter().all(|id| keywords_of(&h, *id).is_empty()), "an empty box takes every keyword off");
}

/// Esc gives the edit up, also with nothing typed, and does nothing else: tagging by clicking goes on.
#[test]
fn only_escape_gives_the_edit_up() {
    let (mut h, ids) = two_selected();
    ask(&mut h, "engine.execute", json!({"command": "tool.keywordPainter", "params": {"keyword": "beach"}}));
    let steps = h.app.session.undo.len();
    for typed in [true, false] {
        click(&mut h, BUTTON);
        if typed {
            enter(&mut h, "sea");
        }
        key(&mut h, "Escape");
        assert!(!has(&h, FIELD) && has(&h, BUTTON), "typed {typed}: the box closed");
        assert!(h.app.session.tagging().is_some(), "typed {typed}: one Esc ends one thing");
    }
    assert_eq!(h.app.session.undo.len(), steps);
    assert_eq!(keywords_of(&h, ids[0]), ["beach", "Weddings"]);
    assert_eq!(keywords_of(&h, ids[1]), ["beach"]);
}

/// With the keyboard: the key that presses the button does nothing in the box however long it is held, and Return, Esc
/// and Tab, which applies the text too, go back to the button. A held Return does not open the box again.
#[test]
fn the_keyboard_opens_the_box_and_comes_back_to_the_button() {
    let (mut h, ids) = two_selected();
    tab_to(&mut h, BUTTON);
    hold(&mut h, egui::Key::Space, Some(" "));
    assert!(enter_focused(&h));
    assert_eq!(enter_text(&mut h), "beach, Weddings*", "the held key typed nothing");
    enter(&mut h, "beach, Weddings*, sea");
    hold(&mut h, egui::Key::Enter, None);
    assert!(all_have(&h, &ids, "sea") && !has(&h, FIELD));
    assert_eq!(focused(&h).as_deref(), Some(BUTTON));
    hold(&mut h, egui::Key::Enter, None);
    assert!(enter_focused(&h), "opened, and not applied by the same key");
    key(&mut h, "Escape");
    assert_eq!(focused(&h).as_deref(), Some(BUTTON));
    key(&mut h, "Enter");
    enter(&mut h, "beach, Weddings*, sea, pier");
    key(&mut h, "Tab");
    assert!(all_have(&h, &ids, "pier") && !has(&h, FIELD), "leaving the field applied it");
    assert_eq!(focused(&h).as_deref(), Some(BUTTON));
}

/// A click elsewhere applies the text, and does what it is for: the box stays as it is until the button is up, so that
/// nothing moves away under it, however long it is down.
#[test]
fn a_click_elsewhere_applies_the_text_and_reaches_its_target() {
    for target in ["keywordCheck:beach", "kwSuggest:Weddings", "section:keywordTagging", "field:keyword"] {
        let (mut h, ids) = two_selected();
        enter(&mut h, "beach, Weddings*, sea");
        let place = rect(&h, target);
        press(&mut h, place.center(), true);
        for _ in 0..40 {
            h.step();
        }
        assert_eq!(rect(&h, target), place, "{target} stays under the pressed button");
        press(&mut h, place.center(), false);
        h.settle(SETTLE);
        wait_out_a_double_click(&mut h);
        assert!(all_have(&h, &ids, "sea") && !has(&h, FIELD), "{target}: the text is applied");
        match target {
            "section:keywordTagging" => assert!(h.app.ui.section_folded("keywordTagging")),
            "field:keyword" => assert!(crate::panels::keywords::field_focused(&h.view.ctx)),
            "keywordCheck:beach" => assert!(none_has(&h, &ids, "beach"), "the tick took its keyword off"),
            _ => assert!(all_have(&h, &ids, "Weddings"), "{target} gave its keyword"),
        }
    }
}

/// Both presses of a double-click elsewhere meet the same control: the box closes only after the second. What was clicked
/// stays under the pointer then too, and moves up once the pointer has left the panel.
#[test]
fn nothing_moves_between_the_presses_of_a_double_click() {
    let (mut h, ids) = two_selected();
    let third = super::others(&mut h)[0];
    enter(&mut h, "beach, Weddings*, sea");
    let (place, title) = (rect(&h, "kwSuggest:Weddings"), rect(&h, "section:keywordSuggestions"));
    for _ in 0..2 {
        assert_eq!(rect(&h, "kwSuggest:Weddings"), place);
        for pressed in [true, false] {
            press(&mut h, place.center(), pressed);
            h.step();
            h.step();
        }
    }
    wait_out_a_double_click(&mut h);
    assert!(all_have(&h, &ids, "sea") && !has(&h, FIELD));
    assert_eq!(rect(&h, "section:keywordSuggestions"), title, "closing the box leaves it under the pointer");
    ask(&mut h, "ui.hoverWidget", json!({"id": format!("thumb:{third}")}));
    assert!(rect(&h, "section:keywordSuggestions").top() < title.top(), "without the pointer it moves up");
}

/// A click on another photo selects it, and the text goes to the photos it was typed for.
#[test]
fn a_click_on_another_photo_applies_the_text_to_the_photos_it_is_of() {
    let (mut h, ids) = two_selected();
    let third = super::others(&mut h)[0];
    let before = keywords_of(&h, third);
    enter(&mut h, "beach, Weddings*, sea");
    click(&mut h, &format!("thumb:{third}"));
    assert_eq!(h.app.session.active().map(|p| p.0), Some(third));
    assert!(all_have(&h, &ids, "sea") && !has(&h, FIELD));
    assert_eq!(keywords_of(&h, third), before);
}

/// Until something is typed the text follows the photos' keywords.
#[test]
fn an_untouched_text_follows_the_keywords() {
    let (mut h, ids) = two_selected();
    click(&mut h, BUTTON);
    ask(&mut h, "engine.execute", json!({"command": "photo.setMeta", "params": {"ids": ids, "addKeywords": ["dusk"]}}));
    assert_eq!(enter_text(&mut h), "beach, dusk, Weddings*");
    key(&mut h, "Enter");
    assert!(all_have(&h, &ids, "dusk"), "applied as it is, it takes nothing off");
}

/// The box by name for a screen reader.
#[test]
fn a_screen_reader_hears_what_the_box_is() {
    let (mut h, ids) = two_selected();
    let button =
        |tree: &[egui::accesskit::Node], label: &str| tree.iter().any(|n| n.role() == egui::accesskit::Role::Button && n.label() == Some(label));
    assert!(button(&tree(&mut h), "Edit as Text"));
    click(&mut h, BUTTON);
    let open = tree(&mut h);
    let field = |tree: &[egui::accesskit::Node], label: &str| {
        tree.iter().find(|n| n.label() == Some(label) && n.role() != egui::accesskit::Role::Label).and_then(|n| n.value().map(str::to_owned))
    };
    assert_eq!(field(&open, "Keywords on 2 selected photos, as text").as_deref(), Some("beach, Weddings*"));
    assert!(button(&open, "Done"));
    enter(&mut h, "beach, sky*");
    key(&mut h, "Enter");
    h.app.ui.toast = None;
    let says_why = |n: &egui::accesskit::Node| [n.label(), n.value()].into_iter().flatten().any(|t| t.contains("can't end with an asterisk"));
    assert!(tree(&mut h).iter().any(says_why), "the reason beside a refused text can be read");
    super::boxes::select(&mut h, &ids[..1]);
    click(&mut h, BUTTON);
    assert!(field(&tree(&mut h), "Keywords on this photo, as text").is_some());
}

/// Folding the panel while typing applies the edit, as leaving the box does; so does hiding the panel. A refused text
/// waits for the box to be shown again.
#[test]
fn folding_or_hiding_the_panel_applies_the_edit() {
    let (mut h, ids) = two_selected();
    enter(&mut h, "beach, Weddings*, sea");
    ask(&mut h, "ui.clickWidget", json!({"id": "section:keywording"}));
    assert!(!has(&h, "field:enterKeywords"), "the box is folded");
    assert!(all_have(&h, &ids, "sea"), "folding the box applied it");
    ask(&mut h, "ui.clickWidget", json!({"id": "section:keywording"}));
    enter(&mut h, "beach, Weddings*, sea, harbor");
    h.app.ui.toggle_folded("keywording");
    h.step();
    assert!(all_have(&h, &ids, "harbor"), "folded without a click, it applied it");
    h.app.ui.toggle_folded("keywording");
    h.step();
    enter(&mut h, "beach, Weddings*, sea, harbor, pier");
    ask(&mut h, "ui.set", json!({"right": "info"}));
    h.step();
    ask(&mut h, "ui.set", json!({"right": "keywords"}));
    h.step();
    assert!(all_have(&h, &ids, "pier") && !has(&h, FIELD), "hiding the box with its panel applied it");
    enter(&mut h, "beach, sky*");
    click(&mut h, "section:keywording");
    assert!(toast(&h).contains("sky*"), "{}", toast(&h));
    click(&mut h, "section:keywording");
    assert!(on_screen(&h).contains("beach, sky*") && has(&h, "keywordEditTextRefused"));
}

/// A picture drawn off screen, which has no cursor in the box, neither applies the text nor closes the box.
#[test]
fn a_screenshot_drawn_off_screen_leaves_the_text_alone() {
    let (mut h, ids) = two_selected();
    enter(&mut h, "beach, sea");
    let main = h.view.ctx.clone();
    assert!(h.app.headless_screenshot(&main, true).is_some());
    h.step();
    assert_eq!(keywords_of(&h, ids[0]), ["beach", "Weddings"]);
    assert_eq!(enter_text(&mut h), "beach, sea");
    key(&mut h, "Escape");
    assert!(!has(&h, FIELD) && none_has(&h, &ids, "sea"), "Esc still gives it up");
}

/// Quitting applies the text. A refused one keeps the app open with the reason, once.
#[test]
fn quitting_applies_the_text() {
    let (mut h, ids) = two_selected();
    let ctx = h.view.ctx.clone();
    enter(&mut h, "beach, Weddings*, sea");
    assert!(h.app.may_close_after_saving_edits(&ctx));
    assert!(all_have(&h, &ids, "sea"));
    h.settle(SETTLE);
    enter(&mut h, "beach, sky*");
    assert!(!h.app.may_close_after_saving_edits(&ctx), "the text would be lost");
    assert!(toast(&h).contains("sky*"), "{}", toast(&h));
    h.settle(SETTLE);
    assert!(on_screen(&h).contains("beach, sky*") && has(&h, "keywordEditTextRefused"));
    assert!(h.app.may_close_after_saving_edits(&ctx), "asked twice");
}

/// Opening another library applies the text to the one it was typed in. A refused one keeps that library open, once.
#[test]
fn opening_another_library_applies_the_text_first() {
    let dir = tempfile::tempdir().unwrap();
    let (a, b) = (dir.path().join("a"), dir.path().join("b"));
    let mut session = lightcraft_engine::Session::new();
    session.open_library(&a, true).unwrap();
    let (mut h, ids) = two_selected_in(session);
    let open = |h: &mut Headless, library: &std::path::Path| {
        let opened = h.app.run("app.openLibrary", json!({"path": library.to_string_lossy()}));
        h.settle(SETTLE);
        opened
    };
    enter(&mut h, "beach, Weddings*, sea");
    open(&mut h, &b).unwrap();
    assert!(!has(&h, FIELD));
    open(&mut h, &a).unwrap();
    assert!(all_have(&h, &ids, "sea"), "{:?}", keywords_of(&h, ids[0]));

    super::boxes::select(&mut h, &ids);
    enter(&mut h, "beach, sky*");
    let generation = h.app.session.library_generation();
    let refused = open(&mut h, &b).unwrap_err();
    assert!(refused.contains("sky*"), "{refused}");
    assert_eq!(h.app.session.library_generation(), generation);
    assert!(on_screen(&h).contains("beach, sky*"));
    open(&mut h, &b).unwrap();
    assert_ne!(h.app.session.library_generation(), generation, "asked twice");
    let _ = h.app.session.close_library();
}

/// A text is given up when another library is open by the time the box is drawn or folded again: that library's photos with
/// the same ids keep their keywords.
#[test]
fn another_library_gives_the_edit_up() {
    for folded in [false, true] {
        let (mut h, ids) = two_selected();
        enter(&mut h, "beach, Weddings*, pier");
        h.app.session = lightcraft_engine::Session::with_demo();
        h.app.run("library.select", json!({"ids": ids})).unwrap();
        let before: Vec<Vec<String>> = ids.iter().map(|id| keywords_of(&h, *id)).collect();
        if folded {
            h.app.ui.toggle_folded("keywording");
        }
        h.settle(SETTLE);
        let after: Vec<Vec<String>> = ids.iter().map(|id| keywords_of(&h, *id)).collect();
        assert_eq!(after, before, "the other library's photos keep their keywords (panel folded: {folded})");
        assert!(!has(&h, FIELD));
    }
}

/// An asterisk after a name that is not a keyword only some photos have is refused, by Return, by a click elsewhere and by
/// Tab: the photos keep their keywords, and the box stays open with the text and the reason until the text is changed. Esc
/// gives it up wherever the focus is by then, and nothing else: tagging by clicking goes on.
#[test]
fn a_refused_text_stays_with_the_reason() {
    let (mut h, ids) = two_selected();
    ask(&mut h, "engine.execute", json!({"command": "tool.keywordPainter", "params": {"keyword": "beach"}}));
    for by in ["Enter", "click", "Tab"] {
        enter(&mut h, "beach, Weddings*, sea*");
        h.app.ui.toast = None;
        if by == "click" {
            click(&mut h, "section:keywordTagging");
            wait_out_a_double_click(&mut h);
        } else {
            key(&mut h, by);
        }
        assert_eq!(enter_focused(&h), by == "Enter", "{by}: Return keeps the cursor in the box to put it right");
        assert_eq!(keywords_of(&h, ids[0]), ["beach", "Weddings"]);
        assert_eq!(keywords_of(&h, ids[1]), ["beach"]);
        assert!(toast(&h).contains("asterisk") && toast(&h).contains("sea*"), "{}", toast(&h));
        h.app.ui.toast = None;
        h.settle(SETTLE);
        assert!(on_screen(&h).contains("beach, Weddings*, sea*") && on_screen(&h).contains("can't end with an asterisk"));
        key(&mut h, "Escape");
        assert!(!has(&h, FIELD), "{by}: Esc gives it up");
        assert!(h.app.session.tagging().is_some(), "{by}: one Esc ends one thing");
        if by == "Tab" {
            assert_eq!(focused(&h).as_deref(), Some(BUTTON), "the keyboard goes back to the button");
        }
    }
    enter(&mut h, "beach, Weddings*, sea*");
    click(&mut h, DONE);
    assert!(enter_focused(&h), "Done gives the cursor back to put it right");
    ask(&mut h, "ui.key", json!({"key": "End", "cmd": true}));
    key(&mut h, "Backspace");
    assert!(!has(&h, "keywordEditTextRefused"), "the reason was for the text before");
    click(&mut h, DONE);
    assert!(all_have(&h, &ids, "sea") && !has(&h, FIELD), "the text was kept and put right");
}

/// An edit the library could not write to disk is still applied in memory: the box gives it up as
/// applied, and one Undo takes it back. Retyping the photos' earlier keywords does too.
#[test]
fn an_edit_saved_only_in_memory_is_applied() {
    use std::sync::atomic::Ordering;
    let store = crate::tests::unsaved::Flaky::default();
    let mut session = lightcraft_engine::Session::new();
    let stores = lightcraft_engine::library::LibraryStores {
        dir: "flaky".into(),
        catalog: Box::new(store.clone()),
        files: Box::new(lightcraft_catalog::MemStore::new()),
        on_disk: false,
    };
    session.open_library_in(stores, true).unwrap();
    let (mut h, ids) = two_selected_in(session);
    let undo = h.app.session.undo.len();

    store.fail.store(true, Ordering::SeqCst);
    enter(&mut h, "beach, Weddings*, harbor");
    ask(&mut h, "ui.key", json!({"key": "Enter"}));
    assert!(all_have(&h, &ids, "harbor"), "the edit is applied in memory");
    assert!(h.app.ui.toast.as_ref().is_some_and(|(t, ..)| t.contains("not written to disk")), "{:?}", h.app.ui.toast);
    assert!(!has(&h, FIELD), "the box closed, as for an applied edit");
    assert_eq!(h.app.session.undo.len(), undo + 1);
    store.fail.store(false, Ordering::SeqCst);
    ask(&mut h, "engine.execute", json!({"command": "edit.undo", "params": {}}));
    assert_eq!(keywords_of(&h, ids[0]), ["beach", "Weddings"], "one undo takes the edit back");
    assert_eq!(keywords_of(&h, ids[1]), ["beach"]);

    store.fail.store(true, Ordering::SeqCst);
    enter(&mut h, "beach, Weddings*, harbor");
    ask(&mut h, "ui.key", json!({"key": "Enter"}));
    assert!(all_have(&h, &ids, "harbor"));
    enter(&mut h, "beach, Weddings*");
    ask(&mut h, "ui.key", json!({"key": "Enter"}));
    assert!(none_has(&h, &ids, "harbor"), "retyping the earlier keywords took the edit back");
    assert_eq!(keywords_of(&h, ids[0]), ["beach", "Weddings"]);
    assert_eq!(keywords_of(&h, ids[1]), ["beach"]);
    store.fail.store(false, Ordering::SeqCst);
}

/// A plain list of names typed in the box goes to every selected photo as written; the names left
/// out come off every one of them.
#[test]
fn a_plain_list_goes_to_every_photo() {
    let (mut h, ids) = two_selected();
    enter(&mut h, "harbor, sea, pier");
    ask(&mut h, "ui.key", json!({"key": "Enter"}));
    for id in &ids {
        assert_eq!(keywords_of(&h, *id), ["harbor", "sea", "pier"], "photo {id}");
    }
}

/// `>` and `<` in a typed name mark a hierarchy, as `|` does: `animal > dog` and `cat < animal`
/// give both photos `animal|dog` and `animal|cat`.
#[test]
fn reads_a_hierarchy_typed_with_greater_or_less_than() {
    let (mut h, ids) = two_selected();
    enter(&mut h, "beach, Weddings*, animal > dog, cat < animal");
    ask(&mut h, "ui.key", json!({"key": "Enter"}));
    assert!(all_have(&h, &ids, "animal|dog") && all_have(&h, &ids, "animal|cat"), "{:?}", keywords_of(&h, ids[1]));
    assert!(none_has(&h, &ids, "animal > dog") && none_has(&h, &ids, "cat < animal"));
    click(&mut h, BUTTON);
    assert_eq!(enter_text(&mut h), "animal|cat, animal|dog, beach, Weddings*", "the box shows them as paths");
}

/// A keyword only some photos have, left marked, stays on those photos only while the rest of the edit applies; it comes
/// off only when its name is deleted from the text.
#[test]
fn keeps_a_mixed_selections_keywords() {
    let (mut h, ids) = two_selected();
    enter(&mut h, "Weddings*, sea");
    key(&mut h, "Enter");
    assert_eq!(keywords_of(&h, ids[0]), ["Weddings", "sea"], "beach, deleted from the text, came off");
    assert_eq!(keywords_of(&h, ids[1]), ["sea"], "Weddings did not go to the photo without it");
    enter(&mut h, "sea");
    key(&mut h, "Enter");
    assert!(none_has(&h, &ids, "Weddings"));
}

/// One edit that adds and removes keywords on three photos is one undo step for all of them, and
/// one redo gives it back to all of them.
#[test]
fn an_edit_of_every_photo_is_undone_in_one_step() {
    let (mut h, mut ids) = two_selected();
    let third = h.app.session.visible_cloned().get(2).map(|p| p.0).unwrap();
    ask(&mut h, "engine.execute", json!({"command": "photo.setMeta", "params": {"ids": [third], "keywords": ["pier"]}}));
    ids.push(third);
    ask(&mut h, "engine.execute", json!({"command": "library.select", "params": {"ids": ids}}));
    let before: Vec<Vec<String>> = ids.iter().map(|id| keywords_of(&h, *id)).collect();
    let undo = h.app.session.undo.len();
    enter(&mut h, "Weddings*, sea, animal > dog");
    ask(&mut h, "ui.key", json!({"key": "Enter"}));
    let after: Vec<Vec<String>> = ids.iter().map(|id| keywords_of(&h, *id)).collect();
    assert_eq!(after, [vec!["Weddings", "sea", "animal|dog"], vec!["sea", "animal|dog"], vec!["sea", "animal|dog"]]);
    assert_eq!(h.app.session.undo.len(), undo + 1, "one undo step");
    ask(&mut h, "engine.execute", json!({"command": "edit.undo", "params": {}}));
    assert_eq!(ids.iter().map(|id| keywords_of(&h, *id)).collect::<Vec<_>>(), before, "one undo puts every photo back");
    ask(&mut h, "engine.execute", json!({"command": "edit.redo", "params": {}}));
    assert_eq!(ids.iter().map(|id| keywords_of(&h, *id)).collect::<Vec<_>>(), after, "one redo gives it back");
}

/// The box closes when other photos are selected, by whatever way, on show or hidden with its panel, and also when the
/// first ones are selected again before the next frame. What was typed goes to the photos it was typed for: only Esc gives
/// it up.
#[test]
fn another_selection_closes_the_box_and_applies_the_text() {
    for hidden in [false, true] {
        for selections in [0, 1, 2] {
            let (mut h, ids) = two_selected();
            let third = super::others(&mut h)[0];
            enter(&mut h, "beach, Weddings*, harbor");
            if hidden {
                h.app.ui.right = crate::state::RightPanel::Info;
            }
            let next: [&[u64]; 2] = [if selections == 0 { &[] } else { &[third] }, &ids];
            for selected in next.iter().take(selections.max(1)) {
                h.app.run("library.select", json!({"ids": selected})).unwrap();
            }
            h.settle(SETTLE);
            let what = format!("hidden {hidden}, {selections} selections");
            h.app.ui.right = crate::state::RightPanel::Keywords;
            h.settle(SETTLE);
            assert!(!has(&h, FIELD), "{what}: the box closed");
            assert_eq!(keywords_of(&h, ids[0]), ["beach", "Weddings", "harbor"], "{what}");
            assert_eq!(keywords_of(&h, ids[1]), ["beach", "harbor"], "{what}");
            assert!(!keywords_of(&h, third).contains(&"harbor".to_owned()), "{what}");
        }
    }
}

/// A refused text does not keep the box open for other photos, and does not go without a word.
#[test]
fn another_selection_closes_a_refused_text() {
    let (mut h, ids) = two_selected();
    enter(&mut h, "beach, sky*");
    key(&mut h, "Enter");
    h.app.ui.toast = None;
    super::boxes::select(&mut h, &ids[..1]);
    assert!(!has(&h, FIELD) && has(&h, "keywordChip:Weddings"));
    let said = super::toast(&h);
    assert!(said.contains("sky*"), "{said}");
    assert_eq!(keywords_of(&h, ids[0]), ["beach", "Weddings"]);
}

/// A name typed in Edit as Text is the keyword called so; one that two keywords have is refused with their paths,
/// and the text stays.
#[test]
fn finds_a_keyword_by_its_name() {
    let (mut h, ids) = super::with_places();
    enter(&mut h, "beach, Weddings*, lisbon");
    ask(&mut h, "ui.key", json!({"key": "Enter"}));
    assert!(all_have(&h, &ids, "Places|Portugal|Lisbon") && none_has(&h, &ids, "lisbon"), "{:?}", keywords_of(&h, ids[0]));
    let next = super::others(&mut h);
    ask(&mut h, "engine.execute", json!({"command": "photo.setMeta", "params": {"ids": [next[1]], "keywords": ["Food|Porto"]}}));
    let undo = h.app.session.undo.len();
    enter(&mut h, "beach, porto");
    ask(&mut h, "ui.key", json!({"key": "Enter"}));
    let said = super::toast(&h);
    assert!(said.contains("Food|Porto") && said.contains("Places|Portugal|Porto"), "{said}");
    assert_eq!(h.app.session.undo.len(), undo, "nothing changed");
    assert!(h.painted_text().iter().any(|t| t.contains("beach, porto")), "the text stays to be put right");
}
