//! Photos opened from the People view: a person's photo opens among their photos, a button back to where it was opened is there in
//! every view, and going back finds the page as it was left, with the filter there was before.

use std::time::Duration;

use lightcraft_catalog::PhotoId;
use serde_json::{Value, json};

use super::unnamed_tiles::{people, region, set_regions};
use crate::headless::Headless;
use crate::state::ViewMode;

const T: Duration = Duration::from_secs(20);

fn run(h: &mut Headless, command: &str, params: Value) -> Value {
    let r = h.request("engine.execute", json!({"command": command, "params": params}), T);
    assert_eq!(r["ok"], true, "{command}: {r}");
    h.step();
    h.step();
    r["result"].clone()
}

fn click(h: &mut Headless, id: &str, count: u32) {
    let r = h.request("ui.clickWidget", json!({"id": id, "count": count}), T);
    assert_eq!(r["ok"], true, "{id}: {r}");
    h.step();
    h.step();
}

fn has(h: &mut Headless, id: &str) -> bool {
    let r = h.request("ui.widgets", json!({"filter": id}), T);
    r["result"].as_array().is_some_and(|a| a.iter().any(|w| w["id"] == id))
}

fn rect(h: &mut Headless, id: &str) -> Option<[f64; 2]> {
    let r = h.request("ui.widgets", json!({"filter": id}), T);
    r["result"].as_array()?.iter().find(|w| w["id"] == id).and_then(|w| Some([w["rect"][0].as_f64()?, w["rect"][1].as_f64()?]))
}

fn at(h: &Headless) -> (ViewMode, Option<String>) {
    (h.app.ui.view, h.app.ui.person_page.clone())
}

/// Ann Lee's page: she has 60 faces in the first photo and one in the second; the third holds an unnamed face only.
fn ann_page() -> (Headless, [PhotoId; 3]) {
    let (mut h, ids) = people();
    set_regions(&mut h, ids[0], (0..60).map(|i| region(0.01 * i as f64, Some("Ann Lee"))).collect());
    set_regions(&mut h, ids[1], vec![region(0.3, Some("Ann Lee"))]);
    run(&mut h, "view.person", json!({"name": "Ann Lee"}));
    (h, ids)
}

#[test]
fn a_persons_photo_opens_among_their_photos_and_the_way_back_finds_the_page_as_it_was() {
    let (mut h, [p0, p1, _]) = ann_page();
    // the page is opened up and scrolled
    click(&mut h, "person:showAll", 1);
    h.request("ui.move", json!({"x": 700.0, "y": 500.0}), T);
    h.request("ui.scroll", json!({"dx": 0.0, "dy": -260.0}), T);
    for _ in 0..40 {
        h.step();
    }
    let tile = format!("person-face:{}:45", p0.0);
    let place = rect(&mut h, &tile).expect("the tile is on the screen");
    click(&mut h, &tile, 2);
    assert_eq!((h.app.ui.view, h.app.session.active()), (ViewMode::Detail, Some(p0)));
    let mut shown = h.app.session.visible_cloned();
    shown.sort_unstable();
    let mut hers = vec![p0, p1];
    hers.sort_unstable();
    assert_eq!(shown, hers, "only her photos");
    // the button is there in the photo, after moving on to another one, and in the grid
    assert!(has(&mut h, "people:return"));
    run(&mut h, "library.select", json!({"ids": [p1.0]}));
    assert!(has(&mut h, "people:return"));
    run(&mut h, "view.photoGrid", json!({}));
    assert!(has(&mut h, "people:return"));
    click(&mut h, "people:return", 1);
    assert_eq!(at(&h), (ViewMode::People, Some("Ann Lee".into())));
    assert_eq!(h.app.session.filter.person, None, "the filter there was before");
    let now = rect(&mut h, &tile).expect("still opened up and scrolled to the tile");
    assert!((now[0] - place[0]).abs() < 1.0 && (now[1] - place[1]).abs() < 1.0, "{now:?}, not {place:?}");
    assert!(!has(&mut h, "people:return"), "nothing to go back from");
    assert_eq!(h.request("engine.execute", json!({"command": "view.returnToPeople"}), T)["ok"], false, "and the command says so");
}

#[test]
fn escape_goes_back_to_the_page_also_from_another_of_their_photos() {
    let (mut h, [p0, p1, _]) = ann_page();
    click(&mut h, "person:photos", 1);
    assert_eq!(
        (h.app.ui.view, h.app.session.filter.people_shown(&h.app.session.catalog)),
        (ViewMode::PhotoGrid, vec!["Ann Lee".to_string()]),
        "Show photos"
    );
    click(&mut h, "people:return", 1);
    assert_eq!((at(&h), h.app.session.filter.person.clone()), ((ViewMode::People, Some("Ann Lee".into())), None));
    for _ in 0..30 {
        h.step();
    }
    click(&mut h, &format!("person-face:{}:0", p0.0), 2);
    assert_eq!((h.app.ui.view, h.app.session.active()), (ViewMode::Detail, Some(p0)));
    run(&mut h, "library.select", json!({"ids": [p1.0]}));
    h.request("ui.key", json!({"key": "escape"}), T);
    h.step();
    assert_eq!(at(&h), (ViewMode::People, Some("Ann Lee".into())));
}

