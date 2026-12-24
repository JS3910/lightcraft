//! Suspected Face Mistakes: the filter, search and smart album rule that find the photos with a named face that is probably wrong,
//! and `faces.suspects`, which lists those faces and why. One library is that of the magnet faces: Ann has one odd face, which
//! attracts strangers, and too few faces are named to say who lies among whose look-alikes. The other is that of the suggested
//! people, where enough are.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use lightcraft_catalog::{AlbumId, PhotoId};
use serde_json::{Value, json};

use super::face_magnets::{Cast, cast};
use super::face_setting::{mix, name};
use super::face_stacks::Key;
use super::face_suggested::Made;
use super::people_ids::{reopen, saved_library};
use crate::Session;

fn run(s: &mut Session, command: &str, p: Value) -> Value {
    s.execute(command, &p).unwrap_or_else(|e| panic!("{command}: {e}"))
}

fn places(r: &Value) -> Vec<(u64, u64)> {
    r["faces"].as_array().unwrap().iter().map(|f| (f["photo"].as_u64().unwrap(), f["index"].as_u64().unwrap())).collect()
}

fn why(r: &Value) -> (Value, Value) {
    (r["suspectFaces"]["complete"].clone(), r["suspectFaces"]["why"].clone())
}

/// [`cast`] with its faces compared, and where Ann's odd face is.
fn compared(test: &str) -> (Cast, PhotoId, usize) {
    let mut c = cast(test);
    let r = run(&mut c.s, "faces.suspects", json!({}));
    assert_eq!((r["ready"].clone(), r["complete"].clone(), r["why"].clone()), (json!(true), json!(true), json!(null)), "{r}");
    let (photo, index) = c.odd;
    (c, photo, index)
}

#[test]
fn the_filter_the_search_and_a_rule_find_the_photo_of_a_magnet_face() {
    let (mut c, photo, index) = compared("suspect-find");
    let s = &mut c.s;
    let r = run(s, "faces.suspects", json!({}));
    assert_eq!(places(&r), [(photo.0, index as u64)], "{r}");
    let face = &r["faces"][0];
    assert_eq!((face["person"].clone(), face["reasons"][0]["reason"].clone()), (json!("Ann"), json!("attractsStrangers")));
    assert!(face["reasons"][0]["text"].as_str().is_some_and(|t| t.contains("strangers")), "in words: {r}");
    // the filter, alone and with others
    let r = run(s, "library.filter", json!({"suspectFaces": true}));
    assert_eq!((r["count"].clone(), why(&r)), (json!(1), (json!(true), json!(null))), "{r}");
    assert_eq!(s.visible(), [photo]);
    let chips = crate::filter_chips(&s.filter, &s.catalog);
    assert_eq!(chips.len(), 1);
    assert_eq!(run(s, "library.filter", json!({"person": "Ann"}))["count"], 1);
    assert_eq!(run(s, "library.filter", json!({"person": "Nobody"}))["count"], 0);
    assert_eq!(run(s, "library.filter", json!({"person": null}))["count"], 1);
    run(s, "library.filter", chips[0].clear.clone());
    assert_eq!(s.filter, Default::default(), "the chip takes it off");
    // the search
    assert_eq!(run(s, "library.filter", json!({"text": "faces:suspect"}))["count"], 1);
    assert_eq!(run(s, "library.filter", json!({"text": "faces:suspect person:ann"}))["count"], 1);
    // a smart album counts them, and another album that tests it follows
    let rule = |op: &str, n: u32| json!({"ruleSet": {"match": "all", "rules": [{"field": "suspectFaces", "op": op, "value": n}]}});
    let r = run(s, "album.createSmart", json!({"name": "Check", "rules": rule("gt", 0)}));
    assert_eq!((r["count"].clone(), why(&r).0), (json!(1), json!(true)), "{r}");
    let all = s.catalog.photos().count();
    assert_eq!(run(s, "album.createSmart", json!({"name": "Fine", "rules": rule("is", 0)}))["count"], all - 1);
    assert_eq!(run(s, "album.createSmart", json!({"name": "Two", "rules": rule("gt", 1)}))["count"], 0);
    let nested = json!({"ruleSet": {"match": "all", "rules": [{"field": "album", "op": "is", "value": r["id"]}]}});
    let r = run(s, "album.createSmart", json!({"name": "Nested", "rules": nested}));
    assert_eq!((r["count"].clone(), why(&r).0), (json!(1), json!(true)), "{r}");
    // any other filter has nothing to say about it
    assert_eq!(run(s, "library.filter", json!({"text": "", "unnamedFaces": true}))["suspectFaces"], json!(null));
    let _ = std::fs::remove_dir_all(&c.dir);
}

