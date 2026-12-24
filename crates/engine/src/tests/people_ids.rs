//! People in commands by id: the same result as by name, and both in the answers.

use lightcraft_catalog::PhotoId;
use serde_json::{Value, json};

use super::face_recognize::{region, set_regions, setup, temp, two_photos, unit64};
use crate::Session;

fn id_of(s: &Session, name: &str) -> u64 {
    s.catalog.person_named(name).unwrap_or_else(|| panic!("nobody is called {name}")).0
}

/// Ann and Bob on one photo with an unnamed face like Ann's, another such face on a second photo.
fn library(name: &str) -> (Session, std::path::PathBuf, PhotoId, PhotoId) {
    let d = temp(name);
    let (mut s, _) = setup(&d, 64);
    s.execute("faces.index", &json!({"budgetMs": 0})).unwrap();
    let (a, b) = two_photos(&s);
    set_regions(&mut s, a, vec![region(0.1, Some("Ann")), region(0.4, Some("Bob")), region(0.65, None)]);
    set_regions(&mut s, b, vec![region(0.1, None)]);
    let mut put = |id: PhotoId, x: f64, v: Vec<f32>| s.faces.index.insert(id.0, &region(x, None).rect, v);
    put(a, 0.1, unit64(&[(0, 1.0)]));
    put(a, 0.4, unit64(&[(0, 0.6), (2, 0.8)]));
    put(a, 0.65, unit64(&[(0, 0.97), (3, 0.2)]));
    put(b, 0.1, unit64(&[(0, 0.96), (4, 0.2)]));
    (s, d, a, b)
}

/// What a command can have changed.
fn state(s: &Session) -> Value {
    json!({
        "photos": s.catalog.photos().map(|p| json!(p.meta.regions)).collect::<Vec<_>>(),
        "folders": s.catalog.person_folders(),
        "albums": s.catalog.albums().collect::<Vec<_>>(),
        "filter": s.filter,
    })
}

