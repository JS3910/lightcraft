//! The scores behind **More** on a person's page, kept from one ask to the next, so that a change is paid for by what it
//! changed and not by every unnamed face against every face of the person again.
//!
//! A face's score is the mean of the person's faces closest to it ([`matching::person_score`]). [`LookAlikes`] keeps those
//! closest similarities for each unnamed face. A face the person gained is one comparison for each unnamed face; a face
//! they lost is one too, and only the unnamed faces it was among the closest of are scored against everybody again. The
//! scores are exactly what scoring from scratch gives (the tests compare after every step of random changes).
//!
//! Faces are told apart by their embedding: the index hands out the same shared embedding for a face until the face is
//! embedded again, and what is kept here holds on to it, so its address can't come to mean another face meanwhile.

use std::collections::HashMap;
use std::sync::Arc;

use lightcraft_faces::matching::{self, Nearest};
use rayon::prelude::*;

type Embedding = Arc<[f32]>;

fn address(e: &Embedding) -> usize {
    e.as_ptr().addr()
}

/// The unnamed faces scored against one person: the last one asked about.
#[derive(Default)]
pub(crate) struct LookAlikes {
    /// The person's lower-cased name.
    key: String,
    /// Their faces when the scores were worked out, and how many times each is named (two regions can share one box).
    gallery: HashMap<usize, (Embedding, usize)>,
    nearest: HashMap<usize, (Embedding, Nearest)>,
    /// How many comparisons of two faces the last [`LookAlikes::scores`] made.
    #[cfg(test)]
    pub compared: usize,
}

