use std::sync::Arc;
use std::sync::atomic::AtomicBool;

use super::*;

/// A unit vector of 8 numbers from (place, value) pairs.
fn unit(parts: &[(usize, f32)]) -> Arc<[f32]> {
    let mut v = [0f32; 8];
    for (i, x) in parts {
        v[*i] = *x;
    }
    let n = v.iter().map(|x| x * x).sum::<f32>().sqrt();
    v.iter().map(|x| x / n).collect()
}

fn face(id: u64, e: Arc<[f32]>) -> Face {
    Face::new(id, [id, 0, 0, 0], 0, e, &[])
}

fn person(name: &str, faces: &[Arc<[f32]>]) -> Person {
    let mut p = Person::new(name.to_lowercase(), name.to_string());
    for (i, e) in faces.iter().enumerate() {
        p.add(name, (i as u64 + 1, [0; 4], 0), e.clone());
    }
    p
}

fn run(state: &mut StackState, faces: &[Face], bar: f32) -> Vec<Vec<u64>> {
    let refs: Vec<&Face> = faces.iter().collect();
    let found = stack(state, &refs, bar, &AtomicBool::new(false), &|_| {}).expect("not cancelled");
    found.into_iter().map(|s| s.into_iter().filter_map(|i| faces.get(i).map(|f| f.photo)).collect()).collect()
}

/// A vector whose cosine with the unit vector of place `a` is `c`, in the plane of places `a` and `b`.
fn at(c: f32, a: usize, b: usize, sign: f32) -> Arc<[f32]> {
    unit(&[(a, c), (b, sign * (1.0 - c * c).sqrt())])
}

#[test]
fn with_nobody_or_one_person_named_the_bar_is_the_fixed_minimum() {
    let mut c = Calibration::default();
    let none = AtomicBool::new(false);
    assert_eq!(c.bar(&[], &none), Some(0.75));
    // one person, however alike their own faces are: nobody to be told apart from
    let ann = person("Ann", &[unit(&[(0, 1.0)]), unit(&[(0, 1.0), (1, 0.01)])]);
    assert_eq!(c.bar(&[ann], &none), Some(0.75));
    // the minimum is clearly stricter than the suggestion bars of the known models (0.55 and 0.40)
    const { assert!(MIN_BAR >= 0.55 + 0.15) };
}

/// Ann and Bob with 40 faces each (1,600 pairs): 1,521 of the pairs between them are `like` alike, one pair is 0.99 alike when
/// `odd` is set, the others are not alike at all.
fn two_crowds(like: f32, odd: bool) -> Vec<Person> {
    let mut ann: Vec<Arc<[f32]>> = vec![unit(&[(2, 1.0)])];
    ann.extend((1..40).map(|_| unit(&[(0, 1.0)])));
    let mut bob: Vec<Arc<[f32]>> = vec![if odd { at(0.99, 2, 3, 1.0) } else { unit(&[(6, 1.0)]) }];
    bob.extend((1..40).map(|_| at(like, 0, 1, 1.0)));
    vec![person("Ann", &ann), person("Bob", &bob)]
}

#[test]
fn the_bar_is_the_999th_percentile_of_what_different_people_reach_plus_the_margin_within_a_floor_and_a_ceiling() {
    let none = AtomicBool::new(false);
    // 1,521 of 1,600 pairs are 0.78 alike: the bar is a little above that
    let bar = Calibration::default().bar(&two_crowds(0.78, false), &none).expect("bar");
    assert!((bar - 0.83).abs() < 0.005, "0.78 and the margin: {bar}");
    // ... and one pair of 0.99 far above the rest changes nothing (the highest similarity would give the ceiling)
    let odd = Calibration::default().bar(&two_crowds(0.78, true), &none).expect("bar");
    assert!((odd - 0.83).abs() < 0.005, "one pair among 1,600 is not the 99.9th percentile: {odd}");
    // the ceiling and the floor
    assert_eq!(Calibration::default().bar(&two_crowds(0.95, false), &none), Some(MAX_BAR));
    assert_eq!(Calibration::default().bar(&two_crowds(0.30, false), &none), Some(MIN_BAR));
    assert_eq!((MIN_BAR, MAX_BAR), (0.75, 0.85));
}

