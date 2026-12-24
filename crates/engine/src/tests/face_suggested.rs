//! Suggested people (`faces.suggestedPeople`): the unnamed faces that seem to be one person nobody has named, gathered from the
//! stacks and the single faces without a suggestion. Seen from the commands, on made-up faces whose person is known.

use std::collections::BTreeSet;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use lightcraft_catalog::PhotoId;
use lightcraft_geom::Rect;
use lightcraft_meta::{Region, RegionKind};
use serde_json::{Value, json};

use super::face_recognize::{set_regions, setup, temp};
use super::face_setting::{Rng, mix, name};
use super::face_stacks::{Key, entries, face_at};
use crate::Session;

/// How many people are named, and the faces of each: enough to work the joining bar out from.
const PEOPLE: usize = 12;
const FACES: usize = 24;

/// A library being made up: twelve photos with small boxes side by side.
struct Made {
    s: Session,
    dir: std::path::PathBuf,
    ids: Vec<PhotoId>,
    regions: Vec<Vec<Region>>,
    vectors: Vec<(PhotoId, Rect, Vec<f32>)>,
    rng: Rng,
    /// The look of each named person.
    people: Vec<Vec<f32>>,
}

impl Made {
    fn empty(test: &str) -> Made {
        let dir = temp(test);
        let (mut s, _) = setup(&dir, 64);
        s.execute("faces.index", &json!({"budgetMs": 0})).unwrap();
        let mut ids: Vec<PhotoId> = s.catalog.photos().map(|p| p.id).collect();
        ids.sort();
        ids.truncate(12);
        let regions = vec![Vec::new(); ids.len()];
        Made { s, dir, ids, regions, vectors: Vec::new(), rng: Rng(0x9E37_79B9_7F4A_7C15), people: Vec::new() }
    }

    /// With the named people, who look nothing like each other.
    fn new(test: &str) -> Made {
        let mut m = Made::empty(test);
        for i in 0..PEOPLE {
            let who = m.rng.unit();
            m.person(&name(i), &who);
        }
        m
    }

    /// A named person who looks like `who`.
    fn person(&mut self, name: &str, who: &[f32]) {
        for k in 0..FACES {
            let v = self.picture(who, 0.6);
            self.put(k % 12, Some(name), v);
        }
        self.people.push(who.to_vec());
    }

    /// A picture of someone: `blur` is how much of it is the picture's own.
    fn picture(&mut self, who: &[f32], blur: f32) -> Vec<f32> {
        let own = self.rng.unit();
        mix(&[(who, 1.0), (&own, blur)])
    }

    fn put(&mut self, photo: usize, name: Option<&str>, v: Vec<f32>) -> Key {
        let index = self.regions[photo].len();
        let (x0, y0) = ((index % 40) as f64 * 0.02, (index / 40) as f64 * 0.02);
        let rect = Rect { x0, y0, x1: x0 + 0.015, y1: y0 + 0.015 };
        self.regions[photo].push(Region { rect, kind: RegionKind::Face, name: name.map(str::to_string), ..Default::default() });
        self.vectors.push((self.ids[photo], rect, v));
        (self.ids[photo].0, index as u64)
    }

    /// `n` unnamed pictures of someone, spread over the photos.
    fn unnamed(&mut self, who: &[f32], n: usize, blur: f32) -> Vec<Key> {
        (0..n)
            .map(|k| {
                let v = self.picture(who, blur);
                self.put(k % 12, None, v)
            })
            .collect()
    }

    /// Put what was made in the library (again, after adding to it).
    fn done(&mut self) {
        for (id, regions) in self.ids.iter().zip(&self.regions) {
            // (a face named or taken out by a command since stays so)
            let mut regions = regions.clone();
            for (new, old) in regions.iter_mut().zip(&self.s.catalog.photo(*id).unwrap().meta.regions) {
                if new.rect == old.rect {
                    new.name.clone_from(&old.name);
                    new.taken_out = old.taken_out;
                }
            }
            set_regions(&mut self.s, *id, regions);
        }
        for (id, rect, v) in std::mem::take(&mut self.vectors) {
            self.s.faces.index.insert(id.0, &rect, v);
        }
    }

