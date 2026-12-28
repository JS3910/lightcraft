//! A keyword change, a keyword set chosen and a paste of metadata say what they did in the message ratings show,
//! whatever made them. Driven through the control channel.

use std::time::Duration;

use serde_json::{Value, json};

use crate::headless::Headless;
use crate::{LightcraftApp, Services};

const T: Duration = Duration::from_secs(20);
const SETTLE: Duration = Duration::from_secs(120);

/// The grid with the Keywords panel open and `n` photos without keywords selected; the keyword set Travel (Museum,
/// Places|Harbour) is chosen, the keyword shortcut is Rome and dusk, and no message shows.
fn selected(n: usize) -> (Headless, Vec<u64>) {
    let app = LightcraftApp::new(lightcraft_engine::Session::with_demo(), Services { png: None, ..Default::default() });
    let mut h = Headless::new(app, [1400.0, 1600.0], 1.0);
    let ids: Vec<u64> = h.app.session.visible_cloned().iter().take(n).map(|p| p.0).collect();
    ask(&mut h, "ui.set", json!({"view": "photoGrid", "right": "keywords"}));
    run(&mut h, "photo.setMeta", json!({"ids": ids, "keywords": []}));
    run(&mut h, "keyword.saveSet", json!({"name": "Travel", "keywords": ["Museum", "Places|Harbour"]}));
    run(&mut h, "keyword.setShortcut", json!({"keywords": ["Places|Italy|Rome", "dusk"]}));
    run(&mut h, "library.select", json!({"ids": ids}));
    h.app.ui.toast = None;
    (h, ids)
}

fn ask(h: &mut Headless, method: &str, params: Value) {
    h.apart_from_the_last_click(method);
    let r = h.request(method, params.clone(), T);
    assert_eq!(r["ok"], true, "{method} {params}: {r}");
    h.settle(SETTLE);
}

fn run(h: &mut Headless, command: &str, params: Value) {
    ask(h, "engine.execute", json!({"command": command, "params": params}));
}

/// The message on screen, taken: the next action starts from none.
fn said(h: &mut Headless) -> Option<String> {
    h.app.ui.toast.take().map(|t| t.0)
}

fn says(h: &mut Headless, text: &str) {
    assert_eq!(said(h).as_deref(), Some(text));
}

fn keywords_of(h: &Headless, id: u64) -> Vec<String> {
    h.app.session.catalog.photo(lightcraft_catalog::PhotoId(id)).unwrap().meta.keywords.clone()
}

#[test]
fn the_keyword_keys_say_what_they_did() {
    let (mut h, _) = selected(3);
    ask(&mut h, "ui.key", json!({"key": "1", "alt": true}));
    says(&mut h, "Added Museum · 3 photos");
    ask(&mut h, "ui.key", json!({"key": "1", "alt": true}));
    says(&mut h, "Removed Museum · 3 photos");
    ask(&mut h, "ui.key", json!({"key": "8", "alt": true}));
    says(&mut h, "Place 8 of Travel is empty");
    ask(&mut h, "ui.key", json!({"key": "K", "shift": true}));
    let added = said(&mut h).unwrap();
    assert!(added.starts_with("Added ") && added.contains("Rome") && added.contains("dusk") && added.ends_with("· 3 photos"), "{added}");
    ask(&mut h, "ui.key", json!({"key": "K", "shift": true}));
    assert!(said(&mut h).is_some_and(|t| t.starts_with("Removed ") && t.contains("Rome")));
    ask(&mut h, "ui.key", json!({"key": "0", "alt": true}));
    says(&mut h, "Keyword set: No set");
    ask(&mut h, "ui.key", json!({"key": "0", "alt": true}));
    says(&mut h, "Keyword set: Travel");

    // one photo: no count
    let first = h.app.session.selected()[0].0;
    run(&mut h, "library.select", json!({"ids": [first]}));
    ask(&mut h, "ui.key", json!({"key": "2", "alt": true}));
    says(&mut h, "Added Harbour");
}

