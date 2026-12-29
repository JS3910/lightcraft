//! New, Edit, Duplicate and Delete Keyword Set: the nine keywords of a keyword set, typed in place.

use std::time::Duration;

use serde_json::json;

use crate::headless::Headless;
use crate::state::Dialog;
use crate::{LightcraftApp, Services};

const T: Duration = Duration::from_secs(20);
const SETTLE: Duration = Duration::from_secs(120);

/// The Keywords panel with a photo selected, beach and Weddings recently added.
fn keywords_panel() -> Headless {
    let app = LightcraftApp::new(lightcraft_engine::Session::with_demo(), Services { png: None, ..Default::default() });
    let mut h = Headless::new(app, [1400.0, 1000.0], 1.0);
    let id = h.app.session.visible_cloned()[0].0;
    for (method, params) in [
        ("ui.set", json!({"view": "photoGrid", "right": "keywords"})),
        ("engine.execute", json!({"command": "library.select", "params": {"ids": [id]}})),
        ("engine.execute", json!({"command": "photo.setMeta", "params": {"addKeywords": ["beach", "Weddings"]}})),
    ] {
        let r = h.request(method, params, T);
        assert_eq!(r["ok"], true, "{r}");
    }
    h.settle(SETTLE);
    h
}

fn ask(h: &mut Headless, method: &str, params: serde_json::Value) {
    h.apart_from_the_last_click(method);
    let r = h.request(method, params.clone(), T);
    assert_eq!(r["ok"], true, "{method} {params}: {r}");
    h.settle(SETTLE);
}

fn sets(h: &mut Headless) -> serde_json::Value {
    h.app.session.execute("keyword.sets", &json!({})).unwrap()
}

fn click(h: &mut Headless, id: &str) {
    ask(h, "ui.clickWidget", json!({"id": id}));
}

/// Opens the editor on the chosen set.
fn open_editor(h: &mut Headless) {
    in_the_chooser(h, "edit");
}

/// Picks an action in the set chooser's menu.
fn in_the_chooser(h: &mut Headless, action: &str) {
    click(h, "keywordSetCombo");
    click(h, &format!("keywordSetMenu:{action}"));
}

/// Types `text` on place `n` of the editor, in place of what it has.
fn type_on(h: &mut Headless, n: usize, text: &str) {
    click(h, &format!("field:keywordSetSlot:{n}"));
    ask(h, "ui.key", json!({"key": "A", "cmd": true}));
    ask(h, "ui.text", json!({"text": text}));
}

/// The name and the places in the open editor.
fn draft(h: &Headless) -> (String, Vec<String>) {
    let Some(Dialog::KeywordSet { name, slots, .. }) = &h.app.ui.dialog else { panic!("no editor: {:?}", h.app.ui.dialog) };
    (name.clone(), slots.clone())
}

/// Saves the set `name` and chooses it.
fn save(h: &mut Headless, name: &str, keywords: &[&str]) {
    ask(h, "engine.execute", json!({"command": "keyword.saveSet", "params": {"name": name, "keywords": keywords}}));
}

/// Gives a photo that is not selected these keywords, so the library has them.
fn in_the_library(h: &mut Headless, keywords: &[&str]) {
    let id = h.app.session.visible_cloned()[1].0;
    ask(h, "engine.execute", json!({"command": "photo.setMeta", "params": {"ids": [id], "keywords": keywords}}));
}

fn names(h: &mut Headless) -> Vec<String> {
    sets(h)["sets"].as_array().unwrap().iter().map(|x| x["name"].as_str().unwrap().to_owned()).collect()
}

fn count(h: &Headless, prefix: &str) -> usize {
    h.app.widgets.iter().filter(|(w, _)| w.starts_with(prefix)).count()
}

fn said(h: &Headless) -> String {
    h.app.ui.toast.clone().map(|t| t.0).unwrap_or_default()
}

fn shows(h: &Headless, text: &str) -> bool {
    h.painted_text().iter().any(|t| t.contains(text))
}

