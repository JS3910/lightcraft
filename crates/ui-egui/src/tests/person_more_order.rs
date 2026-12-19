//! A person's More faces while faces are confirmed, with the real engine and a tiny recognition model: the engine matches again
//! in slices after every confirmation, and the page must not read a part-way ranking as the whole list (it did after the
//! budgeted matching came in: every confirmation dropped the tiles on screen and put the rest in a new order). While it matches
//! the screen holds; once it has, the row clicked stays and the rest is sorted again.

use std::time::Duration;

use lightcraft_catalog::PhotoId;
use serde_json::json;

use super::unnamed_ordering::unit;
use super::unnamed_tiles::{region, set_regions};
use crate::headless::Headless;
use crate::{LightcraftApp, Services};

const T: Duration = Duration::from_secs(20);

/// Ann Lee's page with recognition on (a tiny model) and every face embedded. Photo 0 holds her one named face. Photos 1 to 3
/// hold two faces each that look much like her, and photos 4 to 6 ten faces each that look a little like her and much like each
/// other (several rows of tiles): before anything is confirmed the first six come first, and once some of the others are
/// confirmed the rest of them overtake those six, so the engine's order changes.
fn page(name: &str) -> (Headless, Vec<PhotoId>, std::path::PathBuf) {
    let dir = std::env::temp_dir().join(format!("lc-person-more-{name}-{}", std::process::id()));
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
    let services = Services { png: None, write_shared: Some(std::sync::Arc::new(|_: &str, _: &[u8]| Ok(()))), ..Default::default() };
    let mut h = Headless::new(LightcraftApp::new(session, services), [1400.0, 900.0], 1.0);
    h.settle(T);
    let ids: Vec<PhotoId> = h.app.session.catalog.photos().map(|p| p.id).take(7).collect();
    set_regions(&mut h, ids[0], vec![region(0.1, Some("Ann Lee"))]);
    h.app.session.test_face_embedding(ids[0], &region(0.1, None).rect, unit(&[(0, 1.0)]));
    for (n, id) in ids.iter().enumerate().skip(1) {
        let xs: Vec<f64> = if n <= 3 { vec![0.1, 0.5] } else { (0..10).map(|i| 0.05 + 0.07 * i as f64).collect() };
        set_regions(&mut h, *id, xs.iter().map(|x| region(*x, None)).collect());
        for (i, x) in xs.iter().enumerate() {
            let v = if n <= 3 {
                // (much like her: 0.8 to 0.9)
                unit(&[(0, 1.0), (1, 0.45 + 0.05 * ((n - 1) * 2 + i) as f32)])
            } else {
                // (a little like her, about 0.5, and much like each other)
                unit(&[(0, 0.5), (2, 0.85), (3, 0.02 * ((n - 4) * 10 + i) as f32)])
            };
            h.app.session.test_face_embedding(*id, &region(*x, None).rect, v);
        }
    }
    let r = h.request("engine.execute", json!({"command": "view.person", "params": {"name": "Ann Lee"}}), T);
    assert_eq!(r["ok"], true, "{r}");
    until_matched(&mut h);
    (h, ids, dir)
}

/// The More tiles on the screen, in reading order, each with the top of its row.
fn placed(h: &mut Headless) -> Vec<(i64, String)> {
    let r = h.request("ui.widgets", json!({"filter": "more-face:"}), T);
    let mut tiles: Vec<(i64, i64, String)> = r["result"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|w| {
            let id = w["id"].as_str()?;
            // (the tile itself, not its buttons or strip)
            (id.matches(':').count() == 2)
                .then(|| (w["rect"][1].as_f64().unwrap_or(0.0) as i64, w["rect"][0].as_f64().unwrap_or(0.0) as i64, id.to_string()))
        })
        .collect();
    tiles.sort();
    tiles.into_iter().map(|(y, _, id)| (y, id)).collect()
}

fn tile(id: PhotoId, index: usize) -> String {
    format!("more-face:{}:{index}", id.0)
}

fn updating(h: &Headless) -> bool {
    h.app.caches.person_page.as_ref().is_some_and(|(_, _, _, _, page)| page.updating)
}

/// Draw frames until the engine has finished matching.
fn until_matched(h: &mut Headless) {
    for _ in 0..200 {
        h.step();
        if !updating(h) && h.app.caches.person_page.is_some() {
            h.step();
            return;
        }
    }
    panic!("the matching never finished");
}

