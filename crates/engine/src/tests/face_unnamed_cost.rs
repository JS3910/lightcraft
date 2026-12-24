//! What putting the Unnamed faces in confidence order costs: every embedded unnamed face is scored against every
//! named face. A timing harness, not a check: run it in a release build, with the numbers printed,
//! `cargo test --release -p lightcraft-engine --lib face_unnamed_cost -- --ignored --nocapture`
//! (`RAYON_NUM_THREADS=4` or `8` for a smaller machine).
//!
//! For each size it prints the first arrangement, what a naming costs and what the scan finding more faces costs, each as
//! the time `faces.unnamed` takes on the calling thread when asked not to wait (what the window waits for), and the time
//! until the order is complete (what runs on the thread of its own). It only uses commands, so it runs on older code too,
//! where the two are the same.

use std::time::{Duration, Instant};

use lightcraft_geom::Rect;
use lightcraft_meta::{Region, RegionKind};
use serde_json::{Value, json};

use super::face_recognize::{set_regions, setup, temp};
use crate::Session;

const DIM: usize = 512;

/// A small deterministic generator (xorshift64*), so the runs are comparable.
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> f32 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        (self.0.wrapping_mul(0x2545_F491_4F6C_DD1D) >> 40) as f32 / (1u64 << 24) as f32 - 0.5
    }
}

fn unit(v: Vec<f32>) -> Vec<f32> {
    let n = v.iter().map(|x| x * x).sum::<f32>().sqrt().max(1e-9);
    v.into_iter().map(|x| x / n).collect()
}

fn region_at(i: usize, name: Option<String>) -> Region {
    let (x0, y0) = ((i % 1000) as f64 * 0.0009, (i / 1000) as f64 * 0.0004);
    Region { rect: Rect { x0, y0, x1: x0 + 0.0005, y1: y0 + 0.0003 }, kind: RegionKind::Face, name, description: None, ..Default::default() }
}

/// What `faces.unnamed` took, and what it listed.
fn ask(s: &mut Session, wait: bool) -> (Duration, Value) {
    let started = Instant::now();
    let r = s.execute("faces.unnamed", &json!({"wait": wait})).unwrap();
    (started.elapsed(), r)
}

/// Ask without waiting, then wait for the order to be complete: the time on the calling thread, and until complete.
fn settle(s: &mut Session) -> (Duration, Duration) {
    let started = Instant::now();
    let (call, _) = ask(s, false);
    ask(s, true);
    (call, started.elapsed())
}