/// New Set…, there before any set is made, opens the editor with nine empty places; named and saved, the set is the chosen
/// one.
#[test]
fn a_new_set_starts_empty_and_becomes_the_chosen_one() {
    let mut h = keywords_panel();
    ask(&mut h, "ui.clickWidget", json!({"id": "button:keywordSetNew"}));
    let Some(Dialog::KeywordSet { replaces, name, slots, .. }) = h.app.ui.dialog.clone() else { panic!("{:?}", h.app.ui.dialog) };
    assert_eq!((replaces, name.as_str()), (None, ""));
    assert!(slots.len() == 9 && slots.iter().all(String::is_empty), "{slots:?}");
    assert!(shows(&h, "New Keyword Set"));
    ask(&mut h, "ui.text", json!({"text": "Beach Weddings"}));
    ask(&mut h, "ui.clickWidget", json!({"id": "field:keywordSetSlot:3"}));
    ask(&mut h, "ui.text", json!({"text": "harbour"}));
    ask(&mut h, "ui.clickWidget", json!({"id": "button:dialogOk"}));
    assert_eq!(h.app.ui.dialog, None);
    let s = sets(&mut h);
    assert_eq!(s["current"], "Beach Weddings");
    assert_eq!(s["keywords"], json!(["", "", "harbour"]), "slot 3 is ⌥3");
}

/// Fill from Recently Added puts the keywords added last on the empty places, and leaves out one that is on a place already,
/// typed by its name. What it puts there stays that keyword, also one the library no longer has. Screen readers hear which
/// they are. An open editor does not work out again and again what there is to fill.
#[test]
fn a_new_set_is_filled_from_recently_added() {
    let mut h = keywords_panel();
    in_the_library(&mut h, &["Places|Oslo"]);
    ask(&mut h, "engine.execute", json!({"command": "photo.setMeta", "params": {"addKeywords": ["Oslo"]}}));
    ask(&mut h, "engine.execute", json!({"command": "keyword.delete", "params": {"keyword": "Oslo"}}));
    click(&mut h, "button:keywordSetNew");
    ask(&mut h, "ui.text", json!({"text": "Mine"}));
    type_on(&mut h, 2, "weddings");
    ask(&mut h, "ui.key", json!({"key": "Tab"}));
    let worked_out = |h: &Headless| h.app.caches.set_fills.clone().expect("kept").2;
    let before = worked_out(&h);
    h.step();
    assert!(std::sync::Arc::ptr_eq(&before, &worked_out(&h)));
    click(&mut h, "button:keywordSetFill");
    let (_, slots) = draft(&h);
    let put: Vec<&str> = slots.iter().filter(|k| !k.is_empty() && *k != "weddings").map(|k| k.rsplit('|').next().unwrap()).collect();
    let message = said(&h);
    assert!(message.ends_with(&put.join(", ")), "{message}");
    h.view.ctx.enable_accesskit();
    h.step();
    let tree = h.view.accesskit.as_ref().expect("AccessKit is on");
    let live = |n: &egui::accesskit::Node| n.value() == Some(message.as_str()) && n.live() == Some(egui::accesskit::Live::Polite);
    assert!(tree.nodes.iter().any(|(_, n)| live(n)), "announced");
    assert_eq!(slots[1], "weddings", "what was typed stays");
    let mut filled: Vec<&str> = slots.iter().map(String::as_str).filter(|k| !k.is_empty()).collect();
    assert_eq!(filled[0], "Oslo", "the last one added comes first");
    filled.sort_unstable();
    assert_eq!(filled, ["Oslo", "Places|Oslo", "beach", "weddings"]);
    click(&mut h, "button:dialogOk");
    assert_eq!(h.app.ui.dialog, None);
    let saved = sets(&mut h)["keywords"].clone();
    assert_eq!((&saved[0], &saved[1]), (&json!("Oslo"), &json!("Weddings")));
}

/// A name typed in a new set is the keyword called so, also when a keyword added last had that name alone and has been
/// deleted since.
#[test]
fn a_new_set_finds_a_keyword_by_its_name() {
    let mut h = keywords_panel();
    let id = h.app.session.visible_cloned()[1].0;
    for (command, params) in [
        ("photo.setMeta", json!({"addKeywords": ["Oslo"]})),
        ("keyword.delete", json!({"keyword": "Oslo"})),
        ("photo.setMeta", json!({"ids": [id], "addKeywords": ["Places|Oslo"]})),
    ] {
        ask(&mut h, "engine.execute", json!({"command": command, "params": params}));
    }
    assert!(lightcraft_engine::cmd::keywords::recently_added(&h.app.session).contains(&"Oslo".to_owned()));
    ask(&mut h, "ui.clickWidget", json!({"id": "button:keywordSetNew"}));
    ask(&mut h, "ui.text", json!({"text": "Travel"}));
    ask(&mut h, "ui.clickWidget", json!({"id": "field:keywordSetSlot:1"}));
    ask(&mut h, "ui.text", json!({"text": "Oslo"}));
    ask(&mut h, "ui.clickWidget", json!({"id": "button:dialogOk"}));
    assert_eq!(h.app.ui.dialog, None);
    assert_eq!(sets(&mut h)["keywords"], json!(["Places|Oslo"]));
}