#[test]
fn with_too_few_pairs_of_different_people_the_bar_is_the_floor_however_alike_they_are() {
    // Ann and Bob each have two faces (4 pairs), the closest of Ann's to Bob's are 0.9 alike
    let ann = person("Ann", &[unit(&[(0, 1.0)]), at(0.2, 0, 3, 1.0)]);
    let bob = person("Bob", &[at(0.9, 0, 1, 1.0), unit(&[(5, 1.0)])]);
    assert_eq!(Calibration::default().bar(&[ann, bob], &AtomicBool::new(false)), Some(MIN_BAR));
}

#[test]
fn faces_086_alike_stack_even_when_two_people_in_the_library_reach_099() {
    let bar = Calibration::default().bar(&two_crowds(0.30, true), &AtomicBool::new(false)).expect("bar");
    let faces = [face(1, unit(&[(4, 1.0)])), face(2, at(0.86, 4, 5, 1.0))];
    let mut stacks = run(&mut StackState::default(), &faces, bar);
    stacks.iter_mut().for_each(|s| s.sort_unstable());
    assert_eq!(stacks, vec![vec![1, 2]], "bar {bar}");
}

/// How many pairs of faces of different people there are in each bin, the long way: a pair of faces of two people, one by one.
fn reference(people: &[Person]) -> Vec<u64> {
    let mut bins = vec![0u64; BINS];
    for (i, a) in people.iter().enumerate() {
        for b in people.iter().skip(i + 1) {
            for x in &a.faces {
                for y in &b.faces {
                    if let Some(bin) = matching::cosine(x, y).and_then(bin_of) {
                        bins[bin] += 1;
                    }
                }
            }
        }
    }
    bins
}

#[test]
fn after_every_change_the_counts_are_what_counting_everyone_again_gives() {
    let mut rng = 0x9E37_79B9_7F4A_7C15u64;
    let mut next = move |n: usize| {
        rng ^= rng >> 12;
        rng ^= rng << 25;
        rng ^= rng >> 27;
        (rng.wrapping_mul(0x2545_F491_4F6C_DD1D) >> 33) as usize % n
    };
    let mut named: Vec<(usize, Arc<[f32]>)> = Vec::new();
    let mut c = Calibration::default();
    for step in 0..120 {
        match next(4) {
            0 if !named.is_empty() => {
                let i = next(named.len());
                named.remove(i);
            }
            1 if !named.is_empty() => {
                let i = next(named.len());
                named[i].0 = next(6);
            }
            _ => {
                let who = next(6);
                let e = unit(&[(next(8), 1.0), (next(8), next(100) as f32 / 100.0)]);
                named.push((who, e));
            }
        }
        let people: Vec<Person> = (0..6)
            .filter_map(|p| {
                let mine: Vec<Arc<[f32]>> = named.iter().filter(|(who, _)| *who == p).map(|(_, e)| e.clone()).collect();
                (!mine.is_empty()).then(|| person(&format!("P{p}"), &mine))
            })
            .collect();
        let got = c.bar(&people, &AtomicBool::new(false)).expect("bar");
        let want = reference(&people);
        assert_eq!(c.counts(), want, "step {step}");
        assert_eq!(got, bar_from(&want), "step {step}");
    }
}

#[test]
fn a_chain_of_look_alikes_never_puts_the_ends_in_one_stack() {
    // A and B are 0.9 alike, B and C are 0.9 alike, A and C only 0.62
    // (whichever of them comes first: the search starts from the first one)
    for order in [[1, 2, 3], [1, 3, 2], [2, 1, 3], [2, 3, 1], [3, 1, 2], [3, 2, 1]] {
        let make = |id: u64| match id {
            1 => face(1, at(0.9, 0, 1, 1.0)),
            2 => face(2, unit(&[(0, 1.0)])),
            _ => face(3, at(0.9, 0, 1, -1.0)),
        };
        let faces: Vec<Face> = order.iter().map(|id| make(*id)).collect();
        let stacks = run(&mut StackState::default(), &faces, 0.8);
        assert!(stacks.iter().all(|s| !(s.contains(&1) && s.contains(&3))), "{order:?}: {stacks:?}");
        assert_eq!(stacks.len(), 1, "{order:?}: one of the two pairs is still a stack: {stacks:?}");
        assert_eq!(stacks[0].len(), 2, "{order:?}");
    }
}

