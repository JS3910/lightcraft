//! The Named People cards follow the grid's photos: choosing an album in the sidebar keeps the People view open
//! and narrows the cards to the people named in that album's photos, with the counts and view title of what is shown.

use std::time::Duration;

use lightcraft_catalog::{Op, PhotoId};
use serde_json::{Value, json};

use crate::headless::Headless;
use crate::{LightcraftApp, Services};

const T: Duration = Duration::from_secs(20);

fn face(x: f64, name: &str) -> lightcraft_meta::Region {
    lightcraft_meta::Region {
        rect: lightcraft_geom::Rect { x0: x, y0: 0.2, x1: x + 0.2, y1: 0.6 },
        kind: lightcraft_meta::RegionKind::Face,
        name: Some(name.to_string()),
        description: None,
        ..Default::default()
    }
}

fn set(h: &mut Headless, id: PhotoId, regions: Vec<lightcraft_meta::Region>) {
    let mut meta = h.app.session.catalog.photo(id).unwrap().meta.clone();
    meta.regions = regions;
    h.app.session.commit("setup", Op::SetMeta { id, meta: Box::new(meta) }).unwrap();
}

fn run(h: &mut Headless, command: &str, params: Value) -> Value {
    let r = h.request("engine.execute", json!({"command": command, "params": params}), T);
    assert_eq!(r["ok"], true, "{command}: {r}");
    h.step();
    h.step();
    h.settle(T);
    r["result"].clone()
}

fn cards(h: &mut Headless) -> Vec<String> {
    let r = h.request("ui.widgets", json!({"filter": "person:"}), T);
    let mut v: Vec<String> = r["result"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|w| w["id"].as_str())
        .filter_map(|id| id.strip_prefix("person:").map(str::to_string))
        .collect();
    v.sort();
    v
}

/// The cards in the order they are drawn: row by row, left to right.
fn cards_in_order(h: &mut Headless) -> Vec<String> {
    let r = h.request("ui.widgets", json!({"filter": "person:"}), T);
    let mut v: Vec<(f64, f64, String)> = r["result"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|w| {
            let name = w["id"].as_str()?.strip_prefix("person:")?.to_string();
            // (whole pixels, so cards of one row compare as one row)
            Some((w["rect"][1].as_f64()?.round(), w["rect"][0].as_f64()?.round(), name))
        })
        .collect();
    v.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.total_cmp(&b.1)));
    v.into_iter().map(|(_, _, n)| n).collect()
}

#[test]
fn the_sort_menu_puts_the_cards_by_name_and_back_and_is_saved() {
    let services = Services { png: None, write_shared: Some(std::sync::Arc::new(|_: &str, _: &[u8]| Ok(()))), ..Default::default() };
    let mut h = Headless::new(LightcraftApp::new(lightcraft_engine::Session::with_demo(), services), [1400.0, 900.0], 1.0);
    h.settle(T);
    let ids: Vec<_> = h.app.session.catalog.photos().map(|p| p.id).take(3).collect();
    // zoe is in the most photos, so she leads until the cards go by name; her small z also checks that capitals are ignored
    set(&mut h, ids[0], vec![face(0.1, "zoe"), face(0.4, "Ann")]);
    set(&mut h, ids[1], vec![face(0.1, "zoe")]);
    set(&mut h, ids[2], vec![face(0.1, "Bob")]);
    run(&mut h, "view.people", json!({}));
    assert_eq!(h.app.ui.people_sort, crate::state::PeopleSort::Photos, "most photos first until asked");
    assert_eq!(cards_in_order(&mut h)[0], "zoe");
    assert!(
        h.request("ui.widgets", json!({"filter": "people:sort"}), T)["result"].as_array().is_some_and(|w| w.len() == 1),
        "the menu is in the header"
    );
    // to assistive technology it is a menu named by its visible label, "Sort"
    h.view.ctx.enable_accesskit();
    h.step();
    h.step();
    let tree = h.view.accesskit.take().expect("an accessibility tree");
    let menu =
        tree.nodes.iter().map(|(_, n)| n).find(|n| n.role() == egui::accesskit::Role::ComboBox && n.label().is_some_and(|l| l.starts_with("Sort")));
    assert!(menu.is_some(), "a menu named Sort");

    assert_eq!(run(&mut h, "people.sort", json!({"by": "name"}))["by"], "name");
    assert_eq!(cards_in_order(&mut h), ["Ann", "Bob", "zoe"]);
    let saved: crate::UiState = serde_json::from_str(&serde_json::to_string(&h.app.ui).unwrap()).unwrap();
    assert_eq!(saved.people_sort, crate::state::PeopleSort::Name, "the choice is saved with the window's settings");

    // without `by` it switches back
    assert_eq!(run(&mut h, "people.sort", json!({}))["by"], "photos");
    assert_eq!(cards_in_order(&mut h)[0], "zoe");
    let r = h.request("engine.execute", json!({"command": "people.sort", "params": {"by": "age"}}), T);
    assert_ne!(r["ok"], true, "an unknown sort is refused: {r}");
}

#[test]
fn a_saved_order_this_build_does_not_know_costs_no_other_setting() {
    use crate::state::PeopleSort;
    let mut saved = serde_json::to_value(crate::UiState { thumb_size: 210.0, people_sort: PeopleSort::Name, ..Default::default() }).unwrap();
    saved["peopleSort"] = json!("age");
    let read: crate::UiState = serde_json::from_value(saved).unwrap();
    assert_eq!((read.people_sort, read.thumb_size), (PeopleSort::Photos, 210.0));
}

#[test]
fn choosing_an_album_keeps_the_people_view_and_narrows_the_cards() {
    let services = Services { png: None, write_shared: Some(std::sync::Arc::new(|_: &str, _: &[u8]| Ok(()))), ..Default::default() };
    let mut h = Headless::new(LightcraftApp::new(lightcraft_engine::Session::with_demo(), services), [1400.0, 900.0], 1.0);
    h.settle(T);
    let ids: Vec<_> = h.app.session.catalog.photos().map(|p| p.id).take(2).collect();
    set(&mut h, ids[0], vec![face(0.1, "Ann")]);
    set(&mut h, ids[1], vec![face(0.3, "Bob")]);
    run(&mut h, "view.people", json!({}));
    assert_eq!(cards(&mut h), ["Ann", "Bob"]);

    let album = run(&mut h, "album.create", json!({"name": "Ann's"}))["id"].as_u64().unwrap();
    run(&mut h, "album.addPhotos", json!({"id": album, "ids": [ids[0].0]}));
    run(&mut h, "library.source", json!({"kind": "album", "id": album}));
    assert_eq!(h.app.ui.view, crate::state::ViewMode::People, "the People view stays open");
    assert_eq!(cards(&mut h), ["Ann"], "only the people named in the album");
    assert_eq!(run(&mut h, "view.people", json!({}))["people"], 1);

    run(&mut h, "library.source", json!({"kind": "all"}));
    assert_eq!(cards(&mut h), ["Ann", "Bob"]);
}