/// Edit Set… on a named set edits it: renamed, it keeps its place and stays current.
#[test]
fn editing_a_named_set_renames_it() {
    let mut h = keywords_panel();
    h.app.session.execute("keyword.saveSet", &json!({"name": "Weddings", "keywords": ["ceremony", "reception"]})).unwrap();
    h.settle(SETTLE);
    open_editor(&mut h);
    let Some(Dialog::KeywordSet { replaces, name, .. }) = h.app.ui.dialog.clone() else { panic!("{:?}", h.app.ui.dialog) };
    assert_eq!((replaces.as_deref(), name.as_str()), (Some("Weddings"), "Weddings"));
    ask(&mut h, "ui.text", json!({"text": "Ceremonies"}));
    ask(&mut h, "ui.key", json!({"key": "Enter"}));
    let s = sets(&mut h);
    let names: Vec<&str> = s["sets"].as_array().unwrap().iter().map(|x| x["name"].as_str().unwrap()).collect();
    assert_eq!(names, ["Recent Keywords", "Ceremonies"]);
    assert_eq!(s["keywords"], json!(["ceremony", "reception"]));
}

/// A set needs a name: without one the dialog says so and stays open.
#[test]
fn a_set_needs_a_name() {
    let mut h = keywords_panel();
    ask(&mut h, "ui.clickWidget", json!({"id": "button:keywordSetNew"}));
    ask(&mut h, "ui.clickWidget", json!({"id": "button:dialogOk"}));
    assert!(matches!(h.app.ui.dialog, Some(Dialog::KeywordSet { .. })), "still open");
    assert!(h.app.ui.toast.is_some(), "and says why");
}

/// An empty place is shown, and does nothing.
#[test]
fn an_empty_slot_is_an_idle_button() {
    let mut h = keywords_panel();
    h.app.session.execute("keyword.saveSet", &json!({"name": "Weddings", "keywords": ["ceremony", "", "reception"]})).unwrap();
    h.settle(SETTLE);
    assert!(h.app.widgets.iter().any(|(w, _)| w == "kwSetEmpty:2"), "slot 2 is shown empty");
}

/// The nine fields are alike and wide enough for a keyword: a grid of equal columns, not one sized
/// by what the window had room for while it found its size.
#[test]
fn the_slots_are_alike() {
    let mut h = keywords_panel();
    ask(&mut h, "ui.clickWidget", json!({"id": "button:keywordSetNew"}));
    let slots: Vec<egui::Rect> =
        (1..=9).map(|i| h.app.widgets.iter().find(|(w, _)| *w == format!("field:keywordSetSlot:{i}")).map(|(_, r)| *r).expect("slot")).collect();
    for r in &slots {
        assert!(r.width() >= 100.0, "{r:?}");
        assert!((r.width() - slots[0].width()).abs() < 1.0, "{r:?} vs {:?}", slots[0]);
    }
}

/// New and Duplicate refuse a name that a set has, and the names No set and Recent Keywords, whatever the case. The dialog
/// says why and stays open, and the sets are as they were.
#[test]
fn a_taken_or_reserved_name_is_refused() {
    let mut h = keywords_panel();
    save(&mut h, "Travel", &["harbour"]);
    let before = sets(&mut h);
    for action in ["new", "duplicate"] {
        in_the_chooser(&mut h, action);
        for (name, why) in [("travel", "There is a keyword set"), ("no set", "reserved"), ("recent keywords", "reserved")] {
            click(&mut h, "field:keywordSetName");
            ask(&mut h, "ui.key", json!({"key": "A", "cmd": true}));
            ask(&mut h, "ui.text", json!({"text": name}));
            h.app.ui.toast = None;
            click(&mut h, "button:dialogOk");
            assert!(said(&h).contains(why), "{action}, {name}: {}", said(&h));
            assert_eq!(draft(&h).0, name, "{action}: still open");
            assert_eq!(h.request("ui.dialog.confirm", json!({}), T)["ok"], false);
            assert_eq!(draft(&h).0, name, "{action}: a script is refused too, and it stays open");
        }
        click(&mut h, "button:dialogCancel");
    }
    assert_eq!(sets(&mut h), before);
}

