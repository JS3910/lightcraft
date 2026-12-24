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

/// A library on disk with Ann on two photos and Bob on one of them; Cy is on none.
pub(super) fn saved_library(name: &str) -> (Session, std::path::PathBuf, PhotoId, PhotoId) {
    let d = temp(name);
    let mut s = Session::new().with_fs();
    s.open_library(d.join("lib"), true).unwrap();
    let (a, b) = two_photos(&s);
    set_regions(&mut s, a, vec![region(0.1, Some("Ann")), region(0.5, Some("Bob"))]);
    set_regions(&mut s, b, vec![region(0.1, Some("Ann"))]);
    (s, d, a, b)
}

fn run(s: &mut Session, command: &str, params: Value) -> Value {
    s.execute(command, &params).unwrap_or_else(|e| panic!("{command} {params}: {e}"))
}

/// The view's filter, the first smart album and the presets, each as the names it shows and how many photos it finds.
fn finds(s: &mut Session) -> Vec<(String, usize)> {
    let album = s.catalog.albums().find(|a| a.is_smart()).unwrap().smart.as_deref().unwrap().clone();
    let filters = std::iter::once(s.filter.clone()).chain([album]).chain(s.filter_presets.iter().map(|p| p.filter.clone()));
    filters.map(|f| (f.describe_with(&s.catalog), s.catalog.count(&f))).collect()
}

/// The names in the preferences file.
fn preset_file(d: &std::path::Path) -> Value {
    let v: Value = serde_json::from_slice(&std::fs::read(d.join("lib/prefs.json")).unwrap()).unwrap();
    v["filterPresets"].as_array().unwrap().iter().map(|p| p["filter"]["person"].clone()).collect()
}

pub(super) fn reopen(mut s: Session, d: &std::path::Path) -> Session {
    s.close_library().unwrap();
    drop(s);
    let mut s = Session::new().with_fs();
    s.open_library(d.join("lib"), false).unwrap();
    s
}

#[test]
fn a_rename_and_a_combine_reach_filters_smart_albums_and_presets_and_one_undo_restores_them() {
    let (mut s, d, _, _) = saved_library("ids-filters");
    let one = json!({"ruleSet": {"rules": [{"field": "person", "op": "is", "value": "ann"}]}});
    run(&mut s, "album.createSmart", json!({"name": "Hers", "rules": one}));
    run(&mut s, "library.filter", json!({"person": "ann"}));
    run(&mut s, "filter.savePreset", json!({"name": "Hers"}));
    s.persist().unwrap();
    let same = |found: Vec<(String, usize)>, name: &str, n: usize| {
        assert_eq!(found.iter().map(|(_, n)| *n).collect::<Vec<_>>(), [n; 3], "{found:?}");
        assert!(found.iter().all(|(text, _)| text.contains(name)), "{name}: {found:?}");
    };
    same(finds(&mut s), "Ann", 2);
    run(&mut s, "faces.renamePerson", json!({"from": "Ann", "to": "Ada"}));
    s.persist().unwrap();
    same(finds(&mut s), "Ada", 2);
    assert_eq!(preset_file(&d), json!(["Ada"]));
    let undo = s.undo.len();
    run(&mut s, "faces.renamePerson", json!({"from": "Ada", "to": "Bob", "merge": true}));
    s.persist().unwrap();
    assert_eq!(s.undo.len(), undo + 1);
    same(finds(&mut s), "Bob", 2);
    assert_eq!(preset_file(&d), json!(["Bob"]));
    for (command, name) in [("edit.undo", "Ada"), ("edit.redo", "Bob"), ("edit.undo", "Ada"), ("edit.undo", "Ann"), ("edit.redo", "Ada")] {
        run(&mut s, command, json!({}));
        s.persist().unwrap();
        same(finds(&mut s), name, 2);
        assert_eq!(preset_file(&d), json!([name]), "{command}");
    }
    let mut s = reopen(s, &d);
    let found = finds(&mut s);
    assert!(found[1..].iter().all(|(text, n)| text.contains("Ada") && *n == 2), "{found:?}");
    drop(s);
    let _ = std::fs::remove_dir_all(&d);
}

/// The filter put aside (Enable Filters off) follows too, and an undo leaves alone what was changed since.
#[test]
fn undoing_a_combine_keeps_the_filters_changed_since() {
    let (mut s, d, _, _) = saved_library("ids-since");
    run(&mut s, "library.filter", json!({"person": "Ann"}));
    run(&mut s, "filter.savePreset", json!({"name": "Hers"}));
    run(&mut s, "filter.savePreset", json!({"name": "Other"}));
    s.shelved_filter = Some(std::mem::take(&mut s.filter));
    run(&mut s, "faces.renamePerson", json!({"from": "Ann", "to": "Bob", "merge": true}));
    let shelved = |s: &Session| s.shelved_filter.as_ref().unwrap().people_shown(&s.catalog);
    assert_eq!(shelved(&s), ["Bob"]);
    s.filter = lightcraft_catalog::Filter { rating: 3, ..Default::default() };
    let shelf = s.shelved_filter.clone();
    run(&mut s, "filter.savePreset", json!({"name": "Other"}));
    s.shelved_filter = shelf;
    run(&mut s, "edit.undo", json!({}));
    assert_eq!(shelved(&s), ["Ann"]);
    assert_eq!(s.filter_presets[0].filter.people_shown(&s.catalog), ["Ann"]);
    assert_eq!((s.filter.rating, s.filter_presets[1].filter.rating), (3, 3));
    drop(s);
    let _ = std::fs::remove_dir_all(&d);
}

