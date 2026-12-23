//! How strict the suggestions are, worked out from the library: the bar and margin that pay off most there.
//!
//! A right suggestion saves far more work than a wrong one costs, so suggestions are loosened as long as each extra right
//! name costs at most [`WRONG_PER_RIGHT`] extra wrong ones. What a setting (a bar and a margin) gives is not known for the
//! unnamed faces, so it is worked out from three measurements:
//!
//! - **The named faces, each hidden in turn** ([`Hidden`]). A hidden face is compared with every named face of the other
//!   photos. With its own person among them it stands for an unnamed face of someone known: it gets the right name, a wrong one
//!   or none. With its own person left out it stands for a stranger, and any name is wrong.
//! - **The unnamed faces**, of which only the number that gets a suggestion is known.
//! - **The known share** ([`known_share`]): the part of the unnamed faces that belongs to someone named. At any setting the
//!   suggested part of the unnamed faces is that share of what known faces get and the rest of what strangers get, so the share
//!   is the one that fits best at several settings at once.
//!
//! The setting is then the one with the most right names among the unnamed faces less a tenth of the wrong ones ([`choose`]),
//! but never stricter than the [`floor`]: the known share can come out far too low, and nearly nobody would be suggested then.
//! It is looked for on a [`Grid`] around the model's own bar. With too little to measure it from ([`Why`]) the model's own bar
//! and margin apply, which are also what is meant by the *counting* setting.

use std::collections::HashSet;

use lightcraft_faces::matching;

use crate::faces_arrange::{Best, Person, Settings};

/// How many extra wrong names one extra right name may cost.
pub(crate) const WRONG_PER_RIGHT: f64 = 10.0;

/// The part of the strangers that may get a name however few of the unnamed faces seem to be of someone named ([`floor`]).
const STRANGERS_ALLOWED: f64 = 0.01;

/// Fewest named faces that can be found again (their person is named in another photo too) for a setting to be worked out.
pub(crate) const MIN_FACES: usize = 200;

/// Fewest people those faces have to be of: with fewer there are hardly any strangers to try.
pub(crate) const MIN_PEOPLE: usize = 10;

/// Fewest unnamed faces the known share is estimated from.
pub(crate) const MIN_UNNAMED: usize = 25;

/// The step between two bars or two margins of the grid, in thousandths.
const STEP: i32 = 5;
/// The bars tried, in steps from the model's own.
const BARS: std::ops::RangeInclusive<i32> = -30..=70;
/// How many margins are tried, from none up.
const MARGINS: i32 = 41;
/// The settings the known share is fitted at: every so many steps of the margin and of the bar, as places in the grid.
const FIT_MARGINS: [usize; 6] = [4, 8, 12, 16, 20, 24];
const FIT_BARS: [usize; 6] = [10, 20, 30, 40, 50, 60];

/// What a hidden named face shows: who it looks most like with its own person there, and with them left out.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Hidden {
    /// The place of its own person in the list of people.
    pub person: usize,
    pub known: Best,
    pub stranger: Best,
}

/// Why the model's own setting applies.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Why {
    /// Under [`MIN_FACES`] faces that can be found again, or [`MIN_PEOPLE`] people.
    FewNamed,
    /// Under [`MIN_UNNAMED`] unnamed faces.
    FewUnnamed,
    /// Known faces get names no more often than strangers do, so the known share cannot be told.
    NoDifference,
}

/// What a setting was worked out from, and what it is expected to give.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Measured {
    /// The part of the unnamed faces that belongs to someone named, 0 to 1.
    pub known_share: f64,
    /// How many of the unnamed faces are expected to be suggested the right name, and how many a wrong one.
    pub right: f64,
    pub wrong: f64,
    /// Of the hidden faces: the part of the known ones named right and named wrong, and the part of the strangers named.
    pub known_right: f64,
    pub known_wrong: f64,
    pub strangers_named: f64,
    /// The known share asked for a stricter setting than the [`floor`], which applies.
    pub at_floor: bool,
}

/// The setting suggestions are shown at.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Shown {
    pub settings: Settings,
    /// What it was worked out from, or why it is the model's own.
    pub measured: Result<Measured, Why>,
}