/// A set deleted while its dialog was open is saved again, as a new set, rather than refused.
#[test]
fn a_set_deleted_meanwhile_is_saved_anew() {
    let mut h = keywords_panel();
    h.app.session.execute("keyword.saveSet", &json!({"name": "Weddings", "keywords": ["ceremony"]})).unwrap();
    h.settle(SETTLE);
    open_editor(&mut h);
    h.app.session.execute("keyword.deleteSet", &json!({"name": "Weddings"})).unwrap();
    ask(&mut h, "ui.clickWidget", json!({"id": "button:dialogOk"}));
    assert_eq!(h.app.ui.dialog, None);
    assert_eq!(sets(&mut h)["current"], "Weddings");
}

/// Duplicate opens the editor with the set's nine keywords under a name of its own, selected, and saves a new set beside
/// the first. A keyword the library no longer has is copied as it is, not swapped for another called the same.
#[test]
fn duplicating_a_set_keeps_the_original() {
    let mut h = keywords_panel();
    in_the_library(&mut h, &["Places|Oslo"]);
    save(&mut h, "Travel", &["Oslo", "", "harbour"]);
    in_the_chooser(&mut h, "duplicate");
    assert!(shows(&h, "Duplicate Keyword Set"));
    let (name, slots) = draft(&h);
    assert_eq!((name.as_str(), &slots[..3]), ("Travel copy", &["Oslo".to_owned(), String::new(), "harbour".to_owned()][..]));
    click(&mut h, "button:dialogOk");
    assert_eq!(names(&mut h), ["Recent Keywords", "Travel", "Travel copy"]);
    assert_eq!(sets(&mut h)["keywords"], json!(["Oslo", "", "harbour"]));

    ask(&mut h, "engine.execute", json!({"command": "keyword.useSet", "params": {"name": "Travel"}}));
    in_the_chooser(&mut h, "duplicate");
    assert_ne!(draft(&h).0, "Travel copy", "a set has that name now");
    ask(&mut h, "ui.text", json!({"text": "Winter"}));
    assert_eq!(draft(&h).0, "Winter", "the name was selected");
    ask(&mut h, "ui.key", json!({"key": "Enter"}));
    assert_eq!(names(&mut h), ["Recent Keywords", "Travel", "Travel copy", "Winter"]);
    assert_eq!(sets(&mut h)["current"], "Winter");
}

/// Delete asks first. After a yes no set is chosen, and the photos keep the set's keywords; the command doesn't ask.
#[test]
fn deleting_a_set_asks_first() {
    let mut h = keywords_panel();
    save(&mut h, "Weddings", &["ceremony"]);
    save(&mut h, "Travel", &["beach"]);
    in_the_chooser(&mut h, "delete");
    assert!(shows(&h, "Delete the keyword set “Travel”?") && shows(&h, "This can't be undone."), "{:?}", h.painted_text());
    click(&mut h, "button:dialogCancel");
    assert_eq!((h.app.ui.dialog.clone(), sets(&mut h)["current"].clone()), (None, json!("Travel")));
    in_the_chooser(&mut h, "delete");
    click(&mut h, "button:dialogOk");
    assert_eq!(h.app.ui.dialog, None);
    assert_eq!(names(&mut h), ["Recent Keywords", "Weddings"]);
    assert_eq!(sets(&mut h)["current"], "Recent Keywords", "No set");
    let id = h.app.session.selected()[0];
    assert!(h.app.session.catalog.photo(id).unwrap().meta.keywords.iter().any(|k| k == "beach"));
    ask(&mut h, "engine.execute", json!({"command": "keyword.deleteSet", "params": {"name": "Weddings"}}));
    assert_eq!((h.app.ui.dialog.clone(), names(&mut h)), (None, vec!["Recent Keywords".to_owned()]));
}

