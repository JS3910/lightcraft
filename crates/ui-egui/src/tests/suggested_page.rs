//! The page of a suggested person: opened from their card, it shows every face, names them all at once and takes faces out.

use serde_json::{Value, json};

use super::suggested_people::{Made, T, cards, drawn, named, ok, unnamed_total};
use super::unnamed_tiles::step;
use crate::headless::Headless;
use crate::state::ViewMode;

/// The People view with one card of `n` faces.
fn one_card(test: &str, n: usize) -> Made {
    let mut m = Made::new(test, 12);
    let someone = m.look();
    m.faces(&someone, n, None);
    m.put();
    m.open();
    assert_eq!(cards(&mut m.h).len(), 1);
    m
}

/// Click the picture of the card.
fn open_page(h: &mut Headless) {
    let id = format!("suggested:{}", cards(h)[0]);
    ok(h, "ui.clickWidget", json!({"id": id}));
    assert!(h.app.ui.suggested_page.is_some());
}

/// The faces on the page that are on the screen, in the order shown, as "photo:index".
fn faces(h: &mut Headless) -> Vec<String> {
    drawn(h, "suggested-face:").into_iter().map(|f| f.0).collect()
}

fn says(h: &Headless, text: &str) -> bool {
    h.painted_text().iter().any(|t| t == text)
}

/// The accessible name of what has the keyboard.
fn focused(h: &Headless) -> String {
    let tree = h.view.accesskit.as_ref().expect("an accessibility tree");
    let node = tree.nodes.iter().find(|(id, _)| *id == tree.focus).map(|(_, n)| n);
    node.and_then(|n| n.label()).unwrap_or_default().to_string()
}

fn tab_to(h: &mut Headless, label: &str) {
    for _ in 0..300 {
        if focused(h).starts_with(label) {
            return;
        }
        ok(h, "ui.key", json!({"key": "tab"}));
    }
    panic!("Tab never reaches {label}");
}

#[test]
fn a_card_opens_a_page_with_all_its_faces_the_most_certain_first_and_a_name_there_names_them_all() {
    let mut m = one_card("page-name", 26);
    let h = &mut m.h;
    let r = h.app.session.execute("faces.suggestedPeople", &json!({"scope": "view"})).unwrap();
    let gathered: Vec<String> = r["people"][0]["faces"].as_array().unwrap().iter().map(|f| format!("{}:{}", f[0], f[1])).collect();
    open_page(h);
    assert_eq!(faces(h), gathered);
    assert!(says(h, "26 faces") && !says(h, "More"), "{:?}", h.painted_text());
    // (a selection does not narrow what a name on the page is for)
    ok(h, "ui.clickWidget", json!({"id": format!("suggested-face:{}", gathered[3])}));
    let undo = h.app.session.undo.len();
    ok(h, "ui.clickWidget", json!({"id": "suggestedPage:name"}));
    ok(h, "ui.text", json!({"text": "Zed Q"}));
    ok(h, "ui.key", json!({"key": "enter"}));
    assert_eq!((named(h, "Zed Q"), h.app.session.undo.len()), (26, undo + 1), "all of them, in one undo step");
    assert!(h.app.ui.suggested_page.is_none() && !drawn(h, "person:Zed Q").is_empty(), "nothing is left on the page: everyone is shown");
    m.end();
}