/// Name it as somebody else and it is one until the faces are compared again; clear its name, remove or change its box and it is
/// none at once. The view shown follows without being asked for again.
#[test]
fn a_corrected_face_leaves_the_view_and_undo_brings_it_back() {
    let (mut c, photo, index) = compared("suspect-corrected");
    let s = &mut c.s;
    run(s, "library.filter", json!({"suspectFaces": true}));
    let corrections = [
        ("faces.setName", json!({"id": photo.0, "index": index, "name": "Eve"})),
        ("faces.setName", json!({"id": photo.0, "index": index, "name": null})),
        ("photo.removeRegion", json!({"id": photo.0, "index": index})),
    ];
    for (command, p) in corrections {
        assert_eq!(s.visible(), [photo], "before {command}");
        run(s, command, p.clone());
        run(s, "faces.suspects", json!({}));
        assert!(s.visible().is_empty(), "{command} {p}");
        run(s, "edit.undo", json!({}));
        run(s, "faces.suspects", json!({}));
    }
    // a box drawn anew has to be looked at again before anything can be said of the face
    let rect = json!({"x0": 0.6, "y0": 0.6, "x1": 0.9, "y1": 0.9});
    run(s, "photo.setRegion", json!({"id": photo.0, "index": index, "rect": rect}));
    assert!(s.visible().is_empty());
    let r = run(s, "library.state", json!({}));
    assert_eq!(why(&r).0, json!(false), "{r}");
    let _ = std::fs::remove_dir_all(&c.dir);
}

