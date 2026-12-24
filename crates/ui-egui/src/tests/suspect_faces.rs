//! Suspected Face Mistakes on screen: the menu row, what the grid says while the faces are not compared yet, and the marks on the
//! boxes. The engine is the real one with a tiny recognition model; the library has one face of Ann's that attracts strangers.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use lightcraft_catalog::PhotoId;
use lightcraft_meta::{Region, RegionKind};
use serde_json::{Value, json};

use super::unnamed_ordering::{recognising, unit};
use super::unnamed_tiles::set_regions;
use crate::canvas_keys;
use crate::headless::Headless;

const T: Duration = Duration::from_secs(20);

fn ask(h: &mut Headless, method: &str, params: Value) {
    let r = h.request(method, params.clone(), T);
    assert_eq!(r["ok"], true, "{method} {params}: {r}");
    h.step();
    h.step();
}

fn click(h: &mut Headless, id: &str) {
    ask(h, "ui.clickWidget", json!({"id": id}));
}

fn has(h: &Headless, id: &str) -> bool {
    h.app.widgets.iter().any(|(w, _)| w == id)
}

/// Everything a screen reader finds, with the live regions marked.
fn read_out(h: &Headless) -> Vec<String> {
    let tree = h.view.accesskit.as_ref().expect("an accessibility tree");
    let text = |n: &egui::accesskit::Node| n.label().or(n.value()).map(str::to_string);
    let live = |n: &egui::accesskit::Node| if n.live().is_some() { "live: " } else { "" };
    tree.nodes.iter().filter_map(|(_, n)| text(n).map(|t| format!("{}{t}", live(n)))).collect()
}

/// The faces share twelve photos, but the odd one of Ann's, first of two on a photo of its own: that photo.
fn app(test: &str) -> (Headless, PhotoId, Arc<AtomicBool>, std::path::PathBuf) {
    let (mut h, _, hold, dir) = recognising(test);
    hold.store(true, Ordering::Relaxed);
    let mut faces: Vec<(Option<&str>, Vec<f32>)> = Vec::new();
    faces.extend((0..12).map(|i| (Some("Ann"), unit(&[(0, 1.0), (10 + i, 0.5)]))));
    faces.extend((0..10).map(|i| (Some("Bea"), unit(&[(2, 1.0), (10 + i, 0.5)]))));
    faces.extend((0..30).map(|i| (None, unit(&[(1, 1.0), (0, 0.5), (2, 0.7), (30 + i, 0.3)]))));
    let ids: Vec<PhotoId> = h.app.session.catalog.photos().map(|p| p.id).take(13).collect();
    let face = |x: f64, y: f64, name: Option<&str>| Region {
        rect: lightcraft_geom::Rect { x0: x, y0: y, x1: x + 0.15, y1: y + 0.15 },
        kind: RegionKind::Face,
        name: name.map(str::to_string),
        ..Default::default()
    };
    let mut photos = vec![Vec::new(); 12];
    let mut put = Vec::new();
    for (i, (name, v)) in faces.into_iter().enumerate() {
        let of: &mut Vec<Region> = &mut photos[i % 12];
        let r = face(0.02 + 0.18 * of.len() as f64, 0.1, name);
        put.push((ids[i % 12], r.rect, v));
        of.push(r);
    }
    let own = vec![face(0.2, 0.4, Some("Ann")), face(0.6, 0.4, Some("Bea"))];
    put.push((ids[12], own[0].rect, unit(&[(1, 1.0), (0, 0.15)])));
    put.push((ids[12], own[1].rect, unit(&[(2, 1.0), (25, 0.5)])));
    photos.push(own);
    for (id, regions) in ids.iter().zip(photos) {
        set_regions(&mut h, *id, regions);
    }
    for (id, rect, v) in put {
        h.app.session.test_face_embedding(id, &rect, v);
    }
    h.app.ui.filter_bar = true;
    h.view.ctx.enable_accesskit();
    ask(&mut h, "ui.set", json!({"view": "photoGrid"}));
    (h, ids[12], hold, dir)
}