#[test]
fn clicks_and_the_control_channel_say_the_same_as_the_keys() {
    let (mut h, ids) = selected(2);
    ask(&mut h, "ui.clickWidget", json!({"id": "kwSet:1"}));
    says(&mut h, "Added Museum · 2 photos");
    ask(&mut h, "ui.clickWidget", json!({"id": "keywordChipRemove:Museum"}));
    says(&mut h, "Removed Museum · 2 photos");
    run(&mut h, "photo.setMeta", json!({"ids": [ids[0]], "addKeywords": ["Places|Rome"]}));
    says(&mut h, "Added Rome");
    run(&mut h, "photo.setMeta", json!({"addKeywords": ["waves", "Waves", "dusk"]}));
    says(&mut h, "Added 2 keywords · 2 photos");
    run(&mut h, "photo.setMeta", json!({"removeKeywords": ["waves", "dusk"]}));
    says(&mut h, "Removed 2 keywords · 2 photos");
    run(&mut h, "photo.setMeta", json!({"addKeywords": ["waves"], "removeKeywords": ["Places|Rome"]}));
    says(&mut h, "Changed keywords · 2 photos");
    run(&mut h, "keyword.create", json!({"name": "Skerry", "addToSelected": true}));
    says(&mut h, "Added Skerry · 2 photos");
    run(&mut h, "keyword.create", json!({"name": "Lagoon"}));
    assert_eq!(said(&mut h), None, "a keyword only made, for no photo");
    run(&mut h, "photo.setMeta", json!({"title": "Pier"}));
    assert_eq!(said(&mut h), None, "no keywords in it");
}

#[test]
fn a_keyword_already_there_is_said_and_changes_nothing() {
    let (mut h, ids) = selected(2);
    run(&mut h, "photo.setMeta", json!({"addKeywords": ["Places|Harbour"]}));
    run(&mut h, "photo.setMeta", json!({"addKeywords": ["waves"]}));
    run(&mut h, "edit.undo", json!({}));
    let steps = |h: &Headless| (h.app.session.undo.len(), h.app.session.redo.len());
    let before = steps(&h);
    run(&mut h, "photo.setMeta", json!({"addKeywords": ["Places|Harbour"]}));
    says(&mut h, "Harbour is already on these 2 photos");
    run(&mut h, "photo.setMeta", json!({"ids": [ids[0]], "addKeywords": ["places|harbour"]}));
    says(&mut h, "harbour is already on this photo");
    run(&mut h, "photo.setMeta", json!({"removeKeywords": ["Rome"]}));
    assert_eq!(said(&mut h), None, "nothing was taken off");
    run(&mut h, "photo.setMeta", json!({"ids": [999_999], "addKeywords": ["Harbour"]}));
    assert_eq!(said(&mut h), None, "no such photo");
    assert_eq!(steps(&h), before);
}

/// The message counts the keywords that made a difference, not those the call gave.
#[test]
fn a_keyword_every_photo_has_is_not_counted_as_added() {
    let (mut h, ids) = selected(2);
    run(&mut h, "photo.setMeta", json!({"addKeywords": ["dusk"]}));
    run(&mut h, "photo.setMeta", json!({"ids": [ids[0]], "addKeywords": ["Harbour"]}));
    run(&mut h, "photo.setMeta", json!({"addKeywords": ["waves", "dusk"]}));
    says(&mut h, "Added waves · 2 photos");
    run(&mut h, "photo.setMeta", json!({"addKeywords": ["dusk"], "removeKeywords": ["Harbour"]}));
    says(&mut h, "Removed Harbour · 2 photos");
}

/// An imported keyword can hold line breaks; the message stays on one line.
#[test]
fn a_keyword_with_line_breaks_is_said_on_one_line() {
    let (mut h, _) = selected(1);
    run(&mut h, "photo.setMeta", json!({"addKeywords": ["Wedding|Bride\r\nGroom\u{2028}Guests"]}));
    says(&mut h, "Added Bride Groom Guests");
}

#[test]
fn pasting_metadata_is_said() {
    let (mut h, ids) = selected(3);
    run(&mut h, "library.select", json!({"ids": [ids[0]]}));
    run(&mut h, "photo.copyMetadata", json!({}));
    run(&mut h, "library.select", json!({"ids": ids}));
    assert_eq!(said(&mut h), None);
    ask(&mut h, "ui.key", json!({"key": "V", "cmd": true, "alt": true, "shift": true}));
    says(&mut h, "Pasted metadata · 3 photos");
}