/// A name nobody has stays in a filter, a smart album and a preset, also in the files; whoever gets it is found from then on
/// and followed.
#[test]
fn a_filter_for_a_name_nobody_has_finds_who_gets_it() {
    let (mut s, d, a, _) = saved_library("ids-nobody");
    run(&mut s, "album.createSmart", json!({"name": "Dee", "rules": {"person": "Dee"}}));
    run(&mut s, "library.filter", json!({"person": "Eve"}));
    run(&mut s, "filter.savePreset", json!({"name": "Eve"}));
    assert_eq!(preset_file(&d), json!(["Eve"]));
    assert!(finds(&mut s).iter().all(|(_, n)| *n == 0));
    assert!(s.catalog.people().iter().all(|p| p.name != "Dee"), "nobody without faces is listed");
    let mut s = reopen(s, &d);
    run(&mut s, "library.filter", json!({"person": "Eve"}));
    run(&mut s, "faces.setName", json!({"id": a.0, "index": 0, "name": "Dee"}));
    run(&mut s, "faces.setName", json!({"id": a.0, "index": 1, "name": "eve"}));
    assert_eq!(finds(&mut s).iter().map(|(_, n)| *n).collect::<Vec<_>>(), [1, 1, 1]);
    let eve = s.catalog.person_named("Eve").and_then(|id| s.catalog.person_name(id)).unwrap().to_string();
    run(&mut s, "faces.renamePerson", json!({"from": eve, "to": "Flo"}));
    run(&mut s, "faces.renamePerson", json!({"from": "Dee", "to": "Gus"}));
    let found = finds(&mut s);
    assert_eq!(found.iter().map(|(_, n)| *n).collect::<Vec<_>>(), [1, 1, 1]);
    assert!(found[0].0.contains("Flo") && found[1].0.contains("Gus") && found[2].0.contains("Flo"), "{found:?}");
    drop(s);
    let _ = std::fs::remove_dir_all(&d);
}

/// Preferences written before ids, or beside another catalog, name people: here they are whoever has the name here.
#[test]
fn presets_of_another_library_mean_the_people_with_those_names() {
    let (mut s, d, a, _) = saved_library("ids-other");
    run(&mut s, "library.filter", json!({"people": ["Ann", "Bob"]}));
    run(&mut s, "filter.savePreset", json!({"name": "Both"}));
    let prefs = std::fs::read(d.join("lib/prefs.json")).unwrap();
    drop(s);
    // (another order of naming: other ids)
    let other = temp("ids-other2");
    let mut s = Session::new().with_fs();
    s.open_library(other.join("lib"), true).unwrap();
    set_regions(&mut s, a, vec![region(0.1, Some("Zoe")), region(0.4, Some("Bob"))]);
    s.close_library().unwrap();
    drop(s);
    std::fs::write(other.join("lib/prefs.json"), prefs).unwrap();
    let mut s = Session::new().with_fs();
    s.open_library(other.join("lib"), false).unwrap();
    let preset = s.filter_presets[0].filter.clone();
    assert_eq!((preset.people_shown(&s.catalog), s.catalog.count(&preset)), (vec!["Ann".to_string(), "Bob".to_string()], 1));
    run(&mut s, "faces.renamePerson", json!({"from": "Bob", "to": "Bo"}));
    s.persist().unwrap();
    assert_eq!(s.filter_presets[0].filter.people_shown(&s.catalog), ["Ann", "Bo"], "the name nobody has here is kept");
    drop(s);
    for d in [d, other] {
        let _ = std::fs::remove_dir_all(&d);
    }
}

/// Rules on a part of a name and `person:` in the search box are about the text: a rename can take photos out of them.
#[test]
fn text_rules_and_the_search_box_stay_text() {
    let (mut s, d, _, _) = saved_library("ids-text");
    let part = json!({"ruleSet": {"rules": [{"field": "person", "op": "contains", "value": "nn"}]}});
    run(&mut s, "album.createSmart", json!({"name": "Part", "rules": part}));
    run(&mut s, "library.filter", json!({"text": "person:ann"}));
    assert_eq!(finds(&mut s).iter().map(|(_, n)| *n).collect::<Vec<_>>(), [2, 2]);
    run(&mut s, "faces.renamePerson", json!({"from": "Ann", "to": "Ada"}));
    assert_eq!(finds(&mut s).iter().map(|(_, n)| *n).collect::<Vec<_>>(), [0, 0]);
    drop(s);
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn a_filter_in_an_answer_has_names_and_ids_and_can_be_sent_back() {
    let (mut s, d, _, _) = saved_library("ids-sent-back");
    let (ann, bob) = (id_of(&s, "Ann"), id_of(&s, "Bob"));
    let rules = json!({"rules": [{"field": "person", "op": "is", "value": "Ann"}]});
    run(&mut s, "library.filter", json!({"people": ["Ann", "Nobody"], "ruleSet": rules}));
    let answered = run(&mut s, "library.state", json!({}))["filter"].clone();
    assert_eq!((&answered["people"], &answered["personIds"]), (&json!(["Ann", "Nobody"]), &json!([ann, null])));
    assert_eq!((&answered["ruleSet"]["rules"][0]["value"], &answered["ruleSet"]["rules"][0]["personId"]), (&json!("Ann"), &json!(ann)));
    let before = s.filter.clone();
    run(&mut s, "library.filter", answered);
    assert_eq!(s.filter, before);
    // an id under a name's key, and a name and an id of two people, are refused and change nothing
    for wrong in [json!({"person": ann}), json!({"people": [ann]}), json!({"person": "Ann", "personId": bob})] {
        assert!(s.execute("library.filter", &wrong).is_err(), "{wrong}");
        assert_eq!(s.filter, before);
    }
    drop(s);
    let _ = std::fs::remove_dir_all(&d);
}