/// A place offers the library's keywords for what is typed: `↓` and Return, or a click, take one, and the editor stays open.
/// New keyword takes the name as a new one, though the library has a keyword called so. Screen readers hear the offers.
#[test]
fn a_place_offers_the_librarys_keywords() {
    let mut h = keywords_panel();
    in_the_library(&mut h, &["Places|Oslo"]);
    click(&mut h, "button:keywordSetNew");
    ask(&mut h, "ui.text", json!({"text": "Travel"}));
    assert_eq!(count(&h, "kwComplete"), 0);
    type_on(&mut h, 1, "osl");
    assert_eq!(count(&h, "kwComplete:Places|Oslo"), 1);
    h.view.ctx.enable_accesskit();
    for _ in 0..3 {
        h.step();
    }
    let heard = |h: &Headless, label: &str| h.view.accesskit.as_ref().expect("AccessKit is on").nodes.iter().any(|(_, n)| n.label() == Some(label));
    assert!(heard(&h, "Places › Oslo") && heard(&h, "Place 1"));
    ask(&mut h, "ui.key", json!({"key": "ArrowDown"}));
    ask(&mut h, "ui.key", json!({"key": "Enter"}));
    assert_eq!(draft(&h).1[0], "Places|Oslo");
    assert_eq!(count(&h, "kwComplete"), 0, "it is chosen");
    type_on(&mut h, 2, "oslo");
    click(&mut h, "kwCompleteCreate");
    assert_eq!(draft(&h).1[1], "oslo");
    type_on(&mut h, 3, "wedd");
    click(&mut h, "kwComplete:Weddings");
    ask(&mut h, "ui.key", json!({"key": "Enter"}));
    assert_eq!(h.app.ui.dialog, None, "without an offer to take Return saves");
    assert_eq!(sets(&mut h)["keywords"], json!(["Places|Oslo", "oslo", "Weddings"]));
}

/// The offers of the last place reach out of the dialog: a click on one there takes it, and is no click beside the dialog.
#[test]
fn an_offer_outside_the_dialog_can_be_clicked() {
    let mut h = keywords_panel();
    let many: Vec<String> = (1..=8).map(|i| format!("Harbour {i}")).collect();
    in_the_library(&mut h, &many.iter().map(String::as_str).collect::<Vec<_>>());
    click(&mut h, "button:keywordSetNew");
    type_on(&mut h, 9, "harbour");
    let window = h.app.widgets.iter().find(|(w, _)| w == "dialog:window").map(|(_, r)| *r).expect("the dialog");
    let offers = h.app.widgets.iter().filter_map(|(w, r)| w.strip_prefix("kwComplete:").map(|k| (k.to_owned(), *r)));
    let (keyword, at) = offers.max_by(|a, b| a.1.bottom().total_cmp(&b.1.bottom())).expect("offers");
    assert!(at.center().y > window.bottom(), "{at:?} lies in {window:?}");
    click(&mut h, &format!("kwComplete:{keyword}"));
    assert_eq!(draft(&h).1[8], keyword);
}

/// ⌥0 / ⌥⇧0 (Alt+0 / Alt+Shift+0) go to the next and the previous keyword set, as in Lightroom
/// Classic's Library, and ⌥1 then applies the new set's first keyword.
#[test]
fn alt_0_and_alt_shift_0_cycle_the_keyword_sets() {
    let mut h = keywords_panel();
    h.app.session.execute("keyword.saveSet", &json!({"name": "Weddings", "keywords": ["ceremony"]})).unwrap();
    h.app.session.execute("keyword.useSet", &json!({"name": "Recent Keywords"})).unwrap();
    h.settle(SETTLE);
    ask(&mut h, "ui.key", json!({"key": "0", "alt": true}));
    assert_eq!(sets(&mut h)["current"], "Weddings", "⌥0: the next set");
    ask(&mut h, "ui.key", json!({"key": "1", "alt": true}));
    let id = h.app.session.selected()[0];
    assert!(h.app.session.catalog.photo(id).unwrap().meta.keywords.iter().any(|k| k == "ceremony"), "⌥1 applied the set's keyword");
    ask(&mut h, "ui.key", json!({"key": "0", "alt": true, "shift": true}));
    assert_eq!(sets(&mut h)["current"], "Recent Keywords", "⌥⇧0: the previous set");
}