#[test]
fn two_faces_are_a_stack_one_is_not_and_a_face_that_cannot_be_compared_is_left_alone() {
    let faces = [
        face(1, unit(&[(0, 1.0)])),
        face(2, at(0.95, 0, 1, 1.0)),
        face(3, unit(&[(4, 1.0)])),
        // an embedding of another length (another model) and one with a NaN
        face(4, Arc::from(vec![1.0f32, 0.0])),
        face(5, Arc::from(vec![f32::NAN; 8])),
    ];
    let stacks = run(&mut StackState::default(), &faces, 0.9);
    let mut one = stacks.first().cloned().unwrap_or_default();
    one.sort_unstable();
    assert_eq!((stacks.len(), one), (1, vec![1, 2]), "{stacks:?}");
}

#[test]
fn a_stack_has_its_most_typical_face_first_and_the_biggest_stack_comes_first() {
    // a pair far from everything, and three faces around a middle one
    let faces = [
        face(1, unit(&[(5, 1.0)])),
        face(2, unit(&[(5, 1.0), (6, 0.01)])),
        face(3, at(0.99, 0, 1, 1.0)),
        face(4, unit(&[(0, 1.0)])),
        face(5, at(0.99, 0, 1, -1.0)),
    ];
    let stacks = run(&mut StackState::default(), &faces, 0.9);
    assert_eq!(stacks.len(), 2, "{stacks:?}");
    assert_eq!(stacks[0].len(), 3, "the biggest first");
    assert_eq!(stacks[0][0], 4, "the one in the middle is the most typical");
}

#[test]
fn a_new_face_joins_without_comparing_the_old_faces_with_each_other_and_a_face_that_left_dissolves_its_stack() {
    // 40 unrelated faces, and a pair
    let mut faces: Vec<Face> =
        (0..40).map(|i| face(i + 10, unit(&[(i as usize % 6, 1.0), (((i as usize / 6) % 5) + 1, 0.3 * (i % 5) as f32)]))).collect();
    faces.push(face(1, unit(&[(7, 1.0), (6, 0.05)])));
    faces.push(face(2, unit(&[(7, 1.0), (6, 0.06)])));
    let mut state = StackState::default();
    let first = run(&mut state, &faces, 0.97);
    let cold = state.last_compared;
    assert!(first.iter().any(|s| s.contains(&1) && s.contains(&2)), "{first:?}");
    // the same faces again: nothing is new, nothing is compared
    assert_eq!(run(&mut state, &faces, 0.97), first);
    assert_eq!((state.last_new, state.last_compared), (0, 0));
    // one more face like the pair: it joins their stack, at a fraction of the first cost
    faces.push(face(3, unit(&[(7, 1.0), (6, 0.055)])));
    let grown = run(&mut state, &faces, 0.97);
    assert!(grown.iter().any(|s| s.len() == 3 && s.contains(&3)), "{grown:?}");
    assert!(state.last_compared * 10 < cold, "{} against {cold}", state.last_compared);
    // a face of the stack goes: the stack is looked at again and the two left are still a stack
    faces.retain(|f| f.photo != 1);
    let shrunk = run(&mut state, &faces, 0.97);
    assert!(shrunk.iter().any(|s| s.len() == 2 && s.contains(&2) && s.contains(&3)), "{shrunk:?}");
    // another bar starts afresh
    let strict = run(&mut state, &faces, 1.5);
    assert!(strict.is_empty() && state.last_new == faces.len(), "{strict:?}");
}

/// The stacks as the rule says them, the long way: each face in turn takes the faces without a stack that are like it, the most alike
/// first, when they are like every face it took before.
fn by_the_rule(faces: &[Face], bar: f32) -> Vec<Vec<u64>> {
    let like = |a: usize, b: usize| matching::cosine(&faces[a].embedding, &faces[b].embedding).unwrap_or(-1.0);
    let mut stacked = vec![false; faces.len()];
    let mut out = Vec::new();
    for f in 0..faces.len() {
        if stacked[f] {
            continue;
        }
        let mut near: Vec<usize> = (0..faces.len()).filter(|g| *g != f && !stacked[*g] && like(f, *g) >= bar).collect();
        near.sort_by(|a, b| like(f, *b).total_cmp(&like(f, *a)));
        let mut members = vec![f];
        for g in near {
            if members.iter().all(|m| like(*m, g) >= bar) {
                members.push(g);
            }
        }
        if members.len() > 1 {
            members.iter().for_each(|m| stacked[*m] = true);
            out.push(members.iter().map(|m| faces[*m].photo).collect());
        }
    }
    out
}