/// Without a photo the keyword keys are silent, as the rating keys are; choosing a set is no matter of photos.
#[test]
fn without_a_photo_only_choosing_a_set_speaks() {
    let (mut h, _) = selected(1);
    h.app.session.selection = Default::default();
    assert!(h.app.session.selected().is_empty());
    for key in [json!({"key": "1", "alt": true}), json!({"key": "8", "alt": true}), json!({"key": "K", "shift": true})] {
        ask(&mut h, "ui.key", key.clone());
        assert_eq!(said(&mut h), None, "{key}");
    }
    ask(&mut h, "ui.key", json!({"key": "0", "alt": true}));
    says(&mut h, "Keyword set: No set");
}

/// One action is one message, and one live region says it.
#[test]
fn a_screen_reader_hears_a_keyword_change_once() {
    use egui::accesskit::Live;
    let (mut h, _) = selected(2);
    h.view.ctx.enable_accesskit();
    run(&mut h, "photo.setMeta", json!({"addKeywords": ["Museum"]}));
    let r = h.request("ui.clickWidget", json!({"id": "keywordChipRemove:Museum"}), T);
    assert_eq!(r["ok"], true, "{r}");
    h.step();
    let tree = h.view.accesskit.as_ref().expect("AccessKit is on");
    let heard: Vec<&str> = tree
        .nodes
        .iter()
        .filter(|(_, n)| n.live().is_some_and(|l| l != Live::Off))
        .flat_map(|(_, n)| [n.value(), n.label()])
        .flatten()
        .filter(|t| t.contains("Museum"))
        .collect();
    assert_eq!(heard, ["Removed Museum · 2 photos"]);
}

/// A held key acts on its first press only: its repeats neither take the keyword off again nor run through the sets.
#[test]
fn a_held_keyword_key_acts_once() {
    let (mut h, ids) = selected(1);
    let hold = |h: &mut Headless, key: Value| {
        for action in ["down", "down", "down", "up"] {
            let mut p = key.clone();
            p["action"] = json!(action);
            let r = h.request("ui.key", p, T);
            assert_eq!(r["ok"], true, "{r}");
            h.step();
        }
    };
    for (key, keyword) in [(json!({"key": "1", "alt": true}), "Museum"), (json!({"key": "K", "shift": true}), "dusk")] {
        // held once it adds, held again it takes off: each acts, and once
        for there in [true, false] {
            let undo = h.app.session.undo.len();
            hold(&mut h, key.clone());
            assert_eq!(keywords_of(&h, ids[0]).iter().any(|k| k == keyword), there, "{key}");
            assert_eq!(h.app.session.undo.len(), undo + 1, "{key}: one step");
        }
    }
    run(&mut h, "keyword.saveSet", json!({"name": "Winter", "keywords": ["snow"]}));
    run(&mut h, "keyword.useSet", json!({"name": "Recent Keywords"}));
    hold(&mut h, json!({"key": "0", "alt": true}));
    says(&mut h, "Keyword set: Travel");
    hold(&mut h, json!({"key": "0", "alt": true, "shift": true}));
    says(&mut h, "Keyword set: No set");
}

/// The windowing layer sends a `Paste` for every repeat of a held Ctrl+Alt+Shift+V, and no key press.
#[test]
fn a_held_paste_metadata_key_pastes_once() {
    let (mut h, _) = selected(1);
    run(&mut h, "photo.copyMetadata", json!({}));
    let all = egui::Modifiers::COMMAND | egui::Modifiers::ALT | egui::Modifiers::SHIFT;
    let paste = || egui::Event::Paste("text".into());
    let undo = h.app.session.undo.len();
    h.events.push(egui::Event::ModifiersChanged(all));
    for _ in 0..3 {
        h.events.push(paste());
        h.step();
    }
    assert_eq!(h.app.session.undo.len(), undo + 1, "held: once");
    h.events.push(egui::Event::Key { key: egui::Key::V, physical_key: None, pressed: false, repeat: false, modifiers: all });
    h.step();
    h.events.push(paste());
    h.step();
    assert_eq!(h.app.session.undo.len(), undo + 2, "pressed again: once more");
}