#[test]
fn faces_taken_out_go_back_to_the_unnamed_faces_and_the_page_stays_usable_below_the_size_of_a_card() {
    let mut m = one_card("page-out", 21);
    let h = &mut m.h;
    open_page(h);
    let all = faces(h);
    let undo = h.app.session.undo.len();
    ok(h, "ui.clickWidget", json!({"id": format!("suggested-face-hide:{}", all[2])}));
    let mut left = all.clone();
    left.remove(2);
    assert_eq!((faces(h), h.app.session.undo.len()), (left.clone(), undo + 1));
    ok(h, "engine.execute", json!({"command": "edit.undo", "params": {}}));
    assert_eq!(faces(h), all, "an undo puts it back in its place");
    // two selected ones, with the Delete key
    for i in [4, 5] {
        ok(h, "ui.clickWidget", json!({"id": format!("suggested-face:{}", all[i])}));
    }
    let undo = h.app.session.undo.len();
    ok(h, "ui.key", json!({"key": "delete"}));
    let left: Vec<String> = all.iter().enumerate().filter(|(i, _)| ![4, 5].contains(i)).map(|(_, f)| f.clone()).collect();
    assert_eq!((faces(h), h.app.session.undo.len()), (left, undo + 1));
    assert!(says(h, "19 faces"), "{:?}", h.painted_text());
    // too few for a card now: there is none once the page is left, and the faces are all among the Unnamed faces
    ok(h, "ui.clickWidget", json!({"id": "suggestedPage:back"}));
    m.settled();
    assert_eq!((cards(&mut m.h).len(), unnamed_total(&m.h)), (0, 21));
    let h = &mut m.h;
    ok(h, "engine.execute", json!({"command": "edit.undo", "params": {}}));
    m.settled();
    let h = &mut m.h;
    open_page(h);
    for f in &all[..3] {
        ok(h, "ui.clickWidget", json!({"id": format!("suggested-face-hide:{f}")}));
    }
    for _ in 0..20 {
        step(h);
    }
    ok(h, "ui.clickWidget", json!({"id": "suggestedPage:name"}));
    ok(h, "ui.text", json!({"text": "Zed Q"}));
    ok(h, "ui.key", json!({"key": "enter"}));
    assert_eq!(named(h, "Zed Q"), 18, "the page could still be named");
    m.end();
}

#[test]
fn the_page_works_by_keyboard_and_says_what_it_is() {
    let mut m = Made::new("page-keys", 12);
    let someone = m.look();
    m.faces(&someone, 22, None);
    m.put();
    m.h.view.ctx.enable_accesskit();
    m.open();
    let h = &mut m.h;
    tab_to(h, "Suggested person, 22 faces");
    ok(h, "ui.key", json!({"key": "enter"}));
    assert!(h.app.ui.suggested_page.is_some(), "Enter on the card opens the page");
    let tree = h.view.accesskit.as_ref().expect("an accessibility tree");
    let role = |label: &str| tree.nodes.iter().map(|(_, n)| n).find(|n| n.label() == Some(label)).map(|n| (n.role(), n.is_selected()));
    use egui::accesskit::Role;
    assert_eq!(role("Face 1 of 22"), Some((Role::ListItem, Some(false))));
    assert_eq!(role("Take out face 1 of 22").map(|r| r.0), Some(Role::Button));
    assert_eq!(role("Name all faces…").map(|r| r.0), Some(Role::Button));
    // out goes the second face, and the keyboard is on the cross of the one that took its place
    let all = faces(h);
    tab_to(h, "Take out face 2 of 22");
    ok(h, "ui.key", json!({"key": "enter"}));
    assert_eq!(faces(h), [&all[..1], &all[2..]].concat());
    assert_eq!(focused(h), "Take out face 2 of 21");
    ok(h, "engine.execute", json!({"command": "view.back", "params": {}}));
    assert_eq!((h.app.ui.view, h.app.ui.suggested_page.is_some()), (ViewMode::People, false));
    m.end();
}

#[test]
fn a_photo_opened_from_the_page_leads_back_to_it_and_another_filter_closes_it() {
    let mut m = one_card("page-trip", 24);
    let h = &mut m.h;
    let card = cards(h)[0].clone();
    let (photo, index) = card.split_once(':').unwrap();
    let face = json!({"photo": photo.parse::<u64>().unwrap(), "index": index.parse::<u64>().unwrap()});
    ok(h, "engine.execute", json!({"command": "view.suggestedPerson", "params": face}));
    let all = faces(h);
    assert_eq!(all.len(), 24, "the command opens it too");
    ok(h, "ui.clickWidget", json!({"id": format!("suggested-face:{}", all[1]), "count": 2}));
    assert_eq!(h.app.ui.view, ViewMode::Detail);
    assert!(says(h, "Back to the suggested person"), "{:?}", h.painted_text());
    ok(h, "ui.clickWidget", json!({"id": "people:return"}));
    assert_eq!((h.app.ui.view, faces(h)), (ViewMode::People, all));
    ok(h, "engine.execute", json!({"command": "library.filter", "params": {"rating": 5}}));
    assert!(h.app.ui.suggested_page.is_none(), "it was gathered from other photos");
    let r: Value = h.request("engine.execute", json!({"command": "view.suggestedPerson", "params": {"photo": 1, "index": 9999}}), T);
    assert_eq!(r["ok"], false, "{r}");
    m.end();
}