#[test]
fn the_stacks_of_many_faces_are_those_comparing_every_pair_one_by_one_gives() {
    // (more faces than are compared at a time, in either direction; few numbers a face, so that many are nearly alike enough)
    let mut made = Made { rng: 0x9E37_79B9_7F4A_7C15, dim: 12, next: 0 };
    let faces = made.library(2500, 300, 0.55);
    let norm = |mut v: Vec<Vec<u64>>| {
        v.iter_mut().for_each(|s| s.sort_unstable());
        v.sort();
        v
    };
    let want = norm(by_the_rule(&faces, 0.8));
    assert!(want.len() > 100 && want.iter().any(|s| s.len() > 10), "{}", want.len());
    assert_eq!(norm(run(&mut StackState::default(), &faces, 0.8)), want);
}

#[test]
fn one_person_in_tens_of_thousands_of_photos_fills_whole_stacks_and_a_new_face_finds_the_one_with_room() {
    let one = unit(&[(0, 1.0)]);
    let mut faces: Vec<Face> = (1..=20_000).map(|id| face(id, one.clone())).collect();
    let mut state = StackState::default();
    let sizes = |stacks: Vec<Vec<u64>>| stacks.iter().map(Vec::len).collect::<Vec<_>>();
    let first = sizes(run(&mut state, &faces, 0.8));
    assert_eq!((first.len(), first.iter().sum::<usize>()), (20_000usize.div_ceil(MAX_STACK), 20_000), "every stack but the last is full: {first:?}");
    faces.push(face(20_001, one));
    let grown = sizes(run(&mut state, &faces, 0.8));
    assert_eq!((grown.len(), grown.iter().sum::<usize>()), (first.len(), 20_001), "{grown:?}");
}
#[test]
fn a_cancelled_call_leaves_what_was_kept_as_it_was() {
    let faces = [face(1, unit(&[(0, 1.0)])), face(2, unit(&[(0, 1.0), (1, 0.01)]))];
    let mut state = StackState::default();
    assert_eq!(run(&mut state, &faces, 0.9).len(), 1);
    let refs: Vec<&Face> = faces.iter().collect();
    assert!(stack(&mut state, &refs, 0.9, &AtomicBool::new(true), &|_| {}).is_none());
    assert_eq!(state.stacks.len(), 1, "the stack that was kept is still kept");
}

/// Made-up faces of the shape a real library has, for [`every_pair_cost`]: people with a few to hundreds of shoots, a shoot of one to
/// a few dozen faces that are close to its own centre. `one_person` more faces are all one person, `spread` away from one centre.
struct Made {
    rng: u64,
    dim: usize,
    next: u64,
}

impl Made {
    fn uniform(&mut self) -> f32 {
        self.rng ^= self.rng >> 12;
        self.rng ^= self.rng << 25;
        self.rng ^= self.rng >> 27;
        (self.rng.wrapping_mul(0x2545_F491_4F6C_DD1D) >> 40) as f32 / (1u64 << 24) as f32
    }

    /// A unit vector `spread` away from `centre` in a direction of its own (two of them are 1 / (1 + spread²) alike).
    fn near(&mut self, centre: &[f32], spread: f32) -> Vec<f32> {
        let unit = |v: Vec<f32>| -> Vec<f32> {
            let n = v.iter().map(|x| x * x).sum::<f32>().sqrt().max(1e-9);
            v.into_iter().map(|x| x / n).collect()
        };
        let noise = unit((0..self.dim).map(|_| self.uniform() - 0.5).collect());
        unit(centre.iter().zip(noise).map(|(c, n)| c + spread * n).collect())
    }

    fn face(&mut self, e: Vec<f32>) -> Face {
        self.next += 1;
        face(self.next, e.into())
    }

