//! Suspected Face Mistakes: the filter, search and smart album rule that find the photos with a named face that is probably wrong,
//! and `faces.suspects`, which lists those faces and why. The library is the one of the magnet faces: Ann has one odd face, which
//! attracts strangers.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use lightcraft_catalog::{AlbumId, PhotoId};
use serde_json::{Value, json};

use super::face_magnets::{Cast, cast};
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
