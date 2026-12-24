//! The People view holds on to people, not to names: what is open on somebody (their page, the way back to it, the faces selected
//! there, a name box, a dialog, the sidebar's rows) stays with them through a rename, a combine, undo and redo.

use std::time::Duration;

use lightcraft_catalog::PhotoId;
use serde_json::{Value, json};

use super::unnamed_tiles::{people, region, set_regions};
use crate::headless::Headless;

const T: Duration = Duration::from_secs(20);

fn run(h: &mut Headless, command: &str, params: Value) -> Value {
    let r = h.request("engine.execute", json!({"command": command, "params": params}), T);
    assert_eq!(r["ok"], true, "{command}: {r}");
    h.step();
    h.step();
    r["result"].clone()
}

fn ask(h: &mut Headless, method: &str, params: Value) {
    let r = h.request(method, params.clone(), T);
    assert_eq!(r["ok"], true, "{method} {params}: {r}");
    h.step();
    h.step();
}

fn click(h: &mut Headless, id: &str) {
    ask(h, "ui.clickWidget", json!({"id": id}));
}

fn has(h: &Headless, id: &str) -> bool {
    h.app.widgets.iter().any(|(w, _)| w == id)
}

fn id_of(h: &Headless, name: &str) -> u64 {
    h.app.session.catalog.person_named(name).unwrap_or_else(|| panic!("nobody is called {name}")).0
}

/// Whether the page of the person called `name` is on the screen, with a face of theirs in `photo`.
fn page_shows(h: &mut Headless, name: &str, photo: PhotoId) -> bool {
    h.step();
    h.step();
    has(h, "person:rename") && has(h, &format!("person-face:{}:0", photo.0)) && h.painted_text().iter().any(|t| t == name)
}

/// Ann has a face in the first photo and in the second, Bob one in the third. The sidebar, which names everybody, is closed.
fn ann_and_bob() -> (Headless, [PhotoId; 3]) {
    let (mut h, ids) = people();
    set_regions(&mut h, ids[0], vec![region(0.2, Some("Ann"))]);
    set_regions(&mut h, ids[1], vec![region(0.2, Some("Ann"))]);
    set_regions(&mut h, ids[2], vec![region(0.2, Some("Bob"))]);
    ask(&mut h, "ui.set", json!({"leftPanel": false}));
    (h, ids)
}

#[test]
fn an_open_page_stays_with_its_person_through_a_rename_undo_and_redo() {
    let (mut h, [p0, ..]) = ann_and_bob();
    let ann = id_of(&h, "Ann");
    run(&mut h, "view.person", json!({"name": "Ann"}));
    assert!(page_shows(&mut h, "Ann", p0));
    run(&mut h, "faces.renamePerson", json!({"fromId": ann, "to": "Zoe"}));
    assert!(page_shows(&mut h, "Zoe", p0), "renamed by id");
    run(&mut h, "edit.undo", json!({}));
    assert!(page_shows(&mut h, "Ann", p0), "undo");
    run(&mut h, "edit.redo", json!({}));
    assert!(page_shows(&mut h, "Zoe", p0), "redo");
    run(&mut h, "faces.renamePerson", json!({"from": "Zoe", "to": "Ada"}));
    assert!(page_shows(&mut h, "Ada", p0), "renamed by name");
}

#[test]
fn an_open_page_goes_along_in_a_combine_and_back_with_its_undo() {
    let (mut h, [p0, _, p2]) = ann_and_bob();
    run(&mut h, "view.person", json!({"name": "Ann"}));
    run(&mut h, "faces.renamePerson", json!({"from": "Ann", "to": "Bob", "merge": true}));
    assert!(page_shows(&mut h, "Bob", p0) && has(&h, &format!("person-face:{}:0", p2.0)), "one person now");
    run(&mut h, "edit.undo", json!({}));
    assert!(page_shows(&mut h, "Ann", p0) && !has(&h, &format!("person-face:{}:0", p2.0)), "two again: hers is the page that was open");
    run(&mut h, "edit.redo", json!({}));
    assert!(page_shows(&mut h, "Bob", p2));
    // the page of the one who stays is theirs all along
    run(&mut h, "view.person", json!({"name": "Bob"}));
    run(&mut h, "edit.undo", json!({}));
    assert!(page_shows(&mut h, "Bob", p2) && !has(&h, &format!("person-face:{}:0", p0.0)));
}