    fn library(&mut self, count: usize, one_person: usize, spread: f32) -> Vec<Face> {
        let nowhere = vec![0f32; self.dim];
        let mut out: Vec<Face> = Vec::with_capacity(count);
        let them = self.near(&nowhere, 1.0);
        for _ in 0..one_person {
            let e = self.near(&them, spread);
            out.push(self.face(e));
        }
        while out.len() < count {
            let person = self.near(&nowhere, 1.0);
            let shoots = 1 + (self.uniform().powi(6) * 400.0) as usize;
            for _ in 0..shoots {
                let shoot = self.near(&person, 0.8);
                let faces = if self.uniform() < 0.83 { 1 } else { 2 + (self.uniform().powi(3) * 24.0) as usize };
                for _ in 0..faces {
                    let spread = 0.2 + 0.5 * self.uniform();
                    let e = self.near(&shoot, spread);
                    out.push(self.face(e));
                }
            }
        }
        out.truncate(count);
        // (a library is in the order of its photos, not of its people)
        for i in (1..out.len()).rev() {
            let j = (self.uniform() * (i + 1) as f32) as usize;
            out.swap(i, j.min(i));
        }
        out
    }
}

/// What stacking costs at the size of a large library. A timing harness, not a check: run it in a release build and read what it
/// prints, `cargo test --release -p lightcraft-engine --lib every_pair_cost -- --ignored --nocapture` (`RAYON_NUM_THREADS=16`).
/// `LC_STACK_FACES` (240000), `LC_STACK_DIM` (128), and `LC_STACK_ONE` faces (0) of one person `LC_STACK_SPREAD` (0.2) from their
/// centre: 0.2 is near-identical photos, 0.55 is a person whose faces are about as alike as the bar.
#[test]
#[ignore = "timing harness: run it in a release build and read the printed times"]
fn every_pair_cost() {
    use std::time::{Duration, Instant};
    let of = |name: &str, or: f32| std::env::var(name).ok().and_then(|v| v.parse::<f32>().ok()).unwrap_or(or);
    let (count, dim) = (of("LC_STACK_FACES", 240_000.0) as usize, of("LC_STACK_DIM", 128.0) as usize);
    let (one, spread) = (of("LC_STACK_ONE", 0.0) as usize, of("LC_STACK_SPREAD", 0.2));
    let mut made = Made { rng: 0x9E37_79B9_7F4A_7C15, dim, next: 0 };
    let all = made.library(count + 1000, one, spread);
    let refs: Vec<&Face> = all.iter().collect();
    let old = &refs[..count];
    println!("{count} faces of {dim} numbers, {one} of one person at {spread}, {} threads", rayon::current_num_threads());
    let mut state = StackState::default();
    let mut timed = |what: &str, faces: &[&Face]| {
        let started = Instant::now();
        let stacks = stack(&mut state, faces, MIN_BAR, &AtomicBool::new(false), &|_| {}).expect("not cancelled");
        let took = started.elapsed();
        let stacked: usize = stacks.iter().map(Vec::len).sum();
        println!(
            "    {what}: {took:.2?}, {} tiles, {} stacks, the biggest {:?}, {:.1} million comparisons",
            faces.len() - stacked + stacks.len(),
            stacks.len(),
            stacks.iter().take(3).map(Vec::len).collect::<Vec<_>>(),
            state.last_compared as f64 / 1e6
        );
        took
    };
    let first = timed("every face", old);
    timed("1,000 faces more", &refs);
    timed("nothing new", &refs);
    // how long a run goes on after it was cancelled, at five moments of it
    let waits: Vec<Duration> = (1..=5u32)
        .map(|i| {
            let cancel = AtomicBool::new(false);
            std::thread::scope(|s| {
                let run = s.spawn(|| {
                    let done = stack(&mut StackState::default(), old, MIN_BAR, &cancel, &|_| {}).is_some();
                    (done, Instant::now())
                });
                std::thread::sleep(first * i / 6);
                let asked = Instant::now();
                cancel.store(true, std::sync::atomic::Ordering::Relaxed);
                run.join().map_or(Duration::MAX, |(_, ended)| ended.saturating_duration_since(asked))
            })
        })
        .collect();
    println!("    ended after a cancel: {waits:.0?}");
}