#[test]
fn without_a_finished_comparison_the_answers_say_what_is_missing() {
    let mut c = cast("suspect-unfinished");
    let hold = Arc::new(AtomicBool::new(true));
    c.s.faces.arrange.hold = Some(hold.clone());
    let s = &mut c.s;
    let fine = json!({"ruleSet": {"match": "all", "rules": [{"field": "suspectFaces", "op": "is", "value": 0}]}});
    let r = run(s, "library.filter", json!({"suspectFaces": true}));
    assert_eq!((r["count"].clone(), why(&r)), (json!(0), (json!(false), json!("comparing"))), "{r}");
    let r = run(s, "album.createSmart", json!({"name": "Fine", "rules": fine}));
    assert_eq!((r["count"].clone(), why(&r).1), (json!(0), json!("comparing")), "no photo is said to have none: {r}");
    let album = AlbumId(r["id"].as_u64().unwrap());
    // it was started in the background, and the window that keeps calling the pump sees the photo come in
    hold.store(false, Ordering::Relaxed);
    let until = std::time::Instant::now() + std::time::Duration::from_secs(60);
    while s.visible().is_empty() && std::time::Instant::now() < until {
        run(s, "faces.pump", json!({"pace": "pause"}));
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    assert_eq!(s.visible(), [c.odd.0]);
    assert!(s.catalog.album_count(album) > 0);
    // switched off, nothing is known any more
    run(s, "faces.enable", json!({"enabled": false}));
    for r in [run(s, "library.state", json!({})), run(s, "catalog.query", json!({"filter": {"text": "faces:suspect"}}))] {
        assert_eq!(why(&r), (json!(false), json!("recognitionOff")), "{r}");
        assert!(r["suspectFaces"]["message"].as_str().is_some_and(|m| m.contains("off")), "{r}");
    }
    assert!(s.visible().is_empty());
    let r = run(s, "faces.suspects", json!({}));
    assert_eq!((r["ready"].clone(), r["why"].clone(), r["faces"].clone()), (json!(false), json!("recognitionOff"), json!([])), "{r}");
    let _ = std::fs::remove_dir_all(&c.dir);
}

#[test]
fn a_cancelled_comparison_is_said_and_made_when_the_filter_is_chosen_again() {
    let mut c = cast("suspect-cancelled");
    let hold = Arc::new(AtomicBool::new(true));
    c.s.faces.arrange.hold = Some(hold.clone());
    let s = &mut c.s;
    run(s, "library.filter", json!({"suspectFaces": true}));
    let rows = run(s, "activity.list", json!({}));
    let row = rows["tasks"].as_array().unwrap().iter().find(|t| t["kind"] == "faceOrder").expect("it has a row").clone();
    run(s, "activity.cancel", json!({"id": row["id"]}));
    let until = std::time::Instant::now() + std::time::Duration::from_secs(60);
    while why(&run(s, "library.state", json!({}))).1 == "comparing" && std::time::Instant::now() < until {
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    assert_eq!(why(&run(s, "library.state", json!({}))).1, "stopped", "not started again behind the user's back");
    run(s, "library.filter", json!({"suspectFaces": false}));
    assert_eq!(why(&run(s, "library.filter", json!({"suspectFaces": true}))).1, "comparing");
    hold.store(false, Ordering::Relaxed);
    let _ = std::fs::remove_dir_all(&c.dir);
}

/// The suspects, each with its reasons: the reason, and whom it names (null for the one that names nobody).
fn reasons(r: &Value) -> Vec<(Key, Vec<(Value, Value)>)> {
    let of = |f: &Value| f["reasons"].as_array().unwrap().iter().map(|x| (x["reason"].clone(), x["person"].clone())).collect();
    let mut found: Vec<_> = places(r).into_iter().zip(r["faces"].as_array().unwrap().iter().map(of)).collect();
    found.sort_by_key(|(at, _)| *at);
    found
}

fn among(person: usize) -> (Value, Value) {
    (json!("amongOthers"), json!(name(person)))
}

fn complete(s: &mut Session) -> Value {
    let r = run(s, "faces.suspects", json!({}));
    assert_eq!((r["ready"].clone(), r["complete"].clone()), (json!(true), json!(true)), "{r}");
    r
}

/// Keep asking for the state, as a window does, until `why` is another.
fn while_why(s: &mut Session, waiting: &str) -> Value {
    let until = std::time::Instant::now() + std::time::Duration::from_secs(60);
    loop {
        let r = run(s, "library.state", json!({}));
        if why(&r).1 != waiting {
            return r;
        }
        assert!(std::time::Instant::now() < until, "still {waiting}");
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
}

/// Everybody is named here: the names are compared all the same.
#[test]
fn a_face_named_as_another_than_its_look_alikes_is_a_suspect_until_the_name_is_corrected() {
    let mut m = Made::new("suspect-among");
    let look = m.people[0].clone();
    let v = m.picture(&look, 0.6);
    let wrong = m.put(3, Some(&name(1)), v);
    m.done();
    let r = complete(&mut m.s);
    assert_eq!(reasons(&r), [(wrong, vec![among(0)])], "{r}");
    assert!(r["faces"][0]["reasons"][0]["text"].as_str().is_some_and(|t| t.contains(&name(0))), "in words: {r}");
    let r = run(&mut m.s, "library.filter", json!({"suspectFaces": true}));
    assert_eq!((r["count"].clone(), why(&r).0), (json!(1), json!(true)), "{r}");
    assert_eq!(m.s.visible(), [PhotoId(wrong.0)]);
    // renamed, before anything is compared again
    let hold = Arc::new(AtomicBool::new(true));
    m.s.faces.arrange.hold = Some(hold.clone());
    run(&mut m.s, "faces.renamePerson", json!({"from": name(0), "to": "Zoe"}));
    let r = run(&mut m.s, "faces.suspects", json!({"wait": false}));
    assert_eq!(reasons(&r), [(wrong, vec![(json!("amongOthers"), json!("Zoe"))])], "{r}");
    assert!(r["faces"][0]["reasons"][0]["text"].as_str().is_some_and(|t| t.contains("Zoe")), "{r}");
    hold.store(false, Ordering::Relaxed);
    let r = complete(&mut m.s);
    assert_eq!(reasons(&r), [(wrong, vec![(json!("amongOthers"), json!("Zoe"))])], "{r}");
    // corrected
    run(&mut m.s, "faces.setName", json!({"id": wrong.0, "index": wrong.1, "name": "Zoe"}));
    assert_eq!(reasons(&complete(&mut m.s)), []);
    assert!(m.s.visible().is_empty());
    m.end();
}

#[test]
fn when_people_tie_for_the_most_names_all_of_them_are_suspects_and_a_small_group_says_nothing() {
    let mut m = Made::new("suspect-tie");
    let (big, small) = (m.rng.unit(), m.rng.unit());
    m.unnamed(&big, 20, 0.5);
    m.unnamed(&small, 10, 0.5);
    let mut named = |look: &[f32], photo: usize, person: usize| {
        let v = m.picture(look, 0.5);
        m.put(photo, Some(&name(person)), v)
    };
    let mut tied = vec![(named(&big, 0, 2), vec![among(3)]), (named(&big, 1, 3), vec![among(2)])];
    tied.sort_by_key(|(at, _)| *at);
    named(&small, 2, 4);
    named(&small, 3, 5);
    m.done();
    let r = complete(&mut m.s);
    assert_eq!(reasons(&r), tied, "{r}");
    m.end();
}

/// Somebody unnamed, whom a face of the first person looks like and one of the second person too, which makes both of them magnets.
/// Where the two are.
fn both(test: &str) -> (Made, Key, Key) {
    let mut m = Made::new(test);
    let (first, stranger) = (m.people[0].clone(), m.rng.unit());
    m.unnamed(&mix(&[(&stranger, 1.0), (&first, 0.2)]), 30, 0.3);
    let one = m.put(0, Some(&name(0)), mix(&[(&stranger, 1.0), (&first, 0.15)]));
    let v = m.picture(&stranger, 0.3);
    let two = m.put(1, Some(&name(1)), v);
    m.done();
    (m, one, two)
}

fn is_magnet() -> (Value, Value) {
    (json!("attractsStrangers"), json!(null))
}

#[test]
fn a_face_with_both_reasons_is_listed_once_with_both() {
    let (mut m, first, second) = both("suspect-both");
    let r = complete(&mut m.s);
    assert_eq!(reasons(&r), [(first, vec![is_magnet(), among(1)]), (second, vec![is_magnet(), among(0)])], "{r}");
    m.end();
}

#[test]
fn until_the_look_alikes_are_gathered_the_magnets_show_and_the_answer_says_it_is_not_whole() {
    let (mut m, first, second) = both("suspect-gathering");
    let hold = Arc::new(AtomicBool::new(true));
    m.s.faces.arrange.gathering.hold = Some(hold.clone());
    run(&mut m.s, "library.filter", json!({"suspectFaces": true}));
    let until = std::time::Instant::now() + std::time::Duration::from_secs(60);
    let row = loop {
        run(&mut m.s, "library.state", json!({}));
        let rows = run(&mut m.s, "activity.list", json!({}));
        if let Some(row) = rows["tasks"].as_array().unwrap().iter().find(|t| t["kind"] == "faceGather") {
            break row.clone();
        }
        assert!(std::time::Instant::now() < until, "never gathered: {rows}");
        std::thread::sleep(std::time::Duration::from_millis(5));
    };
    let r = run(&mut m.s, "faces.suspects", json!({"wait": false}));
    assert_eq!((r["complete"].clone(), r["why"].clone()), (json!(false), json!("comparing")), "{r}");
    assert_eq!(reasons(&r), [(first, vec![is_magnet()]), (second, vec![is_magnet()])], "{r}");
    assert_eq!(m.s.visible().len(), 2);
    // cancelled
    run(&mut m.s, "activity.cancel", json!({"id": row["id"]}));
    let r = while_why(&mut m.s, "comparing");
    assert_eq!(why(&r), (json!(false), json!("stopped")), "{r}");
    assert_eq!(why(&while_why(&mut m.s, "comparing")).1, "stopped", "not started again behind the user's back");
    // chosen again
    hold.store(false, Ordering::Relaxed);
    run(&mut m.s, "library.filter", json!({"suspectFaces": false}));
    run(&mut m.s, "library.filter", json!({"suspectFaces": true}));
    let r = while_why(&mut m.s, "comparing");
    assert_eq!(why(&r), (json!(true), json!(null)), "{r}");
    let r = run(&mut m.s, "faces.suspects", json!({"wait": false}));
    assert_eq!(reasons(&r), [(first, vec![is_magnet(), among(1)]), (second, vec![is_magnet(), among(0)])], "{r}");
    m.end();
}

/// What was found is no part of the library: it is neither written nor makes two catalogs differ.
#[test]
fn nothing_of_it_is_saved() {
    let (c, _, _) = compared("suspect-saved");
    let snapshot = c.s.catalog.to_snapshot();
    assert!(c.s.catalog.suspects().is_known());
    let mut without = c.s.catalog.clone();
    without.set_suspects(None, None);
    assert_eq!(without.to_snapshot(), snapshot);
    assert_eq!(without, c.s.catalog);
    let _ = std::fs::remove_dir_all(&c.dir);
}

/// Beside a person, who is saved another way than they are held: the filter a command answers with can be sent back as it is,
/// and a preset and a smart album still ask for suspect faces when the library is opened again.
#[test]
fn the_filter_survives_an_answer_sent_back_a_preset_and_a_reopened_library() {
    let (mut s, d, _, _) = saved_library("suspect-kept");
    let rules = json!({"rules": [{"field": "suspectFaces", "op": "gt", "value": 0}, {"field": "person", "op": "is", "value": "Ann"}]});
    run(&mut s, "library.filter", json!({"suspectFaces": true, "person": "Ann", "ruleSet": rules}));
    let made = s.filter.clone();
    let answered = run(&mut s, "library.state", json!({}))["filter"].clone();
    run(&mut s, "library.filter", json!({"suspectFaces": false, "person": null, "ruleSet": null}));
    assert!(!s.filter.tests_suspect_faces());
    run(&mut s, "library.filter", answered);
    assert_eq!(s.filter, made);
    run(&mut s, "filter.savePreset", json!({"name": "Check"}));
    run(&mut s, "album.createSmart", json!({"name": "Check"}));
    let mut s = reopen(s, &d);
    let album = s.catalog.albums().find(|a| a.is_smart()).unwrap().smart.as_deref().unwrap().clone();
    assert!(album.suspect_faces && album.rule_set == made.rule_set, "{album:?}");
    let answer = run(&mut s, "filter.applyPreset", json!({"name": "Check"}));
    assert_eq!(s.filter, made);
    assert_eq!(why(&answer).0, json!(false), "recognition is off here, and it says so: {answer}");
    drop(s);
    let _ = std::fs::remove_dir_all(&d);
}
