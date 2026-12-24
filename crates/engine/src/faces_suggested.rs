//! Suggested people: groups of at least [`BIG`] unnamed faces that seem to be one person nobody has named. Worked out on a thread of
//! its own from what the last run of the Unnamed faces left ([`crate::faces_arrange`]): its stacks and single faces without a
//! suggestion, in the photos it put in order. [`crate::faces_joining`] says how alike two faces have to be,
//! [`crate::faces_gather`] gathers them, and [`crate::faces_checks`] decides which faces of a group stay and which groups are shown.
//!
//! The order of the Unnamed faces does not wait for this, and nothing of it is stored or changes what a face is suggested. A run
//! whose faces changed meanwhile still finishes, since most of what it works out holds for the next one, which then follows.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use rayon::prelude::*;

use crate::activity::{Activity, Cancel};
use crate::faces_arrange::{Input as Order, Key, fingerprint};
use crate::faces_checks::{hangs_together, names_another, names_two_people};
use crate::faces_gather::Groups;
use crate::faces_joining::{BIG, Joining, Library};
use crate::faces_setting::{Sample, Why};
use crate::faces_stack::typical_first;

/// The kind of the row in the activity stack.
const KIND: &str = "faceGather";

/// The faces to gather, as a run of the Unnamed faces left them. Faces are given by their place in [`Order::faces`].
pub(crate) struct Gather {
    /// The stacks and single faces without a suggestion, the biggest first.
    pub units: Vec<Vec<usize>>,
    /// Whom each of those faces is suggested by itself at the counting setting (a place in [`Order::people`]).
    pub own: HashMap<usize, usize>,
    /// The bar the stacks were made at.
    pub stack_bar: f32,
}

/// What a run works on.
struct Input {
    /// The signature of the run that put the faces in order.
    sig: u64,
    order: Order,
    gather: Gather,
}

/// Why there are no suggested people.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum WhyNone {
    /// Too few named faces, or too few unnamed ones, to work the joining bar out from.
    Few(Why),
    /// At no bar do the named faces show that the groups are of one person.
    NoBar,
}

/// What a run worked out.
#[derive(Default)]
struct Found {
    sig: u64,
    /// The groups, the biggest first, and the place of each face in them: the group and the place in it, and the stamp it had.
    of: HashMap<Key, (usize, usize, u64)>,
    bar: Option<f32>,
    why: Option<WhyNone>,
}

/// What is kept for the next run.
#[derive(Default)]
struct State {
    joining: Joining,
    groups: Option<Groups>,
    /// The faces that stayed in each group that was looked at ([`hangs_together`]), by a fingerprint of the group and the bar.
    looked_at: HashMap<u64, Vec<Key>>,
}

/// The groups that pass the checks, the most typical face of each first.
fn work_out(state: &mut State, input: &Input, bar: f32, cancel: &AtomicBool, progress: &(dyn Fn(f64) + Sync)) -> Option<Vec<Vec<usize>>> {
    let faces = &input.order.faces;
    let units: Vec<Vec<_>> = input.gather.units.iter().map(|u| u.iter().filter_map(|i| faces.get(*i)).collect()).collect();
    let ids = Groups::ids(units.iter().flatten().copied());
    let mut groups = match state.groups.take().filter(|g| g.bars() == [bar] && !g.is_worn(&ids)) {
        Some(mut groups) => {
            groups.forget_cost();
            groups.keep(&ids);
            groups
        }
        None => Groups::new(vec![bar]),
    };
    groups.place(&units, cancel, progress)?;
    let at: HashMap<_, usize> = input.gather.units.iter().flatten().filter_map(|i| faces.get(*i).map(|f| ((f.key(), f.look), *i))).collect();
    let mut big: HashMap<u32, Vec<usize>> = HashMap::new();
    for (face, group) in groups.at(0) {
        if groups.size(0, group) >= BIG
            && let Some(i) = at.get(&face)
        {
            big.entry(group).or_default().push(*i);
        }
    }
    state.groups = Some(groups);
    let mut looked_at = HashMap::new();
    let mut out = Vec::new();
    for mut group in big.into_values() {
        group.sort_unstable();
        let of: Vec<_> = group.iter().filter_map(|i| faces.get(*i).map(|f| (f.key(), f.look))).collect();
        let print = fingerprint(&(bar.to_bits(), of));
        let kept: Vec<Key> = match state.looked_at.remove(&print) {
            Some(kept) => kept,
            None => hangs_together(faces, &group, bar, cancel)?.iter().filter_map(|i| faces.get(*i)).map(|f| f.key()).collect(),
        };
        let stays: HashSet<Key> = kept.iter().copied().collect();
        looked_at.insert(print, kept);
        group.retain(|i| faces.get(*i).is_some_and(|f| stays.contains(&f.key())));
        let own: Vec<Option<usize>> = group.iter().map(|i| input.gather.own.get(i).copied()).collect();
        if group.len() < BIG || names_two_people(own.iter().copied()) {
            continue;
        }
        let mut leaves = names_another(&own).into_iter();
        group.retain(|_| !leaves.next().unwrap_or(false));
        if group.len() >= BIG {
            out.push(group);
        }
    }
    state.looked_at = looked_at;
    out.par_iter_mut().for_each(|group| typical_first(faces, group));
    out.sort_by(|a, b| b.len().cmp(&a.len()).then(a.first().cmp(&b.first())));
    Some(out)
}

