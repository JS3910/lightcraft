//! Suggested people as cards in the People view: what is on the screen, what a name on a card does, and which cards stay where they
//! are. The engine is the real one, with a tiny recognition model and made-up faces.

use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

use lightcraft_catalog::PhotoId;
use lightcraft_meta::Region;
use serde_json::json;

use super::unnamed_ordering::{recognising, unit};
use super::unnamed_tiles::{set_regions, step};
use crate::headless::Headless;

pub(super) const T: Duration = Duration::from_secs(20);

/// A library being made up: small boxes side by side in twelve photos, whose faces are pictures of made-up people.
pub(super) struct Made {
    pub(super) h: Headless,
    dir: std::path::PathBuf,
    ids: Vec<PhotoId>,
    regions: Vec<Vec<Region>>,
    vectors: Vec<(PhotoId, lightcraft_geom::Rect, Vec<f32>)>,
    seed: u64,
    hold: std::sync::Arc<std::sync::atomic::AtomicBool>,
}

impl Made {
    /// With `named` people of 24 faces each.
    pub(super) fn new(test: &str, named: usize) -> Made {
        let (mut h, _, _, dir) = recognising(&format!("suggested-{test}"));
        let hold = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        h.app.session.test_hold_face_gathering(Some(hold.clone()));
        let all: Vec<PhotoId> = h.app.session.catalog.photos().map(|p| p.id).collect();
        for id in &all {
            set_regions(&mut h, *id, Vec::new());
        }
        let ids: Vec<PhotoId> = all.into_iter().take(12).collect();
        let mut m = Made { h, dir, regions: vec![Vec::new(); ids.len()], ids, vectors: Vec::new(), seed: 0x9E37_79B9_7F4A_7C15, hold };
        for i in 0..named {
            let who = m.look();
            m.faces(&who, 24, Some(&format!("Person {i:02}")));
        }
        m
    }

    /// A look like nobody else's.
    pub(super) fn look(&mut self) -> Vec<f32> {
        let parts: Vec<(usize, f32)> = (0..64)
            .map(|i| {
                // (the sum of a few even numbers is near enough to a bell curve)
                let sum: f32 = (0..6)
                    .map(|_| {
                        self.seed ^= self.seed << 13;
                        self.seed ^= self.seed >> 7;
                        self.seed ^= self.seed << 17;
                        (self.seed >> 40) as f32 / (1u64 << 24) as f32 - 0.5
                    })
                    .sum();
                (i, sum)
            })
            .collect();
        unit(&parts)
    }

    /// `n` pictures of `who`, each somewhat its own.
    pub(super) fn faces(&mut self, who: &[f32], n: usize, name: Option<&str>) {
        for k in 0..n {
            let own = self.look();
            let v = unit(&who.iter().zip(&own).map(|(w, o)| w + 0.6 * o).enumerate().collect::<Vec<_>>());
            let photo = k % 12;
            let i = self.regions[photo].len();
            let (x0, y0) = ((i % 40) as f64 * 0.02, (i / 40) as f64 * 0.02);
            let rect = lightcraft_geom::Rect { x0, y0, x1: x0 + 0.015, y1: y0 + 0.015 };
            self.regions[photo].push(Region { rect, name: name.map(str::to_string), ..super::unnamed_tiles::region(0.0, None) });
            self.vectors.push((self.ids[photo], rect, v));
        }
    }

    /// Put what was made in the library.
    pub(super) fn put(&mut self) {
        for (id, regions) in self.ids.clone().into_iter().zip(self.regions.clone()) {
            set_regions(&mut self.h, id, regions);
        }
        for (id, rect, v) in std::mem::take(&mut self.vectors) {
            self.h.app.session.test_face_embedding(id, &rect, v);
        }
    }

    /// Draw frames until `done`.
    fn until(&mut self, what: &str, done: impl Fn(&Headless) -> bool) {
        let end = Instant::now() + Duration::from_secs(60);
        while !done(&self.h) {
            assert!(Instant::now() < end, "{what}: {:?}", self.h.app.caches.suggested.now);
            self.h.step();
            std::thread::sleep(Duration::from_millis(3));
        }
        step(&mut self.h);
    }

    /// Open the People view and wait until the suggested people are there, or known not to be.
    pub(super) fn open(&mut self) {
        ok(&mut self.h, "ui.set", json!({"view": "people"}));
        self.settled();
    }

    pub(super) fn settled(&mut self) {
        self.until("never complete", |h| h.app.caches.suggested.now.list.complete && h.app.caches.unnamed.as_ref().is_some_and(|(_, l)| l.complete));
    }