#[test]
fn every_command_that_takes_a_name_takes_an_id_with_the_same_result() {
    let (s, d, a, b) = library("ids-commands");
    let (ann, bob) = (id_of(&s, "Ann"), id_of(&s, "Bob"));
    drop(s);
    let face = |p: PhotoId, i: u64| json!({"photo": p.0, "index": i});
    let calls = [
        ("faces.setName", json!({"id": b.0, "index": 0, "name": "Ann"}), json!({"id": b.0, "index": 0, "personId": ann})),
        ("faces.nameFaces", json!({"faces": [face(a, 2), face(b, 0)], "name": "Bob"}), json!({"faces": [face(a, 2), face(b, 0)], "personId": bob})),
        (
            "faces.nameFaces",
            json!({"faces": [{"photo": b.0, "index": 0, "name": "Ann"}, face(a, 2)], "name": "Bob"}),
            json!({"faces": [{"photo": b.0, "index": 0, "personId": ann}, face(a, 2)], "personId": bob}),
        ),
        ("faces.reject", json!({"faces": [face(b, 0)], "name": "Ann"}), json!({"faces": [face(b, 0)], "personId": ann})),
        ("faces.renamePerson", json!({"from": "Ann", "to": "Ada"}), json!({"fromId": ann, "to": "Ada"})),
        ("faces.renamePerson", json!({"from": "Ann", "to": "Bob", "merge": true}), json!({"fromId": ann, "toId": bob, "merge": true})),
        ("faces.person", json!({"name": "Ann"}), json!({"personId": ann})),
        ("faces.person", json!({"name": "Ann", "moreOnly": true}), json!({"personId": ann, "moreOnly": true})),
        ("people.createFolder", json!({"name": "Family", "names": ["Bob", "Ann"]}), json!({"name": "Family", "personIds": [bob, ann]})),
        ("people.moveToFolder", json!({"names": ["Ann"], "folder": null}), json!({"personIds": [ann], "folder": null})),
        ("library.filter", json!({"person": "Ann"}), json!({"personId": ann})),
        ("library.filter", json!({"people": ["Ann", "Bob"]}), json!({"personIds": [ann, bob]})),
        ("catalog.query", json!({"filter": {"person": "Ann"}}), json!({"filter": {"personId": ann}})),
        (
            "album.createSmart",
            json!({"name": "S", "rules": {"ruleSet": {"rules": [{"group": {"rules": [{"field": "person", "op": "is", "value": "Ann"}]}}]}}}),
            json!({"name": "S", "rules": {"ruleSet": {"rules": [{"group": {"rules": [{"field": "person", "op": "is", "value": ann}]}}]}}}),
        ),
    ];
    for (i, (command, by_name, by_id)) in calls.iter().enumerate() {
        let run = |params: &Value, what: &str| {
            let (mut s, d, _, _) = library(&format!("ids-{what}{i}"));
            let r = s.execute(command, params).unwrap_or_else(|e| panic!("{command} {params}: {e}"));
            let out = (r, state(&s));
            let _ = std::fs::remove_dir_all(&d);
            out
        };
        assert_eq!(run(by_id, "id"), run(by_name, "name"), "{command} {by_id}");
        // the same call with an id nobody has, and with something that is no id, changes nothing
        for wrong in ["999999", "\"Ann\"", "-1"] {
            let mut text = by_id.to_string();
            for key in ["\"personId\":", "\"fromId\":", "\"personIds\":[", "\"value\":"] {
                text = text.replace(&format!("{key}{ann}"), &format!("{key}{wrong}")).replace(&format!("{key}{bob}"), &format!("{key}{wrong}"));
            }
            if wrong.starts_with('"') && text.contains("ruleSet") {
                continue; // (text in a rule is a name)
            }
            let (mut s, d, _, _) = library(&format!("ids-wrong{i}"));
            let (before, undo) = (state(&s), s.undo.len());
            assert!(s.execute(command, &serde_json::from_str(&text).unwrap()).is_err(), "{command} {text}");
            assert_eq!((state(&s), s.undo.len()), (before, undo), "{command} {text}");
            let _ = std::fs::remove_dir_all(&d);
        }
    }
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn a_call_with_a_name_and_an_id_is_refused() {
    let (mut s, d, _, b) = library("ids-both");
    let ann = id_of(&s, "Ann");
    assert!(s.execute("faces.setName", &json!({"id": b.0, "index": 0, "name": "Bob", "personId": ann})).is_err());
    assert!(s.execute("faces.person", &json!({"name": "Ann", "personId": ann})).is_err());
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn answers_that_name_a_person_have_their_id_too() {
    let (mut s, d, a, b) = library("ids-answers");
    let (ann, bob) = (id_of(&s, "Ann"), id_of(&s, "Bob"));
    let mut ask = |command: &str, params: Value| s.execute(command, &params).unwrap_or_else(|e| panic!("{command}: {e}"));
    let people = ask("faces.people", json!({"sort": "name"}));
    let of = |name: &str| people["people"].as_array().unwrap().iter().find(|p| p["name"] == name).unwrap()["personId"].clone();
    assert_eq!((of("Ann"), of("Bob")), (json!(ann), json!(bob)));
    assert_eq!(ask("faces.person", json!({"name": "ann"}))["personId"], ann);
    let r = ask("faces.unnamed", json!({}));
    let listed = super::face_recognize::entry_listing(&r, b.0, 0).unwrap();
    assert_eq!((&listed["suggestion"]["name"], &listed["suggestion"]["personId"]), (&json!("Ann"), &json!(ann)), "{listed}");
    let r = ask("faces.rank", json!({"id": b.0, "index": 0}));
    assert_eq!((&r["ranking"][0]["personId"], &r["ranking"][1]["personId"]), (&json!(ann), &json!(bob)), "{r}");
    let r = ask("faces.suggest", json!({"ids": [b.0], "budgetMs": 0}));
    let face = &r["photos"][0]["faces"][0];
    assert_eq!((&face["suggestion"]["personId"], &face["candidates"][0]["personId"]), (&json!(ann), &json!(ann)), "{r}");
    ask("people.createFolder", json!({"name": "Family", "names": ["Bob", "Ann"]}));
    let r = ask("people.folders", json!({}));
    assert_eq!((&r["folders"][0]["people"], &r["folders"][0]["personIds"]), (&json!(["Ann", "Bob"]), &json!([ann, bob])));
    let r = ask("faces.setName", json!({"id": b.0, "index": 0, "name": "Cy"}));
    let cy = r["personId"].as_u64().unwrap();
    assert!(cy > bob, "someone new: {r}");
    assert_eq!(ask("photo.removeRegion", json!({"id": b.0, "index": 0})), json!({"removed": "Cy", "personId": cy}));
    // a rename keeps the id, combining answers with who is left
    assert_eq!(ask("faces.renamePerson", json!({"from": "Ann", "to": "Ada"}))["personId"], ann);
    assert_eq!(ask("faces.renamePerson", json!({"from": "Ada", "to": "Bob", "merge": true}))["personId"], bob);
    // nobody has a face called Cy, but the person is still there, and the name brings them back
    assert_eq!(ask("faces.setName", json!({"id": a.0, "index": 2, "name": "cy"}))["personId"], cy);
    let _ = std::fs::remove_dir_all(&d);
}

/// A rejection and a folder follow their person to the new name, and one undo restores it all.
#[test]
fn a_rename_and_its_undo_leave_nobody_behind() {
    let (mut s, d, a, b) = library("ids-rename");
    s.execute("faces.reject", &json!({"faces": [{"photo": a.0, "index": 2}, {"photo": b.0, "index": 0}], "name": "Ann"})).unwrap();
    s.execute("people.createFolder", &json!({"name": "Family", "names": ["Ann"]})).unwrap();
    let before = state(&s);
    let people = |s: &Session| s.catalog.known_people().map(|(id, n)| (id.0, n.to_string())).collect::<Vec<_>>();
    let known = people(&s);
    s.execute("faces.renamePerson", &json!({"from": "Ann", "to": "Ada"})).unwrap();
    let regions = &s.catalog.photo(a).unwrap().meta.regions;
    assert_eq!((regions[0].name.as_deref(), s.catalog.rejected_names(&regions[2])), (Some("Ada"), vec!["Ada".to_string()]));
    assert_eq!(s.execute("people.folders", &json!({})).unwrap()["folders"][0]["people"], json!(["Ada"]));
    assert_eq!(people(&s).len(), known.len(), "no second person was made");
    s.execute("edit.undo", &json!({})).unwrap();
    assert_eq!((state(&s), people(&s)), (before.clone(), known));

    // combined with Bob, nothing is left that refers to Ann
    let (ann, bob) = (s.catalog.person_named("Ann").unwrap(), s.catalog.person_named("Bob").unwrap());
    s.execute("faces.renamePerson", &json!({"from": "Ann", "to": "Bob", "merge": true})).unwrap();
    let refers = |s: &Session, id| {
        let faces = s.catalog.photos().flat_map(|p| &p.meta.regions).filter(|r| r.person == Some(id) || r.rejects(id)).count();
        (faces, s.catalog.folder_of_person(id).is_some())
    };
    assert_eq!((refers(&s, ann), refers(&s, bob)), ((0, false), (4, true)));
    let after = state(&s);
    s.execute("edit.undo", &json!({})).unwrap();
    assert_eq!(state(&s), before);
    s.execute("edit.redo", &json!({})).unwrap();
    assert_eq!(state(&s), after);
    let _ = std::fs::remove_dir_all(&d);
}