/// A whole run. `None` when `cancel` was set.
fn run(state: &mut State, input: &Input, cancel: &AtomicBool, progress: &(dyn Fn(f64) + Sync)) -> Option<Found> {
    let Order { settings, people, faces, .. } = &input.order;
    let library = Library { model: settings.model, threshold: settings.threshold, people, faces, stack_bar: input.gather.stack_bar };
    // (the library is most of the work, and the faces of the view the rest)
    let bar = state.joining.bar(&library, cancel, &|part| progress(part * 0.8))?;
    let Some(bar) = bar else { return Some(Found { sig: input.sig, why: Some(WhyNone::NoBar), ..Found::default() }) };
    let groups = work_out(state, input, bar, cancel, &|part| progress(0.8 + part * 0.2))?;
    let face = |(g, group): (usize, Vec<usize>)| {
        group.into_iter().enumerate().filter_map(move |(place, i)| faces.get(i).map(|f| (f.key(), (g, place, f.stamp))))
    };
    Some(Found { sig: input.sig, of: groups.into_iter().enumerate().flat_map(face).collect(), bar: Some(bar), why: None })
}

/// A run on its thread.
struct Running {
    input: Arc<Input>,
    cancel: Arc<AtomicBool>,
    rx: std::sync::mpsc::Receiver<(State, Option<Found>)>,
}

impl Drop for Running {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Relaxed);
    }
}

/// The runs that gather suggested people, one at a time, and what the last one found.
#[derive(Default)]
pub(crate) struct Jobs {
    /// What the next run works on.
    next: Option<Arc<Input>>,
    state: State,
    running: Option<Running>,
    found: Option<Found>,
    /// The next run was cancelled or failed once: it waits until it is asked for ([`Jobs::restart`]) or the faces change.
    stopped: bool,
    /// How many comparisons of two faces the last run made to gather them.
    pub compared: usize,
    /// Tests only: a run waits here until this is false.
    #[cfg(any(test, feature = "test-hooks"))]
    pub hold: Option<Arc<AtomicBool>>,
}

impl Jobs {
    /// A run of the Unnamed faces has finished: these are the faces to gather next.
    pub fn offer(&mut self, sig: u64, order: Order, gather: Gather) {
        if let Err(why) = Sample::of(&order.people, order.faces.len()).enough() {
            // (nothing to wait for, and nothing that was kept is of use until there is enough again)
            (self.next, self.running, self.stopped, self.state) = (None, None, false, State::default());
            self.found = Some(Found { sig, why: Some(WhyNone::Few(why)), ..Found::default() });
            return;
        }
        (self.next, self.stopped) = (Some(Arc::new(Input { sig, order, gather })), false);
    }

    pub fn is_running(&self) -> bool {
        self.running.is_some()
    }

