//! The joining bar: how alike two faces have to be for [`crate::faces_gather`] to count them as one person's, worked out from the
//! library itself. All its faces, the named ones among the unnamed as if nobody had named them, are gathered at each of a row of
//! bars. In the groups of [`BIG`] faces or more the named faces then say how often a group mixes people: those of others than the
//! person most of its named faces are of. The bar is the lowest one at which that is at most [`MIXED`] of them.
//!
//! The whole library counts, whatever the People view shows. A naming changes who is counted and not how alike two faces are, so
//! it costs no comparison; new faces are compared with the others.

use std::collections::{HashMap, HashSet};
use std::sync::atomic::AtomicBool;

use crate::faces_arrange::{Face, Key, Person};
use crate::faces_gather::Groups;
use crate::faces_stack::{StackState, stack};

/// Fewest faces of a group that counts, here and as a suggested person.
pub(crate) const BIG: usize = 20;

/// The part of the named faces in big groups that may be of someone else than the group's main person.
const MIXED: f64 = 0.01;

/// Fewest named faces in big groups a bar is judged by: with fewer, one in a hundred cannot be told.
pub(crate) const MIN_COUNTED: usize = 100;

/// The bars tried, in steps of [`STEP`] thousandths from the model's own: from 0.15 under it to 0.35 over it, as the setting the
/// suggestions are shown at is looked for.
const BARS: std::ops::RangeInclusive<i32> = -6..=14;
const STEP: i32 = 25;

/// What is kept from one run to the next.
#[derive(Default)]
pub(crate) struct Joining {
    model: u64,
    groups: Option<Groups>,
    /// How many comparisons of two faces the last [`Joining::bar`] made to gather them (without those that made the stacks it began
    /// with).
    pub compared: usize,
}

/// The library the bar is worked out from.
pub(crate) struct Library<'a> {
    /// The model of the embeddings, and its own bar.
    pub model: u64,
    pub threshold: f32,
    pub people: &'a [Person],
    /// The unnamed faces.
    pub faces: &'a [Face],
    /// The bar the stacks are made at.
    pub stack_bar: f32,
}

impl Joining {
    /// The bar for `library`: `Some(None)` when there is none to go by. `None` when `cancel` was set. `progress` is told which part of
    /// the work is done.
    pub fn bar(&mut self, library: &Library, cancel: &AtomicBool, progress: &(dyn Fn(f64) + Sync)) -> Option<Option<f32>> {
        let named: Vec<Face> = library.people.iter().flat_map(Person::unnamed).collect();
        let all: Vec<&Face> = library.faces.iter().chain(&named).collect();
        let ids = Groups::ids(all.iter().copied());
        let groups = match self.groups.take().filter(|g| self.model == library.model && !g.is_worn(&ids)) {
            Some(mut groups) => {
                groups.forget_cost();
                groups.keep(&ids);
                groups.place(&all.iter().map(|f| vec![*f]).collect::<Vec<_>>(), cancel, progress)?;
                groups
            }
            None => {
                let near = (library.threshold * 1000.0).round() as i32;
                let mut groups = Groups::new(BARS.map(|k| (near + k * STEP) as f32 / 1000.0).collect());
                // (the stacks are half of the work, the gathering the other half)
                let part = |n: usize| progress(n as f64 / all.len().max(1) as f64 / 2.0);
                let stacks = stack(&mut StackState::default(), &all, library.stack_bar, cancel, &part)?;
                let stacked: HashSet<usize> = stacks.iter().flatten().copied().collect();
                let singles = (0..all.len()).filter(|i| !stacked.contains(i)).map(|i| vec![i]);
                let units: Vec<Vec<&Face>> =
                    stacks.iter().cloned().chain(singles).map(|u| u.iter().filter_map(|i| all.get(*i).copied()).collect()).collect();
                groups.place(&units, cancel, &|part| progress(0.5 + part / 2.0))?;
                groups
            }
        };
        let who: HashMap<(Key, u64), usize> =
            library.people.iter().enumerate().flat_map(|(i, p)| p.unnamed().map(move |f| ((f.key(), f.look), i))).collect();
        let bar = lowest(&groups, &who);
        self.compared = groups.compared;
        (self.model, self.groups) = (library.model, Some(groups));
        Some(bar)
    }
}

/// The lowest bar of `groups` at which at most [`MIXED`] of the named faces in big groups are of someone else (`who` says whose each
/// is), and at every higher one too: far down, where everybody is one group, the share can come out low by chance. Bars with too few
/// of them to tell are passed over.
fn lowest(groups: &Groups, who: &HashMap<(Key, u64), usize>) -> Option<f32> {
    let mut found = None;
    for (n, bar) in groups.bars().iter().enumerate().rev() {
        let mut of: HashMap<u32, HashMap<usize, usize>> = HashMap::new();
        for (face, group) in groups.at(n) {
            if let Some(person) = who.get(&face).filter(|_| groups.size(n, group) >= BIG) {
                *of.entry(group).or_default().entry(*person).or_default() += 1;
            }
        }
        let counted: usize = of.values().flat_map(HashMap::values).sum();
        let main: usize = of.values().filter_map(|people| people.values().max()).sum();
        if counted < MIN_COUNTED {
            continue;
        }
        if (counted - main) as f64 > MIXED * counted as f64 {
            break;
        }
        found = Some(*bar);
    }
    found
}
