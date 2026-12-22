//! Suggestions accepted one after another with the mouse: the next face is always under the pointer, in an open stack of the
//! Unnamed faces (where no tile before it moves) and in the More faces of a person's page (where its row stays). The engine is the real one, so every accept
//! changes what the person looks like to it, how alike every other face is, and how typical each face of a stack.

use std::time::{Duration, Instant};

use serde_json::json;

use super::unnamed_ordering::recognising;
use super::unnamed_tiles::{region, set_regions};
use crate::headless::Headless;
use crate::panels::face_tile::FaceKey;

const T: Duration = Duration::from_secs(20);

/// Numbers that look random and are the same on every run.
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> f32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 40) as f32 / (1u64 << 24) as f32 * 2.0 - 1.0
    }

    fn unit(&mut self) -> Vec<f32> {
        normal((0..64).map(|_| self.next()).collect())
    }
}

fn normal(v: Vec<f32>) -> Vec<f32> {
    let n = v.iter().map(|x| x * x).sum::<f32>().sqrt();
    v.into_iter().map(|x| x / n).collect()
}

/// Ann Lee with `named` named faces and `unnamed` more that look like her, each `spread` from her typical face.
fn ann(h: &mut Headless, ids: [lightcraft_catalog::PhotoId; 3], named: usize, unnamed: usize, spread: (f32, f32)) {
    let mut rng = Rng(0x9E37_79B9_7F4A_7C15);
    let typical = rng.unit();
    let mut face = || {
        let s = spread.0 + (spread.1 - spread.0) * (rng.next() + 1.0) / 2.0;
        let noise = rng.unit();
        normal(typical.iter().zip(noise).map(|(a, b)| a + s * b).collect())
    };
    let x = |i: usize| 0.004 * i as f64;
    set_regions(h, ids[0], (0..named).map(|i| region(x(i), Some("Ann Lee"))).collect());
    set_regions(h, ids[1], (0..unnamed).map(|i| region(x(i), None)).collect());
    set_regions(h, ids[2], vec![]);
    for (id, n) in [(ids[0], named), (ids[1], unnamed)] {
        for i in 0..n {
            let v = face();
            h.app.session.test_face_embedding(id, &region(x(i), None).rect, v);
        }
    }
}

/// Draw frames until the Unnamed faces are in their final order.
fn ordered(h: &mut Headless) {
    let until = Instant::now() + Duration::from_secs(30);
    loop {
        h.step();
        if h.app.caches.unnamed.as_ref().is_some_and(|c| c.1.complete && !c.1.ordering)
            && h.app.caches.unnamed.as_ref().is_some_and(|c| c.0.orders_done == h.app.caches.faces_orders_done)
        {
            break;
        }
        assert!(Instant::now() < until, "the order never came in");
        std::thread::sleep(Duration::from_millis(5));
    }
    h.step();
    h.step();
}

type Tile = (FaceKey, [f64; 4]);

/// The face tiles drawn whose ids start with one of `prefixes`, in reading order.
fn tiles(h: &mut Headless, prefixes: &[&str]) -> Vec<Tile> {
    let mut out: Vec<Tile> = Vec::new();
    for prefix in prefixes {
        let r = h.request("ui.widgets", json!({"filter": prefix}), T);
        out.extend(r["result"].as_array().into_iter().flatten().filter_map(|w| {
            let mut id = w["id"].as_str()?.strip_prefix(prefix)?.split(':');
            let n = |i: usize| w["rect"][i].as_f64();
            Some(((id.next()?.parse().ok()?, id.next()?.parse().ok()?), [n(0)?, n(1)?, n(2)?, n(3)?]))
        }));
    }
    out.sort_by(|a, b| (a.1[1], a.1[0]).partial_cmp(&(b.1[1], b.1[0])).unwrap_or(std::cmp::Ordering::Equal));
    out
}

fn click(h: &mut Headless, id: &str) {
    let r = h.request("ui.clickWidget", json!({"id": id}), T);
    assert_eq!(r["ok"], true, "{id}: {r}");
    for _ in 0..3 {
        h.step();
    }
}

fn run(h: &mut Headless, command: &str, params: serde_json::Value) {
    let r = h.request("engine.execute", json!({"command": command, "params": params}), T);
    assert_eq!(r["ok"], true, "{command}: {r}");
    for _ in 0..3 {
        h.step();
    }
}

/// `now` is `before` with tile `gone` left out and every later tile one place on (`now` may have more at its end).
fn moved_up(before: &[Tile], gone: usize, now: &[Tile], what: &str) {
    let mut faces: Vec<FaceKey> = before.iter().map(|t| t.0).collect();
    faces.remove(gone);
    for (i, face) in faces.iter().enumerate() {
        let (there, at) = now.get(i).unwrap_or_else(|| panic!("{what}: tile {i} is gone"));
        assert_eq!(there, face, "{what}: tile {i} (the one accepted was {gone})");
        let was = before[i].1;
        assert!((at[0] - was[0]).abs() < 1.0 && (at[1] - was[1]).abs() < 1.0, "{what}: tile {i} is drawn at {at:?}, not {was:?}");
    }
}