#[test]
fn the_people_button_shows_everyone_whatever_the_photo_was_filtered_to() {
    let (mut h, [p0, _, p2]) = ann_page();
    click(&mut h, &format!("person-face:{}:0", p0.0), 2);
    assert_eq!(h.app.session.filter.people_shown(&h.app.session.catalog), ["Ann Lee"]);
    run(&mut h, "view.people", json!({}));
    assert_eq!((at(&h), h.app.session.filter.person.clone()), ((ViewMode::People, None), None));
    assert!(has(&mut h, &format!("unnamed-face:{}:0", p2.0)), "the faces in photos without her are there");
}

#[test]
fn a_filter_the_user_changes_meanwhile_stays_and_another_source_ends_the_way_back() {
    let (mut h, [p0, ..]) = ann_page();
    click(&mut h, &format!("person-face:{}:0", p0.0), 2);
    run(&mut h, "library.filter", json!({"person": null}));
    assert!(!has(&mut h, "people:return"), "the filter was taken off: these are all the photos again");
    run(&mut h, "view.person", json!({"name": "Ann Lee"}));
    for _ in 0..30 {
        h.step();
    }
    click(&mut h, &format!("person-face:{}:0", p0.0), 2);
    assert!(has(&mut h, "people:return"));
    let album = run(&mut h, "album.create", json!({"name": "Other"}))["id"].as_u64().unwrap();
    run(&mut h, "library.source", json!({"kind": "album", "id": album}));
    assert!(!has(&mut h, "people:return"));
}

#[test]
fn a_photo_opened_from_the_unnamed_faces_leads_back_to_them_as_they_were() {
    let (mut h, ids) = people();
    set_regions(&mut h, ids[1], (0..150).map(|i| region(0.004 * i as f64, None)).collect());
    h.step();
    h.step();
    h.request("ui.move", json!({"x": 700.0, "y": 500.0}), T);
    h.request("ui.scroll", json!({"dx": 0.0, "dy": -500.0}), T);
    for _ in 0..40 {
        h.step();
    }
    // an order of the list on the screen that sorting it again would not give
    let Some((asked, list)) = h.app.caches.unnamed.clone() else { panic!("no list") };
    let mut list = (*list).clone();
    list.faces.reverse();
    h.app.caches.unnamed = Some((asked, std::sync::Arc::new(list)));
    h.step();
    h.step();
    let drawn = |h: &mut Headless| h.request("ui.widgets", json!({"filter": "unnamed-face:"}), T)["result"].clone();
    let before = drawn(&mut h);
    let id = before[10]["id"].as_str().unwrap().to_string();
    click(&mut h, &id, 2);
    assert_eq!((h.app.ui.view, h.app.session.filter.person.clone()), (ViewMode::Detail, None), "no filter: nobody is named there");
    for _ in 0..5 {
        h.step();
    }
    click(&mut h, "people:return", 1);
    assert_eq!(at(&h), (ViewMode::People, None));
    let ids_of = |v: &Value| v.as_array().unwrap().iter().map(|w| (w["id"].clone(), w["rect"].clone())).collect::<Vec<_>>();
    let after = drawn(&mut h);
    assert_eq!(ids_of(&after), ids_of(&before), "the same tiles in the same places");
}

/// Combining the person with someone else while their photos are looked at: the photos stay, for the one who stays, and the
/// way back still ends the filter that was set for them.
#[test]
fn the_way_back_follows_a_combine() {
    let (mut h, [_, _, p2]) = ann_page();
    set_regions(&mut h, p2, vec![region(0.3, Some("Bo Dahl"))]);
    click(&mut h, "person:photos", 1);
    run(&mut h, "faces.renamePerson", json!({"from": "Ann Lee", "to": "Bo Dahl", "merge": true}));
    assert_eq!(h.app.session.filter.people_shown(&h.app.session.catalog), ["Bo Dahl"]);
    click(&mut h, "people:return", 1);
    assert_eq!((at(&h), h.app.session.filter.person.clone()), ((ViewMode::People, Some("Bo Dahl".into())), None));
}

/// A smart album holds the person; its rule in the editor and in the album's tooltip has the name they have now.
#[test]
fn a_smart_albums_person_is_shown_by_name() {
    let (mut h, _) = ann_page();
    let rules = json!({"ruleSet": {"rules": [{"field": "person", "op": "is", "value": "Ann Lee"}]}});
    let id = run(&mut h, "album.createSmart", json!({"name": "Hers", "rules": rules}))["id"].clone();
    run(&mut h, "faces.renamePerson", json!({"from": "Ann Lee", "to": "Ada Lee"}));
    let album = h.app.session.catalog.albums().find(|a| a.is_smart()).unwrap().smart.clone().unwrap();
    assert!(crate::i18n::filter_label(&album, &h.app.session.catalog).contains("Ada Lee"));
    run(&mut h, "dialog.smartAlbum", json!({"id": id}));
    let Some(crate::state::Dialog::SmartRules { rules, .. }) = &h.app.ui.dialog else { panic!("no editor") };
    assert!(serde_json::to_string(rules).unwrap().contains(r#""value":"Ada Lee""#), "{rules:?}");
}
