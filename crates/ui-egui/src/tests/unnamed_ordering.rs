//! The Unnamed faces are asked for without waiting for the order (`faces.unnamed` with `wait: false`): the window asks again
//! when the engine took in a result of the thread that puts them in order, not on every frame, and with no list on screen
//! and an order that is not final it shows a status instead of tiles. The engine is the real one, with a tiny recognition
//! model and a run that a test can hold.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use lightcraft_catalog::PhotoId;
use serde_json::json;

use super::unnamed_tiles::{people, region, set_regions, step};
use crate::headless::Headless;
use crate::panels::unnamed::{Unnamed, faces};
use crate::{LightcraftApp, Services};

const T: Duration = Duration::from_secs(20);

fn widgets(h: &mut Headless, filter: &str) -> usize {
    let r = h.request("ui.widgets", json!({"filter": filter}), T);
    r["result"].as_array().map_or(0, Vec::len)
}

#[test]
fn the_list_is_asked_again_when_a_result_was_taken_in_and_not_on_every_frame() {
    let (mut h, _) = people();
    let first = faces(&mut h.app, 0.0);
    for _ in 0..10 {
        step(&mut h);
    }
    assert!(Arc::ptr_eq(&first, &faces(&mut h.app, 0.1)), "nothing changed: the same list, not asked again");
    h.app.caches.faces_orders_done += 1;
    let second = faces(&mut h.app, 0.2);
    assert!(!Arc::ptr_eq(&first, &second), "a result was taken in: asked again");
    assert!(Arc::ptr_eq(&second, &faces(&mut h.app, 0.3)), "and only once for it");
}

/// A unit vector of 64 numbers with the given parts (the dimension of the tiny test model).
pub(super) fn unit(parts: &[(usize, f32)]) -> Vec<f32> {
    let mut v = vec![0.0f32; 64];
    for (i, x) in parts {
        v[*i] = *x;
    }
    let n = v.iter().map(|x| x * x).sum::<f32>().sqrt();
    v.iter().map(|x| x / n).collect()
}