    fn suggested(&mut self) -> Value {
        let r = self.s.execute("faces.suggestedPeople", &json!({})).unwrap();
        assert_eq!((r["complete"].clone(), r["gathering"].clone()), (json!(true), json!(false)), "{r}");
        r
    }

    /// The faces of the Unnamed faces, in stacks too.
    fn grid(&mut self) -> BTreeSet<Key> {
        entries(&self.s.execute("faces.unnamed", &json!({})).unwrap()).into_iter().flatten().collect()
    }

    fn end(self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn groups(r: &Value) -> Vec<BTreeSet<Key>> {
    r["people"].as_array().unwrap_or_else(|| panic!("{r}")).iter().map(|g| g["faces"].as_array().unwrap().iter().map(face_at).collect()).collect()
}

fn set(faces: &[Key]) -> BTreeSet<Key> {
    faces.iter().copied().collect()
}

fn axis(i: usize) -> Vec<f32> {
    (0..64).map(|k| f32::from(u8::from(k == i))).collect()
}

#[test]
fn a_person_nobody_has_named_is_one_group_and_none_of_its_faces_is_in_the_unnamed_faces() {
    let mut m = Made::new("suggested-one");
    let (someone, smaller, few) = (m.rng.unit(), m.rng.unit(), m.rng.unit());
    let mut theirs = m.unnamed(&someone, 30, 0.6);
    // (some of them near-identical, so that there is a stack to gather too)
    theirs.extend(m.unnamed(&someone, 5, 0.05));
    let second = m.unnamed(&smaller, 21, 0.6);
    let too_few = m.unnamed(&few, 12, 0.6);
    m.done();
    let r = m.suggested();
    assert_eq!(groups(&r), [set(&theirs), set(&second)], "the biggest first, and none of fewer than twenty: {r}");
    assert_eq!(r["people"][0]["count"], 35, "{r}");
    assert!(r["people"][0]["photo"].is_u64() && r["people"][0]["view"]["x0"].is_number(), "shown by its first face: {r}");
    assert!(r["why"].is_null() && r["joiningBar"].is_number(), "{r}");
    let grid = m.grid();
    assert!(grid.is_disjoint(&set(&theirs)) && grid.is_disjoint(&set(&second)), "no face is in both places");
    assert!(grid.is_superset(&set(&too_few)), "the others stay where they were");
    let listed = m.s.execute("faces.unnamed", &json!({})).unwrap();
    assert_eq!((listed["total"].clone(), listed["inSuggestedPeople"].clone()), (json!(12), json!(56)), "{listed}");
    m.end();
}

#[test]
fn a_chain_of_look_alikes_never_joins_two_people() {
    let mut m = Made::new("suggested-chain");
    let (one, other) = (axis(3), axis(9));
    let a = m.unnamed(&one, 24, 0.5);
    // faces between the two, each like some of both
    for i in 0..=6 {
        let part = i as f32 / 6.0;
        let v = mix(&[(&one, 1.0 - part), (&other, part)]);
        m.unnamed(&v, 2, 0.1);
    }
    let b = m.unnamed(&other, 24, 0.5);
    m.done();
    let found = groups(&m.suggested());
    assert_eq!(found.len(), 2, "{found:?}");
    for g in &found {
        let (of_a, of_b) = (g.intersection(&set(&a)).count(), g.intersection(&set(&b)).count());
        assert!(of_a.min(of_b) == 0 && of_a.max(of_b) >= 20, "{of_a} faces of one and {of_b} of the other in one group");
    }
    m.end();
}

#[test]
fn people_who_look_alike_raise_the_bar_until_they_are_kept_apart() {
    let bar = |test: &str, alike: f32| {
        let mut m = Made::empty(test);
        let family = m.rng.unit();
        for i in 0..PEOPLE {
            let own = m.rng.unit();
            m.person(&name(i), &mix(&[(&family, alike), (&own, 1.0)]));
        }
        // two more of the family, whom nobody has named
        let own: Vec<Vec<f32>> = (0..2).map(|_| m.rng.unit()).collect();
        let theirs: Vec<Vec<Key>> = own.iter().map(|o| m.unnamed(&mix(&[(&family, alike), (o, 1.0)]), 24, 0.6)).collect();
        m.done();
        let r = m.suggested();
        for g in groups(&r) {
            assert!(theirs.iter().filter(|t| !g.is_disjoint(&set(t))).count() < 2, "two people in one group: {r}");
        }
        m.end();
        r["joiningBar"].as_f64().unwrap_or_else(|| panic!("{r}"))
    };
    let (apart, alike) = (bar("suggested-bar-apart", 0.0), bar("suggested-bar-alike", 1.0));
    assert!(alike > apart, "{alike} where people look alike, {apart} where they do not");
}

/// Check 1 alone: a face that was like most of a group when it joined, and is like few of its faces once the group has grown.
#[test]
fn a_face_that_is_like_few_of_the_finished_group_leaves_it() {
    let mut m = Made::new("suggested-check-few");
    let between = mix(&[(&axis(3), 1.0), (&axis(9), 1.0)]);
    let core = m.unnamed(&between, 12, 0.02);
    let odd = m.unnamed(&axis(9), 1, 0.02);
    let grown = m.unnamed(&axis(3), 24, 0.45);
    m.done();
    let found = groups(&m.suggested());
    assert_eq!(found, [&set(&core) | &set(&grown)]);
    assert!(m.grid().contains(&odd[0]), "it is back in the Unnamed faces");
    m.end();
}

/// Somebody of whom `neutral` pictures look like nobody named, and a few pictures lean to one named person or to another so that they
/// suggest them by themselves. All are near-identical, so that they are one stack, which suggests nobody.
fn between_two(test: &str, neutral: usize, to_first: usize, to_second: usize) -> (Made, Vec<Vec<Key>>) {
    let mut m = Made::new(test);
    let (a, b) = (m.people[0].clone(), m.people[1].clone());
    let own = m.rng.unit();
    let lean = |x: f32, y: f32| mix(&[(&own, 1.0), (&a, x), (&b, y)]);
    let faces =
        vec![m.unnamed(&lean(0.2, 0.2), neutral, 0.01), m.unnamed(&lean(0.75, 0.2), to_first, 0.01), m.unnamed(&lean(0.2, 0.75), to_second, 0.01)];
    m.done();
    (m, faces)
}

/// Check 2 alone: taking out the faces that suggest someone else would leave a group of twenty.
#[test]
fn a_group_whose_faces_name_two_people_is_held_back() {
    let (mut m, faces) = between_two("suggested-check-two", 24, 2, 2);
    let r = m.suggested();
    assert!(groups(&r).is_empty(), "{r}");
    let grid = m.grid();
    assert!(faces.iter().all(|f| grid.is_superset(&set(f))), "its faces are in the Unnamed faces");
    let listed = m.s.execute("faces.unnamed", &json!({})).unwrap()["faces"].clone();
    assert_eq!(
        (listed[0]["stack"]["count"].clone(), listed[0]["suggestion"].clone()),
        (json!(28), json!(null)),
        "and without a suggestion: {listed}"
    );
    m.end();
}

/// Check 3 alone: one face is not enough to hold the group back.
#[test]
fn a_face_that_suggests_another_person_than_most_leaves_the_group() {
    let (mut m, faces) = between_two("suggested-check-other", 24, 3, 1);
    let found = groups(&m.suggested());
    assert_eq!(found, [&set(&faces[0]) | &set(&faces[1])]);
    assert!(m.grid().contains(&faces[2][0]), "it is back in the Unnamed faces");
    m.end();
}

#[test]
fn with_too_few_named_faces_there_are_no_suggested_people_and_the_answer_says_why() {
    let mut m = Made::empty("suggested-few-named");
    for i in 0..3 {
        let who = m.rng.unit();
        m.person(&name(i), &who);
    }
    let someone = m.rng.unit();
    let theirs = m.unnamed(&someone, 30, 0.05);
    m.done();
    let r = m.suggested();
    assert_eq!((r["people"].clone(), r["why"].clone(), r["joiningBar"].clone()), (json!([]), json!("fewNamed"), json!(null)), "{r}");
    assert_eq!(m.grid(), set(&theirs), "they stay in the Unnamed faces");
    m.end();
}

#[test]
fn they_are_gathered_from_the_photos_the_people_view_shows_with_the_bar_of_the_whole_library() {
    let mut m = Made::new("suggested-scope");
    let someone = m.rng.unit();
    let theirs = m.unnamed(&someone, 48, 0.5);
    m.done();
    let everyone = m.suggested();
    // half of the photos
    let half: Vec<u64> = m.ids[..6].iter().map(|id| id.0).collect();
    for id in m.ids.clone() {
        let rating = if half.contains(&id.0) { 5 } else { 1 };
        m.s.execute("photo.rate", &json!({"ids": [id.0], "rating": rating})).unwrap();
    }
    m.s.execute("library.filter", &json!({"rating": 5})).unwrap();
    let r = m.s.execute("faces.suggestedPeople", &json!({"scope": "view"})).unwrap();
    let inside: BTreeSet<Key> = theirs.iter().copied().filter(|k| half.contains(&k.0)).collect();
    assert!(inside.len() >= 20 && inside.len() < 48, "{}", inside.len());
    assert_eq!(groups(&r), [inside], "{r}");
    assert_eq!(r["joiningBar"], everyone["joiningBar"]);
    m.end();
}

#[test]
fn naming_a_group_names_all_its_faces_in_one_undo_step_and_the_others_stay() {
    let mut m = Made::new("suggested-name");
    let (one, two) = (m.rng.unit(), m.rng.unit());
    let first = m.unnamed(&one, 30, 0.6);
    let second = m.unnamed(&two, 25, 0.6);
    m.done();
    let r = m.suggested();
    let suggestions = m.s.execute("faces.unnamed", &json!({})).unwrap()["faces"].clone();
    let faces: Vec<Value> = groups(&r)[0].iter().map(|(p, i)| json!({"photo": p, "index": i})).collect();
    m.s.execute("faces.nameFaces", &json!({"faces": faces, "name": "Somebody New"})).unwrap();
    let people = m.s.execute("faces.people", &json!({})).unwrap();
    assert!(people["people"].as_array().unwrap().iter().any(|p| p["name"] == "Somebody New"), "{people}");
    // (at once, without waiting for anything to be worked out again)
    let now = m.s.execute("faces.suggestedPeople", &json!({"wait": false})).unwrap();
    assert_eq!(groups(&now), [set(&second)], "{now}");
    assert_eq!(groups(&m.suggested()), [set(&second)]);
    m.s.execute("edit.undo", &json!({})).unwrap();
    assert_eq!(groups(&m.suggested()), [set(&first), set(&second)], "one undo step brings all of them back");
    assert_eq!(m.s.execute("faces.unnamed", &json!({})).unwrap()["faces"], suggestions, "no single face's suggestion changed");
    m.end();
}

fn listed(faces: &[Key]) -> Value {
    json!({"faces": faces.iter().map(|(p, i)| json!({"photo": p, "index": i})).collect::<Vec<_>>()})
}

fn undo_label(s: &Session) -> Option<String> {
    s.undo.last().map(|e| e.label.clone())
}

#[test]
fn faces_taken_out_go_back_to_the_unnamed_faces_in_one_undo_step_and_can_stack_and_be_named_there() {
    let mut m = Made::new("suggested-out");
    let someone = m.rng.unit();
    let mut theirs = m.unnamed(&someone, 28, 0.6);
    let twins = m.unnamed(&someone, 2, 0.05);
    theirs.extend(&twins);
    m.done();
    assert_eq!(groups(&m.suggested()), [set(&theirs)]);
    let steps = m.s.undo.len();
    // (one of them twice, a photo that is not there, and a named face)
    let mut asked = twins.clone();
    asked.extend([twins[0], (999_999, 0), (m.ids[0].0, 0)]);
    let r = m.s.execute("faces.takeOut", &listed(&asked)).unwrap();
    assert_eq!((r["takenOut"].clone(), m.s.undo.len()), (json!(2), steps + 1), "{r}");
    // at once, without waiting for the groups to be made again
    let now = m.s.execute("faces.suggestedPeople", &json!({"wait": false})).unwrap();
    assert_eq!(groups(&now), [set(&theirs[..28])], "{now}");
    assert_eq!(groups(&m.suggested()), [set(&theirs[..28])]);
    let unnamed = m.s.execute("faces.unnamed", &json!({})).unwrap();
    assert!(entries(&unnamed).iter().any(|e| set(e) == set(&twins)), "one stack: {unnamed}");
    m.s.execute("edit.undo", &json!({})).unwrap();
    assert_eq!(groups(&m.suggested()), [set(&theirs)], "one undo step puts both back");
    m.s.execute("edit.redo", &json!({})).unwrap();
    m.s.execute("faces.nameFaces", &json!({"faces": listed(&twins)["faces"], "name": "Somebody New"})).unwrap();
    assert!(m.grid().is_disjoint(&set(&twins)));
    m.end();
}

#[test]
fn a_face_taken_out_joins_no_group_again_until_it_has_been_named() {
    let mut m = Made::new("suggested-out-stays");
    let someone = m.rng.unit();
    let mut theirs = m.unnamed(&someone, 30, 0.5);
    m.done();
    m.suggested();
    let out = theirs.remove(0);
    m.s.execute("faces.takeOut", &listed(&[out])).unwrap();
    // new faces of theirs arrive
    theirs.extend(m.unnamed(&someone, 12, 0.5));
    m.done();
    assert_eq!(groups(&m.suggested()), [set(&theirs)]);
    // everything is worked out again from nothing
    m.s.faces.arrange.reset();
    assert_eq!(groups(&m.suggested()), [set(&theirs)]);
    assert!(m.grid().contains(&out));
    // named by mistake and not named again: it is as any other unnamed face
    for name in [json!("Somebody New"), json!(null)] {
        m.s.execute("faces.setName", &json!({"id": out.0, "index": out.1, "name": name})).unwrap();
    }
    theirs.push(out);
    assert_eq!(groups(&m.suggested()), [set(&theirs)]);
    m.end();
}

#[test]
fn taking_out_changes_nothing_when_there_is_nothing_to_take_out() {
    let mut m = Made::new("suggested-out-none");
    let someone = m.rng.unit();
    let theirs = m.unnamed(&someone, 1, 0.5);
    m.done();
    let named = (m.ids[0].0, 0);
    let steps = m.s.undo.len();
    for bad in [json!({}), json!({"faces": []}), json!({"faces": [{"photo": 1}]}), listed(&[(999_999, 0)]), listed(&[named])] {
        assert!(m.s.execute("faces.takeOut", &bad).is_err(), "{bad}");
    }
    assert_eq!(m.s.undo.len(), steps);
    m.s.execute("faces.takeOut", &listed(&theirs)).unwrap();
    let r = m.s.execute("faces.takeOut", &listed(&theirs)).unwrap();
    assert_eq!((r["takenOut"].clone(), m.s.undo.len()), (json!(0), steps + 1), "out already: {r}");
    m.end();
}

fn rows(s: &mut Session) -> Vec<Value> {
    let tasks = s.execute("activity.list", &json!({})).unwrap();
    tasks["tasks"].as_array().unwrap().iter().filter(|t| t["kind"] == "faceGather").cloned().collect()
}

/// Ask without waiting, taking in what finishes, until `done` says so of the answer.
fn until(s: &mut Session, what: &str, done: impl Fn(&Value) -> bool) -> Value {
    let end = std::time::Instant::now() + std::time::Duration::from_secs(60);
    loop {
        s.execute("faces.pump", &json!({})).unwrap();
        let r = s.execute("faces.suggestedPeople", &json!({"wait": false})).unwrap();
        if done(&r) {
            return r;
        }
        assert!(std::time::Instant::now() < end, "{what}: {r}");
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
}

#[test]
fn gathering_goes_on_after_the_order_with_a_row_of_its_own_and_can_be_cancelled_and_started_again() {
    let mut m = Made::new("suggested-background");
    let someone = m.rng.unit();
    let theirs = m.unnamed(&someone, 30, 0.6);
    m.done();
    let hold = Arc::new(AtomicBool::new(true));
    m.s.faces.arrange.gathering.hold = Some(hold.clone());
    let first = m.s.execute("faces.suggestedPeople", &json!({"wait": false})).unwrap();
    assert_eq!(
        (first["gathering"].clone(), first["complete"].clone(), first["why"].clone()),
        (json!(true), json!(false), json!("notYet")),
        "{first}"
    );
    let order = loop {
        let r = m.s.execute("faces.unnamed", &json!({"wait": false})).unwrap();
        if r["complete"] == true {
            break r;
        }
        m.s.execute("faces.pump", &json!({})).unwrap();
        std::thread::sleep(std::time::Duration::from_millis(2));
    };
    assert_eq!(order["total"], 30, "the faces are in the Unnamed faces until the group is there: {order}");
    let row = rows(&mut m.s);
    assert_eq!((row.len(), row[0]["cancellable"].clone()), (1, json!(true)), "{row:?}");
    m.s.execute("activity.cancel", &json!({"id": row[0]["id"]})).unwrap();
    let r = until(&mut m.s, "cancelled", |r| r["gathering"] == false);
    assert_eq!((r["stopped"].clone(), r["complete"].clone(), r["people"].clone()), (json!(true), json!(false), json!([])), "{r}");
    assert!(rows(&mut m.s).is_empty(), "nothing starts it again by itself");
    hold.store(false, Ordering::Relaxed);
    let r = m.s.execute("faces.suggestedPeople", &json!({"wait": false, "restart": true})).unwrap();
    assert_eq!(r["gathering"], true, "{r}");
    let r = until(&mut m.s, "started again", |r| r["complete"] == true);
    assert_eq!(groups(&r), [set(&theirs)]);
    m.end();
}

#[test]
fn a_later_run_compares_only_what_is_new() {
    let mut m = Made::new("suggested-again");
    let someone = m.rng.unit();
    let mut theirs = m.unnamed(&someone, 30, 0.6);
    m.done();
    m.suggested();
    let cold = m.s.faces.arrange.gathering.compared;
    // a naming changes who is counted, not how alike any two faces are
    m.s.execute("faces.setName", &json!({"id": theirs[0].0, "index": theirs[0].1, "name": name(0)})).unwrap();
    let r = m.suggested();
    assert_eq!(groups(&r), [set(&theirs[1..])], "{r}");
    assert_eq!(m.s.faces.arrange.gathering.compared, 0, "of {cold}");
    m.s.execute("edit.undo", &json!({})).unwrap();
    // the scan finds one more
    theirs.extend(m.unnamed(&someone, 1, 0.6));
    m.done();
    let r = m.suggested();
    assert_eq!(groups(&r), [set(&theirs)], "{r}");
    let new = m.s.faces.arrange.gathering.compared;
    assert!(new > 0 && new * 10 < cold, "{new} comparisons, {cold} the first time");
    m.end();
}