/// How much there is to measure from.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Sample {
    /// Named faces whose person is named in another photo too, and how many people they are of.
    pub faces: usize,
    pub people: usize,
    pub unnamed: usize,
}

impl Sample {
    pub fn of(people: &[Person], unnamed: usize) -> Sample {
        let mut out = Sample { unnamed, ..Sample::default() };
        for p in people.iter().filter(|p| in_two_photos(p)) {
            out.faces += p.faces.len();
            out.people += 1;
        }
        out
    }

    /// Whether it is enough, and what is missing when it is not.
    pub fn enough(&self) -> Result<(), Why> {
        if self.faces < MIN_FACES || self.people < MIN_PEOPLE {
            return Err(Why::FewNamed);
        }
        if self.unnamed < MIN_UNNAMED { Err(Why::FewUnnamed) } else { Ok(()) }
    }
}

/// Whether each face of `p` can be found again when its own photo is left out.
fn in_two_photos(p: &Person) -> bool {
    p.photos().collect::<HashSet<u64>>().len() >= 2
}

/// The bars and margins tried.
struct Grid {
    bars: Vec<f32>,
    margins: Vec<f32>,
}

impl Grid {
    /// Around the model's own bar: from 0.15 under it to 0.35 over it, and margins from 0 to 0.2.
    fn around(bar: f32) -> Grid {
        let bar = (bar * 1000.0).round() as i32;
        Grid { bars: BARS.map(|k| (bar + k * STEP) as f32 / 1000.0).collect(), margins: (0..MARGINS).map(|k| (k * STEP) as f32 / 1000.0).collect() }
    }

    /// The part of `faces` that gets a suggestion at each setting (a row of bars for each margin), as [`matching::passes`]
    /// decides it, of `total` faces.
    fn passing<'a>(&self, faces: impl Iterator<Item = &'a Best>, total: usize) -> Vec<f64> {
        let (rows, cols) = (self.margins.len(), self.bars.len());
        let mut n = vec![0f64; rows * cols];
        for b in faces {
            let Some(first) = b.first else { continue };
            let second = b.second.map(|c| c.score);
            // a face passes every bar up to its score, and every margin up to its lead: count it at the strictest of both
            let bar = self.bars.partition_point(|t| *t <= first.score);
            let margin = self.margins.partition_point(|m| matching::passes(first.score, second, f32::NEG_INFINITY, *m));
            if let (Some(row), Some(col)) = (margin.checked_sub(1), bar.checked_sub(1))
                && let Some(x) = n.get_mut(row * cols + col)
            {
                *x += 1.0;
            }
        }
        // ... and then at every looser setting
        for row in n.chunks_mut(cols) {
            for col in (1..cols).rev() {
                row[col - 1] += row[col];
            }
        }
        for at in (cols..n.len()).rev() {
            n[at - cols] += n[at];
        }
        n.iter().map(|x| x / total.max(1) as f64).collect()
    }
}

/// The rates of each setting of a grid: the part of the known faces named right and named wrong, of the strangers named, and
/// of the unnamed faces that get a suggestion.
struct Rates {
    right: Vec<f64>,
    wrong: Vec<f64>,
    strangers: Vec<f64>,
    unnamed: Vec<f64>,
}

/// The part of the unnamed faces that belongs to someone named: `unnamed = p (right + wrong) + (1 - p) strangers` at the
/// settings `fit`, by least squares. `None` when known faces and strangers get names equally often at all of them.
fn known_share(r: &Rates, fit: impl Iterator<Item = usize>) -> Option<f64> {
    let (mut up, mut down) = (0f64, 0f64);
    for i in fit {
        let (Some(right), Some(wrong), Some(strangers), Some(unnamed)) = (r.right.get(i), r.wrong.get(i), r.strangers.get(i), r.unnamed.get(i))
        else {
            continue;
        };
        let apart = right + wrong - strangers;
        up += (unnamed - strangers) * apart;
        down += apart * apart;
    }
    (down > 1e-9).then(|| (up / down).clamp(0.0, 1.0))
}

/// What the unnamed faces are expected to get at the setting `i`, as parts of them: right names and wrong ones.
fn expected(r: &Rates, share: f64, i: usize) -> Option<(f64, f64)> {
    Some((share * r.right.get(i)?, (1.0 - share) * r.strangers.get(i)? + share * r.wrong.get(i)?))
}