fn confirm(h: &mut Headless, id: PhotoId, index: usize) {
    let faces = json!([{"photo": id.0, "index": index}]);
    let r = h.request("engine.execute", json!({"command": "faces.nameFaces", "params": {"faces": faces, "name": "Ann Lee"}}), T);
    assert_eq!(r["ok"], true, "{r}");
}

/// The engine's own order of the More faces now.
fn engine_order(h: &mut Headless) -> Vec<String> {
    let fresh = h.app.session.execute("faces.person", &json!({"name": "Ann Lee", "scope": "visible", "more": 1000})).unwrap();
    fresh["more"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|f| format!("more-face:{}:{}", f["photo"].as_u64().unwrap_or(0), f["index"].as_u64().unwrap_or(0)))
        .collect()
}

#[test]
fn confirming_more_faces_while_the_engine_matches_again_keeps_the_row_clicked_and_sorts_the_rest_once_matched() {
    let (mut h, ids, dir) = page("confirm");
    let ids_of = |t: &str| -> (PhotoId, usize) {
        let mut it = t.trim_start_matches("more-face:").split(':');
        (PhotoId(it.next().unwrap().parse().unwrap()), it.next().unwrap().parse().unwrap())
    };
    let before = placed(&mut h);
    let rows: std::collections::BTreeSet<i64> = before.iter().map(|(y, _)| *y).collect();
    assert!(rows.len() >= 3, "several rows of look-alikes on the screen: {before:?}");

    // the engine matches again in slices; held part-way, as a large library leaves it between frames
    h.app.session.test_hold_more_matching(true);
    // the last tile on the screen, a face of the second group, and then the one that is last then: the rest of that group is
    // in the rows above, which the engine's new order moves
    let first = ids_of(&before.last().unwrap().1);
    assert!(first.0.0 >= ids[4].0, "a face of the second group: {first:?}");
    confirm(&mut h, first.0, first.1);
    for _ in 0..6 {
        h.step();
    }
    assert!(updating(&h), "the test needs the matching to be part-way");
    let ids_now = |p: &[(i64, String)]| p.iter().map(|(_, id)| id.clone()).collect::<Vec<_>>();
    let mut want: Vec<String> = ids_now(&before).into_iter().filter(|t| *t != tile(first.0, first.1)).collect();
    let held = placed(&mut h);
    assert_eq!(ids_now(&held)[..want.len()], want[..], "while the engine matches, the confirmed face left and nothing else moved");
    let (row_y, second_tile) = held.last().cloned().unwrap();
    let second = ids_of(&second_tile);
    let place = ids_now(&held).iter().position(|t| *t == second_tile).unwrap();
    confirm(&mut h, second.0, second.1);
    for _ in 0..6 {
        h.step();
    }
    assert!(updating(&h));
    want = ids_now(&held).into_iter().filter(|t| *t != second_tile).collect();
    let held = placed(&mut h);
    assert_eq!(ids_now(&held)[..want.len()], want[..], "a second confirmation while the first is matched: the same");
    let row: Vec<String> = held.iter().filter(|(y, _)| *y == row_y).map(|(_, id)| id.clone()).collect();
    let row_start = held.iter().position(|(y, _)| *y == row_y).unwrap();
    assert!(!row.is_empty());
    let next = ids_now(&held).get(place).cloned();

    // the matching finishes: the row clicked last stays as it is, the face after the one confirmed in its place; every other
    // place follows the engine's final order
    h.app.session.test_hold_more_matching(false);
    until_matched(&mut h);
    let engine = engine_order(&mut h);
    let mut expect: Vec<String> = engine.iter().filter(|t| !row.contains(t)).cloned().collect();
    for (n, t) in row.iter().enumerate() {
        expect.insert(row_start + n, t.clone());
    }
    let now = ids_now(&placed(&mut h));
    assert_eq!(now[..], expect[..now.len()], "the row clicked stayed, the rest is in the engine's order");
    assert_eq!(now.get(place).cloned(), next, "the face after the one confirmed is in its place");
    assert_ne!(now[..row_start], held.iter().map(|(_, id)| id.clone()).collect::<Vec<_>>()[..row_start], "the rows above were sorted again");
    let _ = std::fs::remove_dir_all(&dir);
}