/// Escape on a place closes its offers and keeps the text and the cursor; the next one abandons the whole draft. The SDK
/// must not leave a hidden modal behind: the editor is usable immediately, with saved values.
#[test]
fn escape_from_a_dirty_slot_cancels_and_the_editor_reopens() {
    let mut h = keywords_panel();
    h.app.session.execute("keyword.saveSet", &json!({"name": "Weddings", "keywords": ["ceremony", "reception"]})).unwrap();
    h.settle(SETTLE);
    let before = sets(&mut h);
    open_editor(&mut h);
    ask(&mut h, "ui.clickWidget", json!({"id": "field:keywordSetSlot:2"}));
    ask(&mut h, "ui.key", json!({"key": "A", "cmd": true}));
    ask(&mut h, "ui.text", json!({"text": "discard this slot"}));
    let Some(Dialog::KeywordSet { slots, .. }) = &h.app.ui.dialog else { panic!("editor is open") };
    assert_eq!(slots[1], "discard this slot", "typing reached the focused slot");
    assert_eq!(sets(&mut h), before, "typing only changes the dialog draft");

    assert!(count(&h, "kwComplete") > 0);
    ask(&mut h, "ui.key", json!({"key": "Escape"}));
    assert_eq!((draft(&h).1[1].as_str(), count(&h, "kwComplete")), ("discard this slot", 0), "the first closes the offers");
    ask(&mut h, "ui.text", json!({"text": "s"}));
    assert!(draft(&h).1[1] == "discard this slots" && count(&h, "kwComplete") > 0, "typing goes on, and offers again");
    ask(&mut h, "ui.key", json!({"key": "Escape"}));

    ask(&mut h, "ui.key", json!({"key": "Escape"}));
    assert_eq!(h.app.ui.dialog, None, "the next cancels the dialog, not just its field");
    assert!(!h.app.widgets.iter().any(|(id, _)| id == "field:keywordSetName"));
    assert_eq!(sets(&mut h), before, "Escape saves nothing");

    open_editor(&mut h);
    let Some(Dialog::KeywordSet { name, slots, .. }) = &h.app.ui.dialog else { panic!("editor reopened") };
    assert_eq!(name, "Weddings");
    assert_eq!(&slots[..2], &["ceremony", "reception"], "discarded text does not return");
    assert!(h.app.widgets.iter().any(|(id, _)| id == "field:keywordSetSlot:2"), "the reopened editor is visible");
    ask(&mut h, "ui.clickWidget", json!({"id": "button:dialogCancel"}));
    assert_eq!(h.app.ui.dialog, None);
    assert_eq!(sets(&mut h), before);
}

/// A name typed in a slot is the keyword called so; one that two keywords have is refused with their paths, and the
/// editor stays open. A keyword the set holds already stays as it is, also one deleted from the library since.
#[test]
fn a_slot_finds_a_keyword_by_its_name() {
    let mut h = keywords_panel();
    let id = h.app.session.visible_cloned()[1].0;
    let there = json!(["Places|Oslo", "Food|Ostia", "Trips|Ostia", "Trips|Ceremony"]);
    ask(&mut h, "engine.execute", json!({"command": "photo.setMeta", "params": {"ids": [id], "keywords": there}}));
    h.app.session.execute("keyword.saveSet", &json!({"name": "Travel", "keywords": ["ceremony"]})).unwrap();
    h.settle(SETTLE);
    open_editor(&mut h);
    ask(&mut h, "ui.clickWidget", json!({"id": "field:keywordSetSlot:2"}));
    ask(&mut h, "ui.text", json!({"text": "oslo"}));
    // (the offers cover the next place; Tab passes them)
    ask(&mut h, "ui.key", json!({"key": "Tab"}));
    ask(&mut h, "ui.text", json!({"text": "ostia"}));
    ask(&mut h, "ui.clickWidget", json!({"id": "button:dialogOk"}));
    assert!(matches!(h.app.ui.dialog, Some(Dialog::KeywordSet { .. })), "still open");
    let said = h.app.ui.toast.clone().map(|t| t.0).unwrap_or_default();
    assert!(said.contains("Food|Ostia") && said.contains("Trips|Ostia"), "{said}");
    ask(&mut h, "ui.clickWidget", json!({"id": "field:keywordSetSlot:3"}));
    ask(&mut h, "ui.key", json!({"key": "A", "cmd": true}));
    ask(&mut h, "ui.text", json!({"text": "Trips|Ostia"}));
    ask(&mut h, "ui.clickWidget", json!({"id": "button:dialogOk"}));
    assert_eq!(h.app.ui.dialog, None);
    assert_eq!(sets(&mut h)["keywords"], json!(["ceremony", "Places|Oslo", "Trips|Ostia"]));
}