/// The setting with the most right names less a tenth of the wrong ones; of settings that are equally good the loosest (the
/// smallest margin, then the lowest bar).
fn choose(r: &Rates, share: f64) -> Option<usize> {
    let mut best: Option<(usize, f64)> = None;
    for i in 0..r.right.len() {
        let (right, wrong) = expected(r, share, i)?;
        let worth = right - wrong / WRONG_PER_RIGHT;
        // (a difference of a rounding error is none)
        if best.is_none_or(|(_, b)| worth > b + 1e-12) {
            best = Some((i, worth));
        }
    }
    best.map(|(i, _)| i)
}

/// The setting with the most right names among those that name at most [`STRANGERS_ALLOWED`] of the strangers (of equally good
/// ones the one that names the fewest strangers, then the loosest): what is shown is never stricter. `None` when every setting
/// names more of them.
fn floor(r: &Rates) -> Option<usize> {
    let mut best: Option<(usize, f64, f64)> = None;
    for (i, (right, strangers)) in r.right.iter().zip(&r.strangers).enumerate().filter(|(_, (_, s))| **s <= STRANGERS_ALLOWED) {
        if best.is_none_or(|(_, most, fewest)| *right > most || (*right == most && *strangers < fewest)) {
            best = Some((i, *right, *strangers));
        }
    }
    best.map(|(i, _, _)| i)
}

/// Whether the setting `i` is stricter than `than`: it names fewer strangers and fewer known faces right.
fn stricter(r: &Rates, i: usize, than: usize) -> bool {
    let less = |rate: &[f64]| rate.get(i) < rate.get(than);
    less(&r.strangers) && less(&r.right)
}

/// The setting for a library: `hidden` are its named faces, each hidden in turn, and `unnamed` who its unnamed faces look
/// most like. `counting` is the model's own setting, which it falls back to.
pub(crate) fn work_out(counting: Settings, people: &[Person], hidden: &[Hidden], unnamed: &[Best]) -> Shown {
    let own = |why| Shown { settings: counting, measured: Err(why) };
    if let Err(why) = Sample::of(people, unnamed.len()).enough() {
        return own(why);
    }
    let grid = Grid::around(counting.threshold);
    // a face whose person is in no other photo cannot be found again, whatever the setting: it only stands for a stranger
    let again: Vec<bool> = people.iter().map(in_two_photos).collect();
    let known: Vec<&Hidden> = hidden.iter().filter(|h| again.get(h.person).copied().unwrap_or(false)).collect();
    let is_right = |h: &&&Hidden| h.known.first.is_some_and(|c| c.person == h.person);
    let rates = Rates {
        right: grid.passing(known.iter().filter(is_right).map(|h| &h.known), known.len()),
        wrong: grid.passing(known.iter().filter(|h| !is_right(h)).map(|h| &h.known), known.len()),
        strangers: grid.passing(hidden.iter().map(|h| &h.stranger), hidden.len()),
        unnamed: grid.passing(unnamed.iter(), unnamed.len()),
    };
    let cols = grid.bars.len();
    let fit = FIT_MARGINS.iter().flat_map(|m| FIT_BARS.iter().map(move |b| m * cols + b));
    let Some(share) = known_share(&rates, fit) else { return own(Why::NoDifference) };
    let found = choose(&rates, share).and_then(|pays_off| {
        let least = floor(&rates).filter(|least| stricter(&rates, pays_off, *least));
        let i = least.unwrap_or(pays_off);
        let (right, wrong) = expected(&rates, share, i)?;
        let settings = Settings { threshold: *grid.bars.get(i % cols)?, margin: *grid.margins.get(i / cols)?, ..counting };
        let all = unnamed.len() as f64;
        let measured = Measured {
            known_share: share,
            right: right * all,
            wrong: wrong * all,
            known_right: *rates.right.get(i)?,
            known_wrong: *rates.wrong.get(i)?,
            strangers_named: *rates.strangers.get(i)?,
            at_floor: least.is_some(),
        };
        Some(Shown { settings, measured: Ok(measured) })
    });
    found.unwrap_or_else(|| own(Why::NoDifference))
}