    /// Whether what was found is for the run of the Unnamed faces `sig`.
    pub fn is_current(&self, sig: u64) -> bool {
        self.found.as_ref().is_some_and(|f| f.sig == sig)
    }

    pub fn restart(&mut self) {
        self.stopped = false;
    }

    /// The bar of the last run, and why it found nobody.
    pub fn bar(&self) -> Option<f32> {
        self.found.as_ref()?.bar
    }

    /// `None`: no run has finished.
    pub fn why(&self) -> Option<Option<WhyNone>> {
        Some(self.found.as_ref()?.why)
    }

    /// The group a face is in, with its place in it, when it has the stamp it was gathered at.
    pub fn place(&self, key: &Key, stamp: u64) -> Option<(usize, usize)> {
        self.found.as_ref()?.of.get(key).filter(|(_, _, was)| *was == stamp).map(|(group, place, _)| (*group, *place))
    }

    /// Take in what the run found when it has finished (`block`: wait for it). Whether a run ended.
    pub fn take_in(&mut self, block: bool) -> bool {
        use std::sync::mpsc::TryRecvError;
        let Some(running) = &self.running else { return false };
        let got = if block { running.rx.recv().map_err(|_| TryRecvError::Disconnected) } else { running.rx.try_recv() };
        if matches!(got, Err(TryRecvError::Empty)) {
            return false;
        }
        let input = running.input.clone();
        self.running = None;
        let found = match got {
            Ok((state, found)) => {
                self.compared = state.joining.compared + state.groups.as_ref().map_or(0, |g| g.compared);
                self.state = state;
                found
            }
            Err(_) => None,
        };
        match found {
            Some(found) => self.found = Some(found),
            // (unless other faces wait already, the same ones can be asked for again)
            None if self.next.is_none() => (self.next, self.stopped) = (Some(input), true),
            None => {}
        }
        true
    }

    /// Start the run that waits, when none is going, with a row in the activity stack for as long as it runs. `all_threads`: use
    /// every thread rayon has (the caller waits), else one is left for the window.
    pub fn start(&mut self, activity: &Activity, all_threads: bool) {
        if self.running.is_some() || self.stopped {
            return;
        }
        let Some(input) = self.next.take() else { return };
        let cancel = Arc::new(AtomicBool::new(false));
        let task = activity.start(KIND, "Looking for people to suggest", Cancel::Flag(cancel.clone()));
        let (tx, rx) = std::sync::mpsc::channel();
        let mut state = std::mem::take(&mut self.state);
        let (flag, work) = (cancel.clone(), input.clone());
        #[cfg(any(test, feature = "test-hooks"))]
        let hold = self.hold.clone();
        let job = move || {
            #[cfg(any(test, feature = "test-hooks"))]
            {
                let until = std::time::Instant::now() + std::time::Duration::from_secs(30);
                while hold.as_ref().is_some_and(|h| h.load(Ordering::Relaxed)) && !flag.load(Ordering::Relaxed) && std::time::Instant::now() < until {
                    std::thread::sleep(std::time::Duration::from_millis(1));
                }
            }
            let progress = |part: f64| task.progress((part.clamp(0.0, 1.0) * 1000.0) as u64, 1000);
            task.set_unit(crate::activity::Unit::Percent);
            let threads = rayon::current_num_threads();
            let threads = if all_threads { threads } else { threads.saturating_sub(1).max(1) };
            let pool = rayon::ThreadPoolBuilder::new().num_threads(threads).thread_name(|i| format!("face-gather-{i}")).build().ok();
            let found = match &pool {
                Some(pool) => pool.install(|| run(&mut state, &work, &flag, &progress)),
                None => run(&mut state, &work, &flag, &progress),
            };
            drop((task, work));
            let _ = tx.send((state, found));
        };
        match std::thread::Builder::new().name("face-gather".into()).spawn(job) {
            Ok(_) => self.running = Some(Running { input, cancel, rx }),
            Err(e) => {
                log::warn!("could not start the thread that gathers suggested people: {e}");
                (self.next, self.stopped) = (Some(input), true);
            }
        }
    }
}
