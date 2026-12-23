//! Filtering by people through the commands: what a later choice replaces, and what a smart album saves of it.

use lightcraft_catalog::{Op, Photo, PhotoId, Source};
use serde_json::{Value, json};

use crate::Session;

/// Photo 1 has Ann, 2 Ann and Bob, 3 Bob, 4 Cid and 5 nobody.
fn library() -> Session {
    let mut s = Session::new();
    for (id, names) in [(1, vec!["Ann"]), (2, vec!["Ann", "Bob"]), (3, vec!["Bob"]), (4, vec!["Cid"]), (5, vec![])] {
        let mut p = Photo::new(PhotoId(id), Source::Demo { scene: 0 }, &format!("p{id}.jpg"), "JPEG", 64, 64, "2026-11-19T00:00:00");
        for (i, name) in names.into_iter().enumerate() {
            let x0 = 0.1 + 0.4 * i as f64;
            p.meta.regions.push(lightcraft_meta::Region {
                rect: lightcraft_meta::Rect { x0, y0: 0.2, x1: x0 + 0.2, y1: 0.5 },
                name: Some(name.into()),
                ..Default::default()
            });
        }
        s.commit("setup", Op::AddPhoto { photo: Box::new(p) }).unwrap();
    }
    s
}

fn shown(s: &mut Session) -> Vec<u64> {
    let mut ids: Vec<u64> = s.visible_cloned().iter().map(|id| id.0).collect();
    ids.sort_unstable();
    ids
}

fn filter(s: &mut Session, patch: Value) -> Vec<u64> {
    s.execute("library.filter", &patch).unwrap_or_else(|e| panic!("{patch}: {e}"));
    shown(s)
}

#[test]
fn choosing_people_again_replaces_a_person_chosen_alone() {
    let mut s = library();
    assert_eq!(filter(&mut s, json!({"people": ["Ann"]})), [1, 2]);
    assert_eq!(filter(&mut s, json!({"people": ["Bob"]})), [2, 3]);
    assert_eq!(filter(&mut s, json!({"people": []})).len(), 5);
    // a person asked for beside several others is a rule of its own, and stays
    assert_eq!(filter(&mut s, json!({"person": "Ann", "people": ["Bob", "Cid"]})), [2]);
    assert_eq!(filter(&mut s, json!({"people": []})), [1, 2]);
    // the same for the rules of a smart album
    let id = s.execute("album.createSmart", &json!({"name": "One", "rules": {"people": ["Ann"]}})).unwrap()["id"].clone();
    let changed = s.execute("album.setRules", &json!({"id": id, "rules": {"people": ["Cid"]}})).unwrap();
    assert_eq!(changed["count"], 1);
}

#[test]
fn a_smart_album_made_from_rules_keeps_its_people_as_the_filter_does() {
    let mut s = library();
    let made = s.execute("album.createSmart", &json!({"name": "Ann", "rules": {"people": ["Ann ", " "]}})).unwrap();
    let id = lightcraft_catalog::AlbumId(made["id"].as_u64().unwrap());
    let rules = |s: &Session| s.catalog.album(id).unwrap().smart.as_deref().cloned().unwrap();
    assert_eq!(rules(&s), lightcraft_catalog::Filter { person: Some("Ann".into()), ..Default::default() });
    let all = s.execute("album.setRules", &json!({"id": id.0, "replace": true, "rules": {"people": [" "]}})).unwrap();
    assert_eq!((all["count"].as_u64(), rules(&s)), (Some(5), Default::default()), "a blank name asks for nobody");
}

/// The people chosen in the filter bar narrow a smart album that has people of its own; saving that view keeps both.
#[test]
fn saving_a_smart_albums_view_keeps_its_own_people_beside_the_filter_bars() {
    let mut s = library();
    for (album, bar, both) in [
        (json!({"people": ["Ann", "Cid"]}), json!({"people": ["Bob", "Cid"]}), vec![2, 4]),
        (json!({"people": ["Ann", "Bob"], "peopleAll": true}), json!({"people": ["Bob", "Cid"]}), vec![2]),
        (json!({"person": "Ann"}), json!({"person": "Bob"}), vec![2]),
        (json!({"people": ["Ann", "Cid"]}), json!({"rating": 0}), vec![1, 2, 4]),
    ] {
        s.execute("library.clearFilter", &json!({})).unwrap();
        let own = s.execute("album.createSmart", &json!({"name": "Own", "rules": album})).unwrap()["id"].clone();
        s.execute("library.source", &json!({"kind": "album", "id": own})).unwrap();
        assert_eq!(filter(&mut s, bar.clone()), both, "{album} and {bar} in the view");
        let saved = s.execute("album.createSmart", &json!({"name": "Saved"})).unwrap()["id"].clone();
        s.execute("library.clearFilter", &json!({})).unwrap();
        s.execute("library.source", &json!({"kind": "album", "id": saved})).unwrap();
        assert_eq!(shown(&mut s), both, "{album} and {bar} saved");
    }
}
