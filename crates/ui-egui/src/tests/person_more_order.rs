//! A person's More faces stay where they are while faces are confirmed, with the real engine and a tiny recognition model:
//! the engine matches again in slices after every confirmation, and the page must not read a part-way ranking as the whole
//! list. (It did after the budgeted matching came in: every confirmation dropped the tiles on screen and put the rest in a new
//! order.)

use std::time::Duration;

use lightcraft_catalog::PhotoId;
use serde_json::json;

use super::unnamed_ordering::unit;
use super::unnamed_tiles::{region, set_regions};
use crate::headless::Headless;
use crate::{LightcraftApp, Services};

const T: Duration = Duration::from_secs(20);

/// Ann Lee's page with recognition on (a tiny model) and every face embedded. Photo 0 holds her one named face. Photos 1 to 3
/// hold two faces each that look much like her, and photos 4 to 6 two faces each that look a little like her and much like each
/// other: before anything is confirmed the first six come first, and once one of the last six is confirmed the other five
/// overtake them, so the engine's order changes.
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
        set_regions(&mut h, *id, vec![region(0.1, None), region(0.5, None)]);
        for (i, x) in [0.1, 0.5].into_iter().enumerate() {
            let k = (n - 1) * 2 + i;
            let v = if n <= 3 {
                // (much like her: 0.8 to 0.9)
                unit(&[(0, 1.0), (1, 0.45 + 0.05 * k as f32)])
            } else {
                // (a little like her, 0.5, and much like each other)
                unit(&[(0, 0.5), (2, 0.85), (3, 0.02 * k as f32)])
            };
            h.app.session.test_face_embedding(*id, &region(x, None).rect, v);
        }
    }
    let r = h.request("engine.execute", json!({"command": "view.person", "params": {"name": "Ann Lee"}}), T);
    assert_eq!(r["ok"], true, "{r}");
    until_matched(&mut h);
    (h, ids, dir)
}

/// The More tiles on the screen, in reading order.
fn on_screen(h: &mut Headless) -> Vec<String> {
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
    tiles.into_iter().map(|(_, _, id)| id).collect()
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

#[test]
fn confirming_more_faces_while_the_engine_matches_again_keeps_the_other_tiles_where_they_are() {
    let (mut h, ids, dir) = page("confirm");
    let before = on_screen(&mut h);
    assert_eq!(before.len(), 12, "every look-alike is a tile on the screen: {before:?}");

    // the engine matches again in slices; held part-way, as a large library leaves it between frames
    h.app.session.test_hold_more_matching(true);
    // two faces of the second group, the second before the matching for the first is done
    let (first, second) = ((ids[5], 0), (ids[4], 1));
    confirm(&mut h, first.0, first.1);
    for _ in 0..6 {
        h.step();
    }
    assert!(updating(&h), "the test needs the matching to be part-way");
    let mut want: Vec<String> = before.iter().filter(|t| **t != tile(first.0, first.1)).cloned().collect();
    assert_eq!(on_screen(&mut h), want, "the confirmed face left and nothing else moved");
    confirm(&mut h, second.0, second.1);
    for _ in 0..6 {
        h.step();
    }
    assert!(updating(&h));
    want.retain(|t| *t != tile(second.0, second.1));
    assert_eq!(on_screen(&mut h), want, "a second confirmation while the first is matched: the same");

    // the matching finishes: the tiles still stay, although the engine's own order is another one by now
    h.app.session.test_hold_more_matching(false);
    until_matched(&mut h);
    assert_eq!(on_screen(&mut h), want, "the finished ranking moved nothing on the screen");
    let fresh = h.app.session.execute("faces.person", &json!({"name": "Ann Lee", "scope": "visible", "more": 1000})).unwrap();
    let engine: Vec<String> = fresh["more"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|f| format!("more-face:{}:{}", f["photo"].as_u64().unwrap_or(0), f["index"].as_u64().unwrap_or(0)))
        .collect();
    assert_eq!(engine.len(), want.len(), "{fresh}");
    assert_ne!(engine, want, "the confirmations changed the engine's order (else this test shows nothing)");
    let _ = std::fs::remove_dir_all(&dir);
}