/// `unnamed` unnamed faces (half of them noisy copies of a named person's face, so they get suggestions) against
/// `named` named faces of `named / 10` people, on the demo's photos.
fn time(unnamed: usize, named: usize, clusters: usize) {
    let d = temp(&format!("unnamed-cost-{unnamed}-{clusters}"));
    let (mut s, _) = setup(&d, DIM as u64);
    s.execute("faces.index", &json!({"budgetMs": 0})).unwrap();
    let mut ids: Vec<_> = s.catalog.photos().map(|p| p.id).collect();
    ids.sort();
    // how much the faces that are suggested a named person differ from her: 0.17 makes them one person's faces, which stack with her name
    // (`LC_COST_SUGGESTED_NOISE=0.5` makes them only alike enough to be suggested her, which stack with nobody: the cost without them)
    let suggested_noise: f32 = std::env::var("LC_COST_SUGGESTED_NOISE").ok().and_then(|v| v.parse().ok()).unwrap_or(0.17);
    let mut rng = Rng(0x9E37_79B9_7F4A_7C15);
    let people: Vec<Vec<f32>> = (0..named / 10).map(|_| unit((0..DIM).map(|_| rng.next()).collect())).collect();
    // (the people nobody has named: the faces of a quarter of the unnamed ones, in `clusters` groups)
    let strangers: Vec<Vec<f32>> = (0..clusters).map(|_| unit((0..DIM).map(|_| rng.next()).collect())).collect();
    let mut per_photo: Vec<Vec<Region>> = vec![Vec::new(); ids.len()];
    let mut next = 0usize;
    // `count` more faces, from the `next`th on: the first `named` are named
    let mut add = |s: &mut Session, per_photo: &mut Vec<Vec<Region>>, count: usize, rng: &mut Rng| {
        let mut vectors = Vec::new();
        for i in next..next + count {
            let photo = i % ids.len();
            let Some(regions) = per_photo.get_mut(photo) else { continue };
            let stranger = clusters > 0 && i >= named && i % 4 == 1;
            let (name, base, noise) = if i < named {
                (Some(format!("Person {}", i % people.len())), i % people.len(), 0.4)
            } else if i % 2 == 0 {
                // (with stacks asked for, the faces of one named person that suggest her are as alike as one person's faces are, so that they form
                // stacks that carry her name too; without, they are only alike enough to be suggested her)
                (None, i % people.len(), if clusters > 0 { suggested_noise } else { 0.5 })
            } else {
                (None, usize::MAX, 0.0)
            };
            let noise = if stranger { 0.5 } else { noise };
            let v = match if stranger { strangers.get(i % clusters) } else { people.get(base) } {
                Some(p) => unit(p.iter().map(|x| x + noise * rng.next() * 0.2).collect()),
                None => unit((0..DIM).map(|_| rng.next()).collect()),
            };
            let region = region_at(regions.len(), name);
            vectors.push((photo, region.rect, v));
            regions.push(region);
        }
        next += count;
        for (id, regions) in ids.iter().zip(per_photo.iter()) {
            set_regions(s, *id, regions.clone());
        }
        for (photo, rect, v) in vectors {
            let Some(id) = ids.get(photo) else { continue };
            s.faces.index.insert(id.0, &rect, v);
        }
    };
    add(&mut s, &mut per_photo, named + unnamed, &mut rng);
    // the first arrangement: nothing is known yet
    let (first_call, r) = ask(&mut s, false);
    let first_started = Instant::now();
    ask(&mut s, true);
    let first = first_call + first_started.elapsed();
    let (idle, _) = ask(&mut s, false);
    let suggested = r["faces"].as_array().map_or(0, |f| f.iter().filter(|f| !f["suggestion"].is_null()).count());
    let listed = ask(&mut s, true).1;
    let suggested = suggested.max(listed["faces"].as_array().map_or(0, |f| f.iter().filter(|f| !f["suggestion"].is_null()).count()));
    // a naming (of the first face listed)
    // (confirmed as the person it is suggested: naming it as someone else would be a mistake in the named faces, which raises the
    // stacking bar and so starts the stacks afresh, as the docs say)
    let first_face = listed["faces"].as_array().and_then(|f| f.first());
    let first_face = first_face.expect("some face is listed");
    let (photo, index) = (first_face["photo"].as_u64().unwrap_or(0), first_face["index"].as_u64().unwrap_or(0));
    let who = first_face["suggestion"]["name"].as_str().unwrap_or("Person 0").to_string();
    s.execute("faces.setName", &json!({"id": photo, "index": index, "name": who})).unwrap();
    let after_first = (s.faces.arrange.stack_new, s.faces.arrange.stack_compared);
    let (naming_call, naming) = settle(&mut s);
    let after_naming = (s.faces.arrange.stack_new, s.faces.arrange.stack_compared);
    // More on the page of the first person (a person's page asks for the unnamed faces that look like them: out of scope here)
    let started = Instant::now();
    let page = s.execute("faces.person", &json!({"name": "Person 0"})).unwrap();
    let more = started.elapsed();
    let (their_faces, found) = (page["confirmed"].as_array().map_or(0, Vec::len), page["more"].as_array().map_or(0, Vec::len));
    // the scan finds more faces (2 % more)
    add(&mut s, &mut per_photo, unnamed / 50, &mut rng);
    let (refresh_call, refresh) = settle(&mut s);
    let after_refresh = (s.faces.arrange.stack_new, s.faces.arrange.stack_compared);
    // a person gets another name
    s.execute("faces.renamePerson", &json!({"from": "Person 1", "to": "Somebody Else"})).unwrap();
    let (rename_call, rename) = settle(&mut s);
    println!(
        "{unnamed} unnamed vs {named} named ({} people), {} threads, {suggested} of the {} listed suggested:",
        people.len(),
        rayon::current_num_threads(),
        listed["faces"].as_array().map_or(0, Vec::len)
    );
    println!("    first arrangement:       {first:>9.2?} until complete, {first_call:>9.2?} on the calling thread without waiting");
    // the stacks of the list that carry a suggested name, and how many faces they hold (a stack of 50 faces is one entry)
    let named_stacks: Vec<&Value> =
        listed["faces"].as_array().into_iter().flatten().filter(|f| f["stack"].is_object() && !f["suggestion"].is_null()).collect();
    let in_named_stacks: u64 = named_stacks.iter().filter_map(|f| f["stack"]["count"].as_u64()).sum();
    println!(
        "    stacks: {} in the list, {} of the {} listed carry a suggested name ({in_named_stacks} faces); faces looked at / comparisons made by the stacking at the bar {:.3}: first {:?}, after the naming {:?}, after the scan {:?}",
        listed["stacks"],
        named_stacks.len(),
        listed["faces"].as_array().map_or(0, Vec::len),
        s.faces.arrange.bar,
        after_first,
        after_naming,
        after_refresh
    );
    println!("    asked again unchanged:   {idle:>9.2?} on the calling thread");
    println!("    after one naming:        {naming:>9.2?} until complete, {naming_call:>9.2?} on the calling thread");
    println!("    More for a person of {their_faces} faces: {more:>9.2?} on the calling thread ({found} found)");
    println!("    scan finds {:>4} faces:   {refresh:>9.2?} until complete, {refresh_call:>9.2?} on the calling thread", unnamed / 50);
    println!("    after a rename:          {rename:>9.2?} until complete, {rename_call:>9.2?} on the calling thread");
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
#[ignore = "timing harness: run it in a release build and read the printed times"]
fn face_unnamed_cost() {
    for (unnamed, named) in [(10_000, 3_000), (30_000, 3_000), (60_000, 3_000), (30_000, 6_000)] {
        time(unnamed, named, 0);
    }
}

/// The same with stacks: a quarter of the unnamed faces are faces of people nobody has named, 50 faces of each (so they stack),
/// and the rest as above. The first arrangement includes the stacking; "after one naming" and "scan finds" show what it costs to
/// keep them.
#[test]
#[ignore = "timing harness: run it in a release build and read the printed times"]
fn face_unnamed_stacks_cost() {
    for (unnamed, named) in [(10_000, 3_000), (30_000, 6_000), (60_000, 3_000)] {
        time(unnamed, named, unnamed / 200);
    }
}

/// What the calibration of the stacking bar costs: counting how alike the faces of different people are, for `named` named faces of
/// `named / 10` people; the first time, then after a naming (one person gains a face), then after a merge of two people (two people
/// change). Each is the time of one `Calibration::bar`, on the threads rayon has.
#[test]
#[ignore = "timing harness: run it in a release build and read the printed times"]
fn face_calibration_cost() {
    use crate::faces_arrange::Person;
    use crate::faces_stack::Calibration;
    use std::sync::atomic::AtomicBool;
    let mut rng = Rng(0x9E37_79B9_7F4A_7C15);
    for named in [3_000usize, 6_000, 12_000] {
        let people = named / 10;
        let mut faces: Vec<Vec<std::sync::Arc<[f32]>>> = (0..people)
            .map(|_| {
                let centre = unit((0..DIM).map(|_| rng.next()).collect());
                (0..10).map(|_| std::sync::Arc::from(unit(centre.iter().map(|x| x + 0.4 * rng.next() * 0.2).collect()))).collect()
            })
            .collect();
        let build = |faces: &[Vec<std::sync::Arc<[f32]>>]| -> Vec<Person> {
            faces
                .iter()
                .enumerate()
                .map(|(i, fs)| {
                    let mut p = Person::new(lightcraft_catalog::PersonId(i as u64));
                    for (k, e) in fs.iter().enumerate() {
                        p.add(((i * 1000 + k) as u64, [0; 4], 0), e.clone());
                    }
                    p
                })
                .collect()
        };
        let quiet = AtomicBool::new(false);
        let mut calibration = Calibration::default();
        let started = Instant::now();
        let bar = calibration.bar(&build(&faces), &quiet).expect("not cancelled");
        let first = started.elapsed();
        // a naming: one more face for one person
        faces[3].push(std::sync::Arc::from(unit((0..DIM).map(|_| rng.next()).collect())));
        let started = Instant::now();
        calibration.bar(&build(&faces), &quiet);
        let naming = started.elapsed();
        // a merge: the faces of person 5 go to person 6
        let moved = std::mem::take(&mut faces[5]);
        faces[6].extend(moved);
        let started = Instant::now();
        calibration.bar(&build(&faces), &quiet);
        let merge = started.elapsed();
        // nothing changed
        let started = Instant::now();
        calibration.bar(&build(&faces), &quiet);
        let same = started.elapsed();
        println!(
            "{named} named faces of {people} people, {} threads: first {first:>9.2?} (bar {bar:.3}), after one naming {naming:>9.2?}, after a merge {merge:>9.2?}, unchanged {same:>9.2?}",
            rayon::current_num_threads()
        );
    }
}

/// What working out how strict the suggestions are costs in the largest libraries: 16,000 named faces of 180 people and 227,000
/// unnamed ones, two to a photo. The parts of a run it needs, on the threads rayon has: the unnamed faces against the named ones
/// (which the order needs too), the named faces each hidden in turn, the setting from the two, and the search for magnet faces (five
/// people have two odd faces each, which one unnamed face in a hundred looks like); the first time, then after one naming, then
/// unchanged. And what the calling thread waits for: listing the library's faces. First with as many faces of each person, then
/// with a few people who have most of them, as libraries have.
#[test]
#[ignore = "timing harness: run it in a release build and read the printed times"]
fn face_setting_cost() {
    for skewed in [false, true] {
        time_setting(skewed, None);
    }
}

/// The same library with its unnamed faces in shoots of eight near-identical ones: what stacking them all in one pool costs, and
/// suggesting a name for each stack; beside it, what stacking them apart by the name each would be suggested costs. Then with people
/// who look so much alike that most faces score near the bar against several of them, where the few people kept for each face
/// settle the least.
#[test]
#[ignore = "timing harness: run it in a release build and read the printed times"]
fn face_together_cost() {
    for alike in [1.0, 12.0] {
        time_setting(true, Some(alike));
    }
}

/// The size of the libraries [`largest`] makes: named faces, unnamed ones, and people named.
const LARGEST: (usize, usize, usize) = (16_000, 227_000, 180);

/// A library of [`LARGEST`], its folder, and its last photo. `shoots`: the unnamed faces are in shoots of near-identical ones, and the
/// first numbers of everybody count this many times.
fn largest(skewed: bool, shoots: Option<f32>) -> (Session, std::path::PathBuf, lightcraft_catalog::PhotoId) {
    use lightcraft_catalog::{Op, Photo, Source};

    let (named, unnamed, people) = LARGEST;
    let d = temp(&format!("setting-cost-{skewed}"));
    let (mut s, _) = setup(&d, DIM as u64);
    s.execute("faces.index", &json!({"budgetMs": 0})).unwrap();
    let mut rng = Rng(0x9E37_79B9_7F4A_7C15);
    let alike = |i: usize| if i < 8 { shoots.unwrap_or(1.0) } else { 1.0 };
    let centres: Vec<Vec<f32>> = (0..people * 3 + 5).map(|_| unit((0..DIM).map(|i| alike(i) * rng.next()).collect())).collect();
    let mut shoot = Vec::new();
    let mut faces = (0..named + unnamed).map(|i| {
        if shoots.is_some() && i > named && i % 8 != 0 {
            let v: &Vec<f32> = &shoot;
            return (region_at(i % 2, None), unit(v.iter().map(|x| x + 0.25 * rng.next() * 0.2).collect()));
        }
        // (a tenth of the unnamed faces are of the named people)
        let one = if skewed { (people as f64 * f64::from(rng.next() + 0.5).powi(3)) as usize % people } else { i % people };
        let who = if i < named || i % 10 == 0 { one } else { people + i % (people * 2) };
        // (the odd faces, and the strangers who look like them)
        let odd = if i < 10 { Some((i % 5, 0.15)) } else { (i >= named && i % 100 == 1).then_some((i / 100 % 5, 0.45)) };
        let who = odd.filter(|_| i < named).map_or(who, |(k, _)| 20 + k);
        let like: Vec<f32> = match odd {
            Some((k, part)) => unit(centres[people * 3 + k].iter().zip(&centres[20 + k]).map(|(x, y)| x + part * y).collect()),
            None => centres[who].clone(),
        };
        let v = unit(like.iter().map(|x| x + 0.5 * rng.next() * 0.2).collect());
        shoot.clone_from(&v);
        (region_at(i % 2, (i < named).then(|| format!("Person {who}"))), v)
    });
    let mut last = None;
    while let Some((first, a)) = faces.next() {
        let id = s.catalog.alloc_photo_id();
        let mut photo = Photo::new(id, Source::File { path: format!("{}.jpg", id.0) }, "a.jpg", "JPEG", 100, 100, "2026-10-24T00:00:00");
        s.faces.index.insert(id.0, &first.rect, a);
        photo.meta.regions.push(first);
        if let Some((second, b)) = faces.next() {
            s.faces.index.insert(id.0, &second.rect, b);
            photo.meta.regions.push(second);
        }
        s.catalog.apply(Op::AddPhoto { photo: Box::new(photo) }).unwrap();
        last = Some(id);
    }
    drop(faces);
    (s, d, last.expect("a photo"))
}

/// What gathering suggested people costs in the largest libraries: 16,000 named and 227,000 unnamed faces, the joining bar worked out
/// from all of them, and the faces of a view gathered (some of the unnamed ones that are suggested nobody, in their stacks): the
/// first time, unchanged, after one naming, and when the scan has found 2 % more. Then the same with people who look much alike.
#[test]
#[ignore = "timing harness: run it in a release build and read the printed times"]
fn face_gather_cost() {
    use std::collections::{HashMap, HashSet};
    use std::sync::atomic::AtomicBool;

    use crate::faces_arrange::{Ask, Settings, State};
    use crate::faces_joining::Library;
    use crate::faces_stack::{StackState, stack};
    use crate::faces_suggested::{Gather, Jobs};

    let quiet = AtomicBool::new(false);
    for (alike, view) in [(1.0, 5_000usize), (12.0, 30_000)] {
        let (mut s, d, last) = largest(true, Some(alike));
        let (mut state, mut stacked, mut jobs) = (State::default(), StackState::default(), Jobs::default());
        println!("{:?} named, unnamed, people (alike {alike}), {} threads:", LARGEST, rayon::current_num_threads());
        // (the scan has not found the last faces yet)
        let mut unseen: HashSet<u64> = s.catalog.photos().map(|p| p.id.0).filter(|id| id % 50 == 0 && *id != last.0).collect();
        for (sig, what) in ["first", "unchanged", "after one naming", "2 % more faces"].into_iter().enumerate() {
            if what == "after one naming" {
                s.execute("faces.setName", &json!({"id": last.0, "index": 0, "name": "Person 0"})).unwrap();
            }
            if what == "2 % more faces" {
                unseen.clear();
            }
            let library = s.faces.arrange.list(&s.catalog, &s.faces.index);
            let mut order = Ask::new(Settings { model: 1, threshold: 0.55, margin: 0.06 }, library, None).input();
            order.faces.retain(|f| !unseen.contains(&f.photo));
            let best = state.scorer.best(1, &order.people, &order.faces, &quiet, &|_, _| {}).expect("not cancelled");
            let own: HashMap<usize, usize> =
                best.iter().enumerate().filter_map(|(i, b)| b.suggestion(order.settings).map(|c| (i, c.person))).collect();
            let shown: Vec<usize> = (0..order.faces.len()).filter(|i| !own.contains_key(i)).take(view).collect();
            let bar = state.calibration.bar(&order.people, &quiet).expect("not cancelled");
            let faces: Vec<_> = shown.iter().map(|i| &order.faces[*i]).collect();
            let mut units: Vec<Vec<usize>> = stack(&mut stacked, &faces, bar, &quiet, &|_| {}).expect("not cancelled");
            let together: HashSet<usize> = units.iter().flatten().copied().collect();
            units.extend((0..shown.len()).filter(|i| !together.contains(i)).map(|i| vec![i]));
            units.iter_mut().flatten().for_each(|i| *i = shown[*i]);
            let entries = units.len();
            let started = Instant::now();
            jobs.offer(sig as u64 + 1, sig as u64 + 1, order, Gather { units, own, stack_bar: bar });
            jobs.start(&s.activity, true);
            let calling = started.elapsed();
            jobs.take_in(true);
            println!(
                "    {what}: {:.2?} until complete, {calling:.2?} on the calling thread; {entries} stacks and faces of {view} faces, {} comparisons, joining bar {:?}, {:?}",
                started.elapsed(),
                jobs.compared,
                jobs.bar(),
                jobs.why()
            );
            // (a part of the time above: the names that disagree with their look-alikes')
            let library = s.faces.arrange.list(&s.catalog, &s.faces.index);
            let order = Ask::new(Settings { model: 1, threshold: 0.55, margin: 0.06 }, library, None).input();
            let library = Library { model: 1, threshold: 0.55, people: &order.people, faces: &order.faces, stack_bar: bar };
            let started = Instant::now();
            let found = jobs.bar().map(|bar| jobs.joining().disagreeing(&library, bar).len());
            println!("        {:.2?} of it for the {found:?} named faces among somebody else's", started.elapsed());
        }
        drop(jobs);
        let _ = std::fs::remove_dir_all(&d);
    }
}

fn time_setting(skewed: bool, shoots: Option<f32>) {
    use std::sync::atomic::AtomicBool;

    use crate::faces_arrange::{Ask, Scores, Settings, State, stacks, suggest};
    use crate::faces_magnets::find;
    use crate::faces_setting::work_out;

    let (named, unnamed, people) = LARGEST;
    let (mut s, d, last) = largest(skewed, shoots);
    let (mut state, quiet) = (State::default(), AtomicBool::new(false));
    let mut apart: Vec<crate::faces_stack::StackState> = Vec::new();
    println!(
        "{named} named faces of {people} people (skewed: {skewed}, shoots: {shoots:?}), {unnamed} unnamed, {} threads:",
        rayon::current_num_threads()
    );
    let mut run = |s: &mut Session, what: &str| {
        let started = Instant::now();
        let library = s.faces.arrange.list(&s.catalog, &s.faces.index);
        let listing = started.elapsed();
        let ask = Ask::new(Settings { model: 1, threshold: 0.55, margin: 0.06 }, library, shoots.is_none().then(Vec::new));
        let started = Instant::now();
        let input = ask.input();
        let laid_out = started.elapsed();
        let started = Instant::now();
        let best = state.scorer.best(1, &input.people, &input.faces, &quiet, &|_, _| {}).expect("not cancelled");
        let scoring = started.elapsed();
        let started = Instant::now();
        let hidden = state.hidden.hidden(1, &input.people, &quiet, &|_, _| {}).expect("not cancelled");
        let hiding = started.elapsed();
        let started = Instant::now();
        let shown = work_out(input.settings, &input.people, &hidden, &best);
        let setting = started.elapsed();
        let started = Instant::now();
        let magnets = find(&state.scorer, &input, &best, &quiet).expect("not cancelled");
        let searching = started.elapsed();
        let suggested = best.iter().filter(|b| b.suggestion(input.settings).is_some()).count();
        println!(
            "    {what}: listing {listing:.2?} on the calling thread; laid out {laid_out:.2?}, unnamed faces {scoring:.2?}, hidden faces {hiding:.2?}, setting {setting:.2?} ({:.3}, {:.3}, {:?}), magnets {searching:.2?} ({} found, {suggested} suggestions at the counting setting)",
            shown.settings.threshold,
            shown.settings.margin,
            shown.measured,
            magnets.found.magnets.len()
        );
        if shoots.is_none() {
            return;
        }
        // as it was: the faces nobody is suggested for, and those suggested each person, stacked apart
        let mut pools: Vec<Vec<&crate::faces_arrange::Face>> = vec![Vec::new(); input.people.len() + 1];
        for (i, (face, b)) in input.faces.iter().zip(&best).enumerate() {
            let pool = magnets.suggestion(i, b, shown.settings).map_or(input.people.len(), |c| c.person);
            pools[pool].push(face);
        }
        let bar = state.calibration.bar(&input.people, &quiet).expect("not cancelled");
        let started = Instant::now();
        apart.resize_with(pools.len(), Default::default);
        let was: usize = pools
            .iter()
            .zip(&mut apart)
            .map(|(p, kept)| crate::faces_stack::stack(kept, p, bar, &quiet, &|_| {}).expect("not cancelled").len())
            .sum();
        let as_it_was = started.elapsed();
        let started = Instant::now();
        let found = stacks(&mut state, &input, &quiet, &|_| {}).expect("not cancelled");
        let stacking = started.elapsed();
        let started = Instant::now();
        let names = suggest(&state, &input, &Scores { best }, &magnets, &found, shown.settings, &quiet).expect("not cancelled");
        println!(
            "        stacked apart by suggestion {as_it_was:.2?} ({was} stacks); in one pool {stacking:.2?} ({} stacks), a name for each {:.2?} ({} faces suggested one); bar {bar:.3}",
            found.groups.len(),
            started.elapsed(),
            names.by_face.iter().flatten().count()
        );
    };
    run(&mut s, "first");
    s.execute("faces.setName", &json!({"id": last.0, "index": 0, "name": "Person 0"})).unwrap();
    run(&mut s, "after one naming");
    run(&mut s, "unchanged");
    let _ = std::fs::remove_dir_all(&d);
}