/// [`people`] with face recognition on (a tiny model) and every face embedded, as a scan would leave them: photo 0 has Ann Lee
/// and a face that looks like her, photo 1 two faces and photo 2 one face that look like nobody named. The People view is not
/// open yet. The runs that put the unnamed faces in order are held while the returned flag is set.
pub(super) fn recognising(name: &str) -> (Headless, [PhotoId; 3], Arc<AtomicBool>, std::path::PathBuf) {
    let dir = std::env::temp_dir().join(format!("lc-unnamed-ordering-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("models")).unwrap();
    std::fs::write(dir.join("models").join("settings.json"), br#"{"cpuOnly":true}"#).unwrap();
    let mut session = lightcraft_engine::Session::with_demo();
    session.face_models_dir = Some(dir.join("models"));
    let model = dir.join("tiny64.onnx");
    std::fs::write(&model, lightcraft_faces::synthetic::tiny_embedder_model(64)).unwrap();
    let installed = session.execute("faces.models.install", &json!({"path": model.to_string_lossy(), "acknowledged": true})).unwrap();
    session.execute("faces.models.select", &json!({"id": installed["installed"]["id"]})).unwrap();
    session.execute("faces.index", &json!({"budgetMs": 0})).unwrap();
    let hold = Arc::new(AtomicBool::new(false));
    session.test_hold_face_order(Some(hold.clone()));
    let services = Services { png: None, write_shared: Some(Arc::new(|_: &str, _: &[u8]| Ok(()))), ..Default::default() };
    let mut h = Headless::new(LightcraftApp::new(session, services), [1400.0, 900.0], 1.0);
    h.settle(T);
    let ids: Vec<PhotoId> = h.app.session.catalog.photos().map(|p| p.id).take(3).collect();
    set_regions(&mut h, ids[0], vec![region(0.1, Some("Ann Lee")), region(0.5, None)]);
    set_regions(&mut h, ids[1], vec![region(0.3, None), region(0.6, None)]);
    set_regions(&mut h, ids[2], vec![region(0.3, None)]);
    let put = |h: &mut Headless, id: PhotoId, x: f64, v: Vec<f32>| h.app.session.test_face_embedding(id, &region(x, None).rect, v);
    put(&mut h, ids[0], 0.1, unit(&[(0, 1.0)]));
    put(&mut h, ids[0], 0.5, unit(&[(0, 0.97), (3, 0.2)]));
    put(&mut h, ids[1], 0.3, unit(&[(5, 1.0)]));
    // (alike, but not nearly enough to be one stack)
    put(&mut h, ids[1], 0.6, unit(&[(5, 0.6), (8, 0.8)]));
    put(&mut h, ids[2], 0.3, unit(&[(6, 1.0)]));
    (h, [ids[0], ids[1], ids[2]], hold, dir)
}

/// The faces of the list on screen, in order, as (photo, index).
fn shown(h: &Headless) -> Vec<(u64, usize)> {
    h.app.caches.unnamed.as_ref().map_or_else(Vec::new, |(_, l)| l.faces.iter().map(|f| (f.photo, f.index)).collect())
}

/// Wait (without drawing frames) until the run that was held has ended: its row is gone and its result is sent.
fn run_ended(h: &mut Headless) {
    let until = Instant::now() + Duration::from_secs(30);
    while Instant::now() < until {
        let rows = h.app.session.execute("activity.list", &json!({})).unwrap();
        if rows["tasks"].as_array().unwrap().iter().all(|t| t["kind"] != "faceOrder") {
            std::thread::sleep(Duration::from_millis(50));
            return;
        }
        std::thread::sleep(Duration::from_millis(2));
    }
    panic!("the run never ended");
}

/// Draw frames, with no input, until `done`: how many it took (at most `most`).
fn frames_until(h: &mut Headless, most: usize, done: impl Fn(&Headless) -> bool) -> Option<usize> {
    (0..most).find(|_| {
        h.step();
        done(h)
    })
}

/// Whether the list was asked for after the last order that came in.
fn up_to_date(h: &Headless) -> bool {
    h.app.caches.unnamed.as_ref().is_some_and(|(asked, _)| asked.orders_done == h.app.caches.faces_orders_done)
}

#[test]
fn opening_the_view_shows_a_status_until_the_order_is_complete_then_the_tiles_without_any_input() {
    let (mut h, [p0, _, _], hold, dir) = recognising("open");
    hold.store(true, Ordering::Relaxed);
    h.request("ui.set", json!({"view": "people"}), T);
    for _ in 0..6 {
        h.step();
    }
    assert_eq!(widgets(&mut h, "unnamed-face:"), 0, "no tiles that would jump when the order comes in");
    assert_eq!(widgets(&mut h, "unnamed:status"), 1, "a status instead");
    assert_eq!(widgets(&mut h, "unnamed:selectAll"), 0);
    let list = h.app.caches.unnamed.as_ref().map(|(_, l)| l.clone()).expect("the list was asked for");
    assert!(list.ordering && list.faces.is_empty() && list.total == 4, "{list:?}");
    // the run ends. Nothing is touched; the window takes the result in by itself, within a few frames (it looks every 50 ms
    // while an order is being worked out, not every second or every five)
    hold.store(false, Ordering::Relaxed);
    run_ended(&mut h);
    let frames = frames_until(&mut h, 20, |h| !shown(h).is_empty());
    assert!(frames.is_some(), "the tiles never replaced the status ({} frames)", 20);
    h.settle(T);
    assert!(up_to_date(&h), "the list is the one for the result that came in");
    let order = shown(&h);
    assert_eq!(order.len(), 4);
    assert_eq!(order[0], (p0.0, 1), "the face that looks like Ann Lee comes first: {order:?}");
    assert!(widgets(&mut h, "unnamed-face:") > 0 && widgets(&mut h, "unnamed:status") == 0);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_naming_while_the_order_is_worked_out_removes_the_tile_and_moves_the_rest_up_and_the_result_is_merged() {
    let (mut h, [p0, p1, _], hold, dir) = recognising("naming");
    h.request("ui.set", json!({"view": "people"}), T);
    assert!(frames_until(&mut h, 400, |h| h.app.caches.unnamed.as_ref().is_some_and(|(_, l)| !l.faces.is_empty() && !l.ordering)).is_some());
    h.settle(T);
    let before = shown(&h);
    assert_eq!(before.len(), 4);
    // a face is named while the next run is held: its tile goes at once and the tiles after it each move up one place
    hold.store(true, Ordering::Relaxed);
    h.app.session.execute("faces.setName", &json!({"id": p1.0, "index": 0, "name": "Ann Lee"})).unwrap();
    for _ in 0..6 {
        h.step();
    }
    let mut expect = before.clone();
    expect.retain(|k| *k != (p1.0, 0));
    assert_eq!(shown(&h), expect, "the tile left and nothing else moved");
    assert!(h.app.caches.unnamed.as_ref().is_some_and(|(_, l)| l.ordering && !l.faces.is_empty()), "the best order there is, still being worked out");
    assert_eq!(widgets(&mut h, "unnamed:status"), 0, "tiles are on screen: no status");
    hold.store(false, Ordering::Relaxed);
    run_ended(&mut h);
    assert!(frames_until(&mut h, 20, |h| h.app.caches.unnamed.as_ref().is_some_and(|(_, l)| !l.ordering)).is_some(), "the result was not taken in");
    h.settle(T);
    assert!(up_to_date(&h));
    let mut now = shown(&h);
    assert_eq!(now.len(), 3, "{now:?}");
    now.sort();
    expect.sort();
    assert_eq!(now, expect, "the same faces");
    assert!(shown(&h).contains(&(p0.0, 1)));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn with_no_list_on_screen_and_an_order_that_is_not_final_the_section_shows_no_tiles() {
    let (mut h, _) = people();
    assert!(widgets(&mut h, "unnamed-face:") > 0, "tiles when the order is final");
    // a list that is only a status (what the first answer is while the order is worked out and nothing is on screen)
    let waiting = Unnamed { total: 4, ordering: true, ready: true, ..Default::default() };
    let asked = crate::panels::unnamed::Asked::now(&h.app, f64::MAX);
    h.app.caches.unnamed = Some((asked, Arc::new(waiting)));
    step(&mut h);
    assert_eq!(widgets(&mut h, "unnamed-face:"), 0);
    assert_eq!(widgets(&mut h, "unnamed:selectAll"), 0);
    assert_eq!(widgets(&mut h, "unnamed:status"), 1, "the status is drawn");
}

#[test]
fn with_nobody_named_yet_the_status_comes_first_not_the_empty_view_then_the_tiles() {
    let (mut h, [p0, _, _], hold, dir) = recognising("nobody");
    // nobody is named: the first face of photo 0 is not
    set_regions(&mut h, p0, vec![region(0.1, None), region(0.5, None)]);
    hold.store(true, Ordering::Relaxed);
    h.request("ui.set", json!({"view": "people"}), T);
    for _ in 0..6 {
        h.step();
    }
    assert_eq!(widgets(&mut h, "unnamed:status"), 1, "the status is drawn (the empty view draws no section at all)");
    assert_eq!(widgets(&mut h, "unnamed-face:"), 0);
    hold.store(false, Ordering::Relaxed);
    run_ended(&mut h);
    assert!(frames_until(&mut h, 40, |h| !shown(h).is_empty()).is_some(), "the tiles never came");
    h.settle(T);
    // (the two faces of photo 0 are so alike that they are one stack: four tiles for five faces)
    assert_eq!((widgets(&mut h, "unnamed:status"), shown(&h).len()), (0, 4));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn two_faces_the_engine_stacks_are_one_tile_with_a_count_and_naming_it_names_both_in_one_step() {
    let (mut h, [p0, _, _], _hold, dir) = recognising("stack");
    // nobody is named: the two faces of photo 0 (0.97 alike) are one stack once the run is done, shown by one of them
    set_regions(&mut h, p0, vec![region(0.1, None), region(0.5, None)]);
    h.request("ui.set", json!({"view": "people"}), T);
    assert!(frames_until(&mut h, 400, |h| !shown(h).is_empty()).is_some(), "the tiles never came");
    h.settle(T);
    let list = h.app.caches.unnamed.as_ref().map(|(_, l)| l.clone()).unwrap();
    assert_eq!((list.faces.len(), list.face_count(), list.total), (4, 5, 5), "{list:?}");
    let stack = list.faces.iter().find(|f| f.is_stack()).expect("the stack").clone();
    assert_eq!(stack.count(), 2);
    assert_eq!(widgets(&mut h, "unnamed-stack-count:"), 1, "one count badge, on the stack");
    assert_eq!(widgets(&mut h, "unnamed-face:"), 4, "the stack and the three faces that stack with nothing");
    // type a name on the stack's strip
    let undo = h.app.session.undo.len();
    let strip = format!("unnamed-name:{}:{}", stack.photo, stack.index);
    assert_eq!(h.request("ui.clickWidget", json!({"id": strip}), T)["ok"], true);
    step(&mut h);
    assert_eq!(h.request("ui.text", json!({"text": "Zed Q"}), T)["ok"], true);
    assert_eq!(h.request("ui.key", json!({"key": "enter"}), T)["ok"], true);
    step(&mut h);
    let names: Vec<Option<String>> = h.app.session.catalog.photo(p0).unwrap().meta.regions.iter().map(|r| r.name.clone()).collect();
    assert_eq!(names, vec![Some("Zed Q".to_string()), Some("Zed Q".to_string())], "both faces of the stack");
    assert_eq!(h.app.session.undo.len(), undo + 1, "one undo step");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn an_empty_list_on_screen_is_not_a_list_to_keep_places_in_when_the_first_faces_arrive_half_ordered() {
    let (mut h, ids, hold, dir) = recognising("empty-first");
    for id in ids {
        set_regions(&mut h, id, Vec::new());
    }
    h.request("ui.set", json!({"view": "people"}), T);
    h.settle(T);
    let empty = h.app.caches.unnamed.as_ref().map(|(_, l)| l.clone()).expect("asked");
    assert!(empty.faces.is_empty() && empty.complete && empty.total == 0, "{empty:?}");
    // the scan finds faces while the run for them is held
    hold.store(true, Ordering::Relaxed);
    set_regions(&mut h, ids[1], vec![region(0.3, None), region(0.6, None)]);
    h.app.session.test_face_embedding(ids[1], &region(0.3, None).rect, unit(&[(5, 1.0)]));
    h.app.session.test_face_embedding(ids[1], &region(0.6, None).rect, unit(&[(5, 0.99), (7, 0.1)]));
    for _ in 0..6 {
        h.step();
    }
    assert_eq!(widgets(&mut h, "unnamed-face:"), 0, "no tiles in an order that is half done");
    assert_eq!(widgets(&mut h, "unnamed:status"), 1);
    hold.store(false, Ordering::Relaxed);
    run_ended(&mut h);
    assert!(frames_until(&mut h, 40, |h| !shown(h).is_empty()).is_some());
    let _ = std::fs::remove_dir_all(&dir);
}

/// The list on screen (or the status), as the window last asked for it.
fn list(h: &Headless) -> Arc<Unnamed> {
    h.app.caches.unnamed.as_ref().map(|(_, l)| l.clone()).expect("the list was asked for")
}

/// Cancel the run that puts the faces in order (its row's ✕), let it end, and draw frames until the window shows the stop.
fn cancel_the_run(h: &mut Headless, hold: &AtomicBool) {
    let rows = h.app.session.execute("activity.list", &json!({})).unwrap();
    let id = rows["tasks"].as_array().unwrap().iter().find(|t| t["kind"] == "faceOrder").expect("a run is going")["id"].as_u64().unwrap();
    h.app.session.activity.cancel(id).unwrap();
    hold.store(false, Ordering::Relaxed);
    run_ended(h);
    assert!(frames_until(h, 40, |h| list(h).stopped).is_some(), "the window never showed the stop: {:?}", list(h));
}

#[test]
fn a_stopped_order_with_no_list_on_screen_says_so_and_put_in_order_again_brings_the_tiles() {
    let (mut h, [p0, _, _], hold, dir) = recognising("stopped");
    hold.store(true, Ordering::Relaxed);
    h.request("ui.set", json!({"view": "people"}), T);
    for _ in 0..6 {
        h.step();
    }
    assert_eq!(widgets(&mut h, "unnamed:status"), 1);
    cancel_the_run(&mut h, &hold);
    // a status that says the order was stopped, with the button, and no tiles of a half order
    for _ in 0..20 {
        h.step();
    }
    let stopped = list(&h);
    assert!(stopped.stopped && !stopped.ordering && !stopped.complete && stopped.faces.is_empty(), "{stopped:?}");
    assert_eq!(widgets(&mut h, "unnamed:status"), 1);
    assert_eq!(widgets(&mut h, "unnamed:restart"), 1, "Compare again is offered");
    assert_eq!(widgets(&mut h, "unnamed-face:"), 0);
    // nothing starts the run again by itself
    let rows = h.app.session.execute("activity.list", &json!({})).unwrap();
    assert!(rows["tasks"].as_array().unwrap().iter().all(|t| t["kind"] != "faceOrder"), "{rows}");
    // the button starts it, and the tiles come in the finished order
    assert_eq!(h.request("ui.clickWidget", json!({"id": "unnamed:restart"}), T)["ok"], true);
    assert!(frames_until(&mut h, 400, |h| !shown(h).is_empty()).is_some(), "the tiles never came: {:?}", list(&h));
    h.settle(T);
    let done = list(&h);
    assert!(done.complete && !done.stopped && !done.ordering, "{done:?}");
    assert_eq!(shown(&h)[0], (p0.0, 1), "the face that looks like Ann Lee comes first");
    assert_eq!((widgets(&mut h, "unnamed:status"), widgets(&mut h, "unnamed:restart")), (0, 0));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_stopped_order_with_tiles_on_screen_keeps_them_says_so_and_put_in_order_again_finishes_it() {
    let (mut h, [_, p1, _], hold, dir) = recognising("stopped-tiles");
    h.request("ui.set", json!({"view": "people"}), T);
    assert!(frames_until(&mut h, 400, |h| h.app.caches.unnamed.as_ref().is_some_and(|(_, l)| !l.faces.is_empty() && !l.ordering)).is_some());
    h.settle(T);
    // a naming starts a run, which is held and then cancelled
    hold.store(true, Ordering::Relaxed);
    h.app.session.execute("faces.setName", &json!({"id": p1.0, "index": 0, "name": "Ann Lee"})).unwrap();
    for _ in 0..6 {
        h.step();
    }
    let before = shown(&h);
    assert_eq!(before.len(), 3);
    cancel_the_run(&mut h, &hold);
    for _ in 0..20 {
        h.step();
    }
    assert_eq!(shown(&h), before, "the tiles stay where they were");
    assert_eq!(widgets(&mut h, "unnamed:status"), 0, "tiles are on screen: no status");
    assert_eq!(widgets(&mut h, "unnamed:restart"), 1, "Compare again is offered beside the tiles");
    assert_eq!(h.request("ui.clickWidget", json!({"id": "unnamed:restart"}), T)["ok"], true);
    assert!(
        frames_until(&mut h, 400, |h| h.app.caches.unnamed.as_ref().is_some_and(|(_, l)| l.complete && !l.ordering)).is_some(),
        "the order was never finished: {:?}",
        list(&h)
    );
    h.settle(T);
    assert_eq!(widgets(&mut h, "unnamed:restart"), 0);
    let (mut now, mut expect) = (shown(&h), before);
    now.sort();
    expect.sort();
    assert_eq!(now, expect, "the same faces");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn while_the_scan_keeps_finding_faces_a_result_taken_in_does_not_start_the_next_run_before_the_refresh() {
    let (mut h, ids, _hold, dir) = recognising("scan-refresh");
    // five boxes the scan has not embedded yet
    let boxes: Vec<_> = (0..5).map(|i| region(0.02 + 0.07 * f64::from(i), None)).collect();
    let mut regions = vec![region(0.3, None)];
    regions.extend(boxes.iter().cloned());
    set_regions(&mut h, ids[2], regions);
    let pump = |h: &mut Headless| {
        let v = h.app.session.execute("faces.pump", &json!({})).unwrap();
        h.app.caches.faces_orders_done = v["ordersDone"].as_u64().unwrap_or(0);
    };
    h.app.caches.faces_pending = 1;
    // the first ask starts a run; it ends and its result is taken in
    let status = faces(&mut h.app, 0.0);
    assert!(status.ordering && status.faces.is_empty(), "{status:?}");
    run_ended(&mut h);
    pump(&mut h);
    let taken = h.app.caches.faces_orders_done;
    assert!(taken > 0);
    // a status asks again at once when the result came in, whatever the scan has learned meanwhile
    h.app.caches.faces_indexed += 1;
    let first = faces(&mut h.app, 0.5);
    assert!(first.complete && !first.faces.is_empty(), "{first:?}");
    for (i, b) in boxes.iter().enumerate() {
        // the scan embeds one more face every second (the catalog does not change)
        h.app.session.test_face_embedding(ids[2], &b.rect, unit(&[(10 + i, 1.0)]));
        h.app.caches.faces_indexed += 1;
        let again = faces(&mut h.app, 1.0 + i as f64);
        assert!(Arc::ptr_eq(&first, &again), "asked again after {i} seconds although the result came in and the scan is still finding faces");
        run_ended(&mut h);
        pump(&mut h);
        assert_eq!(h.app.caches.faces_orders_done, taken, "no run was started");
    }
    let later = faces(&mut h.app, 12.0);
    assert!(!Arc::ptr_eq(&first, &later), "after the refresh it is asked for again");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_loupe_shows_what_a_stack_is_suggested_when_the_order_is_there() {
    let (mut h, [photo, other, _], hold, dir) = recognising("together");
    // two near-identical faces: by itself only the first looks enough like Ann, together they do (a name takes a score of 0.45)
    let ids: Vec<PhotoId> = h.app.session.catalog.photos().map(|p| p.id).collect();
    for id in ids {
        set_regions(&mut h, id, Vec::new());
    }
    set_regions(&mut h, other, vec![region(0.1, Some("Ann"))]);
    set_regions(&mut h, photo, vec![region(0.1, None), region(0.5, None)]);
    h.app.session.test_face_embedding(other, &region(0.1, None).rect, unit(&[(0, 1.0)]));
    for (x, like, own) in [(0.1, 0.52f32, 41), (0.5, 0.40, 42)] {
        h.app.session.test_face_embedding(photo, &region(x, None).rect, unit(&[(0, like), (40, (0.96 - like * like).sqrt()), (own, 0.2)]));
    }
    let suggested = |h: &mut Headless| {
        let hints = crate::panels::faces::hints_for(&mut h.app, photo.0).expect("recognition is on");
        [0, 1].map(|i| hints.by_index.get(&i).and_then(|hint| hint.suggestion.clone()).map(|(person, _)| person.name))
    };
    let ann = Some("Ann".to_string());
    hold.store(true, Ordering::Relaxed);
    h.request("ui.set", json!({"view": "people"}), T);
    assert_eq!(frames_until(&mut h, 200, |h| h.app.caches.faces_active && h.app.caches.faces_ordering).map(|_| ()), Some(()));
    assert_eq!(suggested(&mut h), [ann.clone(), None], "each by itself");
    // (what else would have it ask again)
    let seen = |h: &Headless| (h.app.session.catalog.revision, h.app.caches.faces_indexed, h.app.caches.faces_suggesting.clone());
    let before = seen(&h);
    hold.store(false, Ordering::Relaxed);
    let until = Instant::now() + T;
    while !(up_to_date(&h) && !h.app.caches.faces_ordering) && Instant::now() < until {
        h.step();
        std::thread::sleep(Duration::from_millis(5));
    }
    assert_eq!(seen(&h), before);
    assert_eq!(suggested(&mut h), [ann.clone(), ann]);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_loupe_drops_a_suggestion_the_librarys_own_setting_no_longer_makes() {
    let (mut h, [photo, _, _], _, dir) = recognising("setting");
    // twenty people, each in every photo, in pairs who look half alike: their named faces show that a stranger can look that much
    // like someone. The unnamed faces are strangers, the last one of `photo` a little less like Person 0 than that.
    let ids: Vec<PhotoId> = h.app.session.catalog.photos().map(|p| p.id).collect();
    let x = |i: usize| 0.02 * i as f64;
    let mut unnamed = 0;
    for (n, id) in ids.iter().enumerate() {
        let mut regions: Vec<_> = (0..20).map(|i| region(x(i), Some(&format!("Person {i}")))).collect();
        regions.extend((20..24).map(|i| region(x(i), None)));
        set_regions(&mut h, *id, regions);
        for i in 0..20 {
            let who = if i % 2 == 0 { vec![(i, 1.0)] } else { vec![(i - 1, 0.5), (i, 0.87)] };
            h.app.session.test_face_embedding(*id, &region(x(i), None).rect, unit(&[&who[..], &[(20 + n % 12, 0.3)]].concat()));
        }
        for i in 20..24 {
            h.app.session.test_face_embedding(*id, &region(x(i), None).rect, unit(&[(32 + unnamed % 30, 1.0), (62, 0.3)]));
            unnamed += 1;
        }
    }
    h.app.session.test_face_embedding(photo, &region(x(23), None).rect, unit(&[(0, 0.5), (63, 0.87)]));
    let suggested = |h: &mut Headless| {
        let hints = crate::panels::faces::hints_for(&mut h.app, photo.0).expect("recognition is on");
        hints.by_index.get(&23).and_then(|hint| hint.suggestion.clone()).map(|(person, _)| person.name)
    };
    assert_eq!(frames_until(&mut h, 200, |h| h.app.caches.faces_active).map(|_| ()), Some(()));
    assert_eq!(suggested(&mut h).as_deref(), Some("Person 0"), "at the model's own setting");
    h.request("ui.set", json!({"view": "people"}), T);
    let until = Instant::now() + T;
    while !(up_to_date(&h) && !h.app.caches.faces_ordering) && Instant::now() < until {
        h.step();
        std::thread::sleep(Duration::from_millis(5));
    }
    let setting = h.app.session.execute("faces.suggestionSetting", &json!({"wait": false})).unwrap();
    assert_eq!((setting["workedOut"].clone(), setting["complete"].clone()), (json!(true), json!(true)), "{setting}");
    assert_eq!(suggested(&mut h), None, "{setting}");
    let _ = std::fs::remove_dir_all(&dir);
}