#[test]
fn the_faces_selected_on_a_page_stay_selected_through_a_rename() {
    let (mut h, [p0, ..]) = ann_and_bob();
    run(&mut h, "view.person", json!({"name": "Ann"}));
    click(&mut h, &format!("person-face:{}:0", p0.0));
    assert_eq!(h.app.ui.unnamed_selected.len(), 1);
    run(&mut h, "faces.renamePerson", json!({"from": "Ann", "to": "Zoe"}));
    assert_eq!(h.app.ui.unnamed_selected.iter().copied().collect::<Vec<_>>(), [(p0.0, 0)]);
    // and are still what an action on the page is for
    ask(&mut h, "ui.key", json!({"key": "Delete"}));
    let cat = &h.app.session.catalog;
    assert_eq!(cat.photo(p0).unwrap().meta.regions[0].name, None, "the Delete key rejects the selected face");
}

#[test]
fn the_way_back_to_the_person_last_shown_follows_a_rename_and_its_undo() {
    let (mut h, [p0, ..]) = ann_and_bob();
    let ann = id_of(&h, "Ann");
    run(&mut h, "view.person", json!({"name": "Ann"}));
    run(&mut h, "view.people", json!({}));
    run(&mut h, "faces.renamePerson", json!({"fromId": ann, "to": "Zoe"}));
    click(&mut h, "people:last");
    assert!(page_shows(&mut h, "Zoe", p0));
    run(&mut h, "view.people", json!({}));
    run(&mut h, "edit.undo", json!({}));
    click(&mut h, "people:last");
    assert!(page_shows(&mut h, "Ann", p0));
}

#[test]
fn the_photos_of_a_person_lead_back_to_their_page_after_a_combine_is_undone() {
    let (mut h, [p0, _, p2]) = ann_and_bob();
    run(&mut h, "view.person", json!({"name": "Ann"}));
    click(&mut h, "person:photos");
    run(&mut h, "faces.renamePerson", json!({"from": "Ann", "to": "Bob", "merge": true}));
    run(&mut h, "edit.undo", json!({}));
    click(&mut h, "people:return");
    assert!(page_shows(&mut h, "Ann", p0) && !has(&h, &format!("person-face:{}:0", p2.0)));
    assert_eq!(h.app.session.filter.person, None, "and the filter for her photos is off again");
}

#[test]
fn a_name_box_and_a_rename_dialog_are_for_the_person_whatever_they_are_called_meanwhile() {
    let (mut h, [p0, ..]) = ann_and_bob();
    let name = |h: &Headless| h.app.session.catalog.photo(p0).unwrap().meta.regions[0].name.clone();
    let ann = id_of(&h, "Ann");
    run(&mut h, "view.people", json!({}));
    click(&mut h, "personName:Ann");
    run(&mut h, "faces.renamePerson", json!({"fromId": ann, "to": "Zoe"}));
    assert!(has(&h, "field:cardName"), "the box is still open, under their card");
    ask(&mut h, "ui.key", json!({"key": "A", "cmd": true}));
    ask(&mut h, "ui.text", json!({"text": "Ada"}));
    ask(&mut h, "ui.key", json!({"key": "Enter"}));
    assert_eq!(name(&h).as_deref(), Some("Ada"));
    run(&mut h, "view.person", json!({"personId": ann}));
    click(&mut h, "person:rename");
    run(&mut h, "faces.renamePerson", json!({"fromId": ann, "to": "Eve"}));
    ask(&mut h, "ui.text", json!({"text": "Mia"}));
    ask(&mut h, "ui.dialog.confirm", json!({}));
    assert_eq!(name(&h).as_deref(), Some("Mia"));
}

#[test]
fn a_range_in_the_sidebar_starts_at_the_person_clicked_also_after_they_are_renamed() {
    let (mut h, [p0, ..]) = ann_and_bob();
    set_regions(&mut h, p0, vec![region(0.2, Some("Ann")), region(0.6, Some("Cid"))]);
    ask(&mut h, "ui.set", json!({"view": "photoGrid", "leftPanel": true, "sidebar": ["people"]}));
    click(&mut h, "source:person:Ann");
    let ann = id_of(&h, "Ann");
    run(&mut h, "faces.renamePerson", json!({"fromId": ann, "to": "Zoe"}));
    assert!(has(&h, "highlight:person:Zoe") && !has(&h, "source:person:Ann"), "their row is lit under the new name");
    ask(&mut h, "ui.clickWidget", json!({"id": "source:person:Cid", "shift": true}));
    let lit: Vec<&str> = h.app.widgets.iter().filter_map(|(w, _)| w.strip_prefix("highlight:person:")).collect();
    assert_eq!(lit, ["Cid", "Zoe"]);
}

#[test]
fn a_page_asked_for_in_another_capitalization_is_the_persons_with_their_spelling() {
    let (mut h, [p0, ..]) = ann_and_bob();
    let ann = id_of(&h, "Ann");
    let r = run(&mut h, "view.person", json!({"name": " ANN "}));
    assert_eq!((&r["person"], &r["personId"]), (&json!("Ann"), &json!(ann)));
    assert!(page_shows(&mut h, "Ann", p0));
}