/// Draws frames, touching nothing, until the faces were compared.
fn compared(h: &mut Headless, hold: &AtomicBool) {
    hold.store(false, Ordering::Relaxed);
    for _ in 0..1000 {
        h.step();
        if h.app.session.catalog.suspects().gap().is_none() {
            h.settle(T);
            return;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    panic!("never compared: {:?}", h.app.session.catalog.suspects().gap());
}

#[test]
fn the_people_menu_finds_the_photo_and_the_grid_says_what_it_is_waiting_for() {
    let (mut h, odd, hold, dir) = app("suspects-menu");
    assert!(!has(&h, "label:suspects"), "nothing hints at it before it is asked for");
    click(&mut h, "dropdown:filter-people");
    click(&mut h, "filter:people-suspect");
    assert!(h.app.session.filter.suspect_faces);
    let waiting = "live: ".to_string() + lightcraft_catalog::SuspectsGap::Comparing.text();
    assert!(read_out(&h).contains(&waiting), "{:?}", read_out(&h));
    assert!(h.app.session.visible_cloned().is_empty());
    compared(&mut h, &hold);
    assert_eq!(*h.app.session.visible_cloned(), [odd]);
    let said = read_out(&h);
    assert!(!said.contains(&waiting) && said.iter().any(|t| t.starts_with("live: ") && t.contains("not all")), "{said:?}");
    click(&mut h, "filter:people-none");
    assert!(!h.app.session.filter.suspect_faces && !has(&h, "label:suspects"), "Anyone clears it");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn without_face_recognition_the_grid_says_so() {
    let (mut h, _, hold, dir) = app("suspects-off");
    hold.store(false, Ordering::Relaxed);
    h.app.session.execute("faces.models.select", &json!({"id": null})).unwrap();
    ask(&mut h, "engine.execute", json!({"command": "library.filter", "params": {"suspectFaces": true}}));
    let off = "live: ".to_string() + lightcraft_catalog::SuspectsGap::RecognitionOff.text();
    assert!(read_out(&h).contains(&off), "{:?}", read_out(&h));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_box_says_why_it_is_a_suspect_and_only_while_that_is_asked() {
    let (mut h, odd, hold, dir) = app("suspects-mark");
    ask(&mut h, "engine.execute", json!({"command": "library.filter", "params": {"suspectFaces": true}}));
    compared(&mut h, &hold);
    ask(&mut h, "engine.execute", json!({"command": "library.select", "params": {"ids": [odd.0]}}));
    ask(&mut h, "ui.set", json!({"view": "detail"}));
    ask(&mut h, "engine.execute", json!({"command": "view.faceBoxes", "params": {"show": true}}));
    h.settle(T);
    let named =
        |h: &Headless, name: &str| -> Vec<String> { read_out(h).into_iter().filter(|t| t.starts_with(name) && t.contains("editable")).collect() };
    let (ann, bea) = (named(&h, "Ann"), named(&h, "Bea"));
    assert!(ann.len() == 1 && ann[0].contains("strangers"), "the odd face says why: {ann:?}");
    assert!(bea.len() == 1 && !bea[0].contains("strangers"), "the face beside it is no suspect: {bea:?}");
    let label = |h: &Headless, i: usize| h.app.widgets.iter().find(|(w, _)| *w == format!("regionLabel:{i}")).map(|(_, r)| r.height()).unwrap();
    assert!(label(&h, 0) > label(&h, 1) * 1.4, "and shows it on a line under the name");
    // the marked box is an ordinary stop for the keyboard
    let key = canvas_keys::id(&format!("face:{}:0", odd.0));
    h.view.ctx.memory_mut(|m| m.request_focus(key));
    h.step();
    h.step();
    assert_eq!(h.view.ctx.memory(|m| m.focused()), Some(key));
    // without the filter the boxes look as always
    ask(&mut h, "engine.execute", json!({"command": "library.filter", "params": {"suspectFaces": false}}));
    let ann = named(&h, "Ann");
    assert!(ann.len() == 1 && !ann[0].contains("strangers"), "{ann:?}");
    assert_eq!(label(&h, 0), label(&h, 1));
    let _ = std::fs::remove_dir_all(&dir);
}