/// `now` shows, in the row of tile `gone` of `before`, the faces that row showed but that one, each drawn where a tile of that
/// row was: the faces after it one place on, the face after the row (when it was drawn) in its last place. The rest of the
/// screen may be sorted again.
fn row_kept(before: &[Tile], gone: usize, now: &[Tile], what: &str) {
    let y = before[gone].1[1];
    let row: Vec<usize> = (0..before.len()).filter(|i| (before[*i].1[1] - y).abs() < 1.0).collect();
    let mut want: Vec<FaceKey> = row.iter().map(|i| before[*i].0).filter(|f| *f != before[gone].0).collect();
    if let Some(next) = row.last().and_then(|last| before.get(last + 1)) {
        want.push(next.0);
    }
    for (place, face) in row.iter().zip(&want) {
        let was = before[*place].1;
        let there = now.iter().find(|t| (t.1[0] - was[0]).abs() < 1.0 && (t.1[1] - was[1]).abs() < 1.0).map(|t| t.0);
        assert_eq!(there, Some(*face), "{what}: the place of tile {place} in the row (the one accepted was {gone})");
    }
}

#[test]
fn accepting_faces_of_an_open_stack_never_shuffles_the_others() {
    let (mut h, ids, _, dir) = recognising("accept-open-stack");
    ann(&mut h, ids, 1, 24, (0.3, 0.5));
    run(&mut h, "view.people", json!({}));
    ordered(&mut h);
    let stack = h.app.caches.unnamed.as_ref().unwrap().1.faces.iter().find(|f| f.is_stack()).cloned().expect("a stack");
    assert!(stack.count() > 12 && stack.suggestion.is_some(), "{} faces, {:?}", stack.count(), stack.suggestion);
    click(&mut h, &format!("unnamed-stack-count:{}:{}", stack.photo, stack.index));
    let both = ["unnamed-face:", "unnamed-member-face:"];
    // in the middle, and the first face, which is the stack's own tile
    for at in [8, 8, 5, 0, 3] {
        let before = tiles(&mut h, &both);
        let (photo, index) = before[at].0;
        click(&mut h, &format!("unnamed{}-face-confirm:{photo}:{index}", if at == 0 { "" } else { "-member" }));
        ordered(&mut h);
        let now = tiles(&mut h, &both);
        moved_up(&before, at, &now, "open stack");
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// Ann Lee's page with `named` faces of hers and many More faces, scrolled `down` points.
fn page(name: &str, named: usize, down: f64) -> (Headless, std::path::PathBuf) {
    let (mut h, ids, _, dir) = recognising(name);
    ann(&mut h, ids, named, 150, (0.5, 1.1));
    run(&mut h, "view.person", json!({"name": "Ann Lee"}));
    h.request("ui.move", json!({"x": 700.0, "y": 600.0}), T);
    h.request("ui.scroll", json!({"dx": 0.0, "dy": -down}), T);
    for _ in 0..30 {
        h.step();
    }
    (h, dir)
}

/// Accept the More tile number `at` of those drawn: the tiles before and after.
fn accept_more(h: &mut Headless, at: usize) -> (Vec<Tile>, Vec<Tile>) {
    let before = tiles(h, &["more-face:"]);
    let (photo, index) = before[at].0;
    click(h, &format!("more-face-confirm:{photo}:{index}"));
    (before, tiles(h, &["more-face:"]))
}

#[test]
fn accepting_more_faces_of_a_person_moves_the_next_one_in_and_keeps_its_row_and_undo_puts_it_back() {
    let (mut h, dir) = page("accept-more", 2, 400.0);
    for at in [14, 14, 20, 3] {
        let (before, now) = accept_more(&mut h, at);
        assert!(before.len() > 30, "{} faces in view", before.len());
        row_kept(&before, at, &now, "More");
    }
    let (before, _) = accept_more(&mut h, 12);
    run(&mut h, "edit.undo", json!({}));
    let back = tiles(&mut h, &["more-face:"]);
    let y = before[12].1[1];
    let row = |t: &[Tile]| t.iter().filter(|x| (x.1[1] - y).abs() < 1.0).map(|x| x.0).collect::<Vec<_>>();
    assert_eq!(row(&back), row(&before), "the row as it was");
    // a new visit is in the engine's order again: the most alike first
    run(&mut h, "view.people", json!({}));
    run(&mut h, "view.person", json!({"name": "Ann Lee"}));
    let scores: Vec<f32> = h.app.caches.person_page.as_ref().unwrap().4.more.iter().map(|f| f.score).collect();
    assert!(scores.len() > 50 && scores.is_sorted_by(|a, b| a >= b), "{scores:?}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_new_row_of_confirmed_faces_leaves_the_next_more_face_under_the_pointer() {
    let (mut h, dir) = page("accept-more-row-a", 2, 0.0);
    let t = tiles(&mut h, &["more-face:"]);
    let row = t.iter().take_while(|x| x.1[1] == t[0].1[1]).count();
    let _ = std::fs::remove_dir_all(&dir);
    // the confirmed faces fill one row, so the next one starts another above the More faces
    let (mut h, dir) = page("accept-more-row-b", row, 0.0);
    assert_eq!(tiles(&mut h, &["person-face:"]).len(), row);
    let (before, now) = accept_more(&mut h, 4);
    row_kept(&before, 4, &now, "More under a new row");
    let _ = std::fs::remove_dir_all(&dir);
}