    pub(super) fn end(self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

pub(super) fn ok(h: &mut Headless, method: &str, params: serde_json::Value) {
    let r = h.request(method, params.clone(), T);
    assert_eq!(r["ok"], true, "{method} {params}: {r}");
    step(h);
}

/// The widgets whose id starts with `prefix`, as (what follows it, left, top, bottom), top to bottom.
pub(super) fn drawn(h: &mut Headless, prefix: &str) -> Vec<(String, i64, i64, i64)> {
    let r = h.request("ui.widgets", json!({"filter": prefix}), T);
    let n = |w: &serde_json::Value, i: usize| w["rect"][i].as_f64().unwrap_or(f64::NAN);
    let mut out: Vec<_> = r["result"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|w| Some((w["id"].as_str()?.strip_prefix(prefix)?.to_string(), n(w, 0) as i64, n(w, 1) as i64, (n(w, 1) + n(w, 3)) as i64)))
        .collect();
    out.sort_by_key(|w| (w.2, w.1));
    out
}

/// The names of the cards' faces on the screen, in order.
pub(super) fn cards(h: &mut Headless) -> Vec<String> {
    drawn(h, "suggested-name:").into_iter().map(|c| c.0).collect()
}

pub(super) fn unnamed_total(h: &Headless) -> usize {
    h.app.caches.unnamed.as_ref().map_or(0, |(_, l)| l.total)
}

pub(super) fn named(h: &Headless, name: &str) -> usize {
    h.app.session.catalog.photos().flat_map(|p| p.meta.regions.iter()).filter(|r| r.name.as_deref() == Some(name)).count()
}

#[test]
fn a_card_stands_between_the_named_people_and_the_unnamed_faces_and_a_name_on_it_names_all_its_faces_in_one_step() {
    let mut m = Made::new("card", 12);
    let (someone, passer_by) = (m.look(), m.look());
    m.faces(&someone, 26, None);
    m.faces(&passer_by, 1, None);
    m.put();
    m.h.view.ctx.enable_accesskit();
    m.open();
    let h = &mut m.h;
    let card = drawn(h, "suggested-name:");
    assert_eq!((card.len(), unnamed_total(h)), (1, 1), "one card, and only the passer-by among the Unnamed faces");
    let people = drawn(h, "person:").iter().map(|p| p.3).max().expect("the named people");
    let faces = drawn(h, "unnamed-face:");
    assert!(people <= card[0].2 && card[0].3 <= faces[0].2, "{people} {card:?} {faces:?}");
    // a screen reader hears that it is a suggestion, and of how many faces
    let tree = h.view.accesskit.as_ref().expect("an accessibility tree");
    let button = tree.nodes.iter().map(|(_, n)| n).find(|n| n.label() == Some("Name… Suggested person, 26 faces")).expect("the card's name");
    assert!(button.role() == egui::accesskit::Role::Button && button.supports_action(egui::accesskit::Action::Focus));
    // by keyboard: Tab to it, Enter, the name, Enter
    for _ in 0..300 {
        ok(h, "ui.key", json!({"key": "tab"}));
        let tree = h.view.accesskit.as_ref().expect("an accessibility tree");
        if tree.nodes.iter().any(|(id, n)| *id == tree.focus && n.label().is_some_and(|l| l.starts_with("Name… Suggested person"))) {
            break;
        }
    }
    let undo = h.app.session.undo.len();
    ok(h, "ui.key", json!({"key": "enter"}));
    assert!(h.app.ui.name_edit.is_some(), "Tab reaches the name and Enter opens its name box");
    ok(h, "ui.text", json!({"text": "Zed Q"}));
    ok(h, "ui.key", json!({"key": "enter"}));
    assert_eq!((named(h, "Zed Q"), h.app.session.undo.len()), (26, undo + 1), "all its faces, in one undo step");
    assert!(cards(h).is_empty(), "the card is gone at once");
    ok(h, "engine.execute", json!({"command": "edit.undo", "params": {}}));
    assert_eq!(named(h, "Zed Q"), 0);
    m.settled();
    assert_eq!(cards(&mut m.h).len(), 1, "and it is back with one undo");
    m.end();
}

#[test]
fn three_rows_of_cards_are_shown_and_a_button_opens_the_rest_in_place() {
    let mut m = Made::new("rows", 12);
    m.h.app.ui.thumb_size = 480.0;
    for _ in 0..20 {
        let who = m.look();
        m.faces(&who, 24, None);
    }
    m.put();
    m.open();
    let h = &mut m.h;
    let all = h.app.caches.suggested.now.list.faces.len();
    assert_eq!(all, 20);
    let foot = |h: &mut Headless| drawn(h, "suggested:showAll").first().map(|b| b.2);
    // (the window shows part of it: the section's height is what tells)
    let (cols, row_h) = (h.app.caches.people_layout.expect("drawn").cols, 100.0);
    assert!(all > 3 * cols, "{all} cards, {cols} in a row");
    let height = |h: &Headless| h.app.caches.suggested.height(cols, row_h);
    let short = height(h);
    ok(h, "ui.move", json!({"x": 700.0, "y": 500.0}));
    for _ in 0..40 {
        if foot(h).is_some_and(|y| y < 800) {
            break;
        }
        ok(h, "ui.scroll", json!({"dx": 0.0, "dy": -200.0}));
    }
    assert!(h.painted_text().iter().any(|t| t == "Show all"), "{:?}", h.painted_text());
    h.settle(T);
    let before = cards(h);
    ok(h, "ui.clickWidget", json!({"id": "suggested:showAll"}));
    assert!(height(h) >= short + row_h, "more rows");
    assert_eq!(cards(h)[..before.len()], before, "the cards on the screen stay where they were");
    for _ in 0..40 {
        if foot(h).is_some_and(|y| y < 800) {
            break;
        }
        ok(h, "ui.scroll", json!({"dx": 0.0, "dy": -200.0}));
    }
    assert!(h.painted_text().iter().any(|t| t == "Show fewer"), "{:?}", h.painted_text());
    ok(h, "ui.clickWidget", json!({"id": "suggested:showAll"}));
    assert_eq!(height(h), short, "three rows again");
    m.end();
}

#[test]
fn a_card_keeps_its_place_when_the_scan_makes_it_the_biggest() {
    let mut m = Made::new("places", 12);
    let (big, small) = (m.look(), m.look());
    m.faces(&big, 30, None);
    m.faces(&small, 24, None);
    m.put();
    m.open();
    let before = cards(&mut m.h);
    assert_eq!(before.len(), 2);
    m.faces(&small, 20, None);
    m.put();
    m.until("the scan's faces never came", |h| h.app.caches.suggested.now.list.total == 74);
    m.settled();
    let counts: Vec<usize> = m.h.app.caches.suggested.now.list.faces.iter().map(|c| c.count()).collect();
    assert_eq!(counts, [30, 44], "the first card is still the first");
    m.end();
}

#[test]
fn while_the_cards_are_being_looked_for_the_view_says_so_and_a_stopped_search_can_be_started_again() {
    let mut m = Made::new("status", 12);
    let someone = m.look();
    m.faces(&someone, 26, None);
    m.put();
    m.hold.store(true, Ordering::Relaxed);
    ok(&mut m.h, "ui.set", json!({"view": "people"}));
    m.until("the order never came", |h| h.app.caches.unnamed.as_ref().is_some_and(|(_, l)| l.complete));
    let said = |h: &Headless, text: &str| h.painted_text().iter().any(|t| t.starts_with(text));
    assert!(said(&m.h, "Looking for people nobody has named"), "{:?}", m.h.painted_text());
    assert_eq!((cards(&mut m.h).len(), unnamed_total(&m.h)), (0, 26), "its faces are among the Unnamed faces meanwhile");
    let rows = m.h.app.session.execute("activity.list", &json!({})).unwrap();
    let id = rows["tasks"].as_array().unwrap().iter().find(|t| t["kind"] == "faceGather").expect("a row")["id"].as_u64().unwrap();
    m.h.app.session.activity.cancel(id).unwrap();
    m.hold.store(false, Ordering::Relaxed);
    m.until("the stop never showed", |h| h.app.caches.suggested.now.list.stopped);
    ok(&mut m.h, "ui.clickWidget", json!({"id": "suggested:restart"}));
    m.settled();
    assert_eq!((cards(&mut m.h).len(), unnamed_total(&m.h)), (1, 0));
    assert!(drawn(&mut m.h, "suggested:restart").is_empty());
    m.end();
}

#[test]
fn with_too_few_named_faces_the_view_says_why_there_are_no_cards() {
    let mut m = Made::new("few", 1);
    let someone = m.look();
    m.faces(&someone, 26, None);
    m.put();
    m.open();
    assert!(cards(&mut m.h).is_empty());
    assert_eq!(unnamed_total(&m.h), 26);
    assert!(m.h.painted_text().iter().any(|t| t.starts_with("Too few faces are named")), "{:?}", m.h.painted_text());
    m.end();
}