impl LookAlikes {
    /// The score of each of `faces` against the person `key`, whose faces are `gallery`, in the order of `faces`. Faces not
    /// in `faces` are forgotten, so what is kept is bounded by what is asked about.
    pub fn scores(&mut self, key: &str, gallery: &[Embedding], faces: &[Embedding]) -> Vec<Option<f32>> {
        let mut now: HashMap<usize, (Embedding, usize)> = HashMap::with_capacity(gallery.len());
        for e in gallery {
            now.entry(address(e)).or_insert_with(|| (e.clone(), 0)).1 += 1;
        }
        // what `a` has more of than `b`
        fn beyond<'a>(a: &'a HashMap<usize, (Embedding, usize)>, b: &HashMap<usize, (Embedding, usize)>) -> Vec<&'a [f32]> {
            a.iter().flat_map(|(at, (e, n))| std::iter::repeat_n(&e[..], n.saturating_sub(b.get(at).map_or(0, |(_, had)| *had)))).collect()
        }
        let (gained, lost) = (beyond(&now, &self.gallery), beyond(&self.gallery, &now));
        // another person, or so many other faces that starting over is no more work
        let fresh = self.key != key || gained.len() + lost.len() >= gallery.len();
        let refs: Vec<&[f32]> = gallery.iter().map(|e| &e[..]).collect();
        let full = |face: &[f32]| (Nearest::of(face, &refs, matching::TOP_FACES), refs.len());
        let old = &self.nearest;
        let done: Vec<(Nearest, usize)> = faces
            .par_iter()
            .map(|face| {
                let Some((_, kept)) = old.get(&address(face)).filter(|_| !fresh) else { return full(face) };
                let mut nearest = kept.clone();
                // (the lost ones first: they are known to be in what was kept, the gained ones are not)
                if !lost.iter().all(|e| nearest.forget(face, e)) {
                    let (again, work) = full(face);
                    return (again, work + lost.len());
                }
                for e in &gained {
                    nearest.see(face, e);
                }
                (nearest, lost.len() + gained.len())
            })
            .collect();
        #[cfg(test)]
        let compared = done.iter().map(|(_, work)| work).sum();
        let scores = done.iter().map(|(nearest, _)| nearest.score()).collect();
        let nearest = faces.iter().zip(done).map(|(e, (nearest, _))| (address(e), (e.clone(), nearest))).collect();
        *self = LookAlikes {
            key: key.to_string(),
            gallery: now,
            nearest,
            #[cfg(test)]
            compared,
        };
        scores
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Rng(u64);

    impl Rng {
        fn next(&mut self) -> u64 {
            self.0 ^= self.0 << 13;
            self.0 ^= self.0 >> 7;
            self.0 ^= self.0 << 17;
            self.0 >> 20
        }
        fn below(&mut self, n: usize) -> usize {
            self.next() as usize % n.max(1)
        }
        fn face(&mut self) -> Embedding {
            let v: Vec<f32> = (0..16).map(|_| self.below(2001) as f32 / 1000.0 - 1.0).collect();
            let n = v.iter().map(|x| x * x).sum::<f32>().sqrt().max(1e-6);
            v.into_iter().map(|x| x / n).collect()
        }
    }

    fn from_scratch(gallery: &[Embedding], faces: &[Embedding]) -> Vec<Option<f32>> {
        let refs: Vec<&[f32]> = gallery.iter().map(|e| &e[..]).collect();
        faces.iter().map(|f| matching::person_score(f, &refs, matching::TOP_FACES)).collect()
    }

    /// Naming, un-naming, rejecting, scanning and undoing in any order give what scoring from scratch gives, to the last bit.
    #[test]
    fn kept_scores_are_the_scores_from_scratch_after_any_changes() {
        for seed in 1..=40u64 {
            let mut rng = Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15));
            // (from one face on, so that a person with fewer faces than are averaged is met too)
            let mut people = [(0..1 + rng.below(12)).map(|_| rng.face()).collect::<Vec<_>>(), vec![rng.face(), rng.face()]];
            let mut faces: Vec<Embedding> = (0..60).map(|_| rng.face()).collect();
            let mut kept = LookAlikes::default();
            let mut who = 0;
            for step in 0..60 {
                let person = &mut people[who];
                match rng.below(8) {
                    // named, one or a few at once
                    0..=2 => {
                        for _ in 0..1 + rng.below(3) {
                            let at = rng.below(faces.len());
                            person.push(faces.swap_remove(at));
                        }
                    }
                    // a name taken off again
                    3 | 4 if !person.is_empty() => {
                        let at = rng.below(person.len());
                        faces.push(person.swap_remove(at));
                    }
                    // the same box named twice
                    5 if !person.is_empty() => person.push(person[rng.below(person.len())].clone()),
                    // a face that can't be compared
                    6 => person.push(vec![f32::NAN; 16].into()),
                    7 if rng.below(3) == 0 => who = 1 - who,
                    // the scan finds more
                    _ => faces.push(rng.face()),
                }
                while faces.len() < 20 {
                    faces.push(rng.face());
                }
                assert_eq!(kept.scores(&who.to_string(), &people[who], &faces), from_scratch(&people[who], &faces), "seed {seed}, step {step}");
            }
        }
    }

    #[test]
    fn a_change_costs_what_it_changed() {
        let mut rng = Rng(7);
        let mut ann: Vec<Embedding> = (0..200).map(|_| rng.face()).collect();
        let mut faces: Vec<Embedding> = (0..300).map(|_| rng.face()).collect();
        let mut kept = LookAlikes::default();
        kept.scores("ann", &ann, &faces);
        let all = kept.compared;
        kept.scores("ann", &ann, &faces);
        assert_eq!(kept.compared, 0, "nothing changed");
        // a face rejected her
        faces.pop();
        kept.scores("ann", &ann, &faces);
        assert_eq!(kept.compared, 0, "the other faces' scores are the same");
        // one is confirmed: one comparison for each of the others
        ann.extend(faces.pop());
        kept.scores("ann", &ann, &faces);
        assert_eq!(kept.compared, faces.len());
        // and taken back: only the faces it was among the closest of, and the face itself, are scored against all of hers
        faces.extend(ann.pop());
        kept.scores("ann", &ann, &faces);
        assert!(kept.compared < all / 4, "{} of {all}", kept.compared);
    }
}
