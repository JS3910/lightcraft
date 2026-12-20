//! A person's More ([`crate::person_suggestions`]) worked out on a thread of its own, and kept in a file per person.
//!
//! The person's page asks for More once a frame while it is not complete. Before, each ask compared for a few milliseconds
//! on the window's thread and the work stood still between frames and whenever the page was not drawn, so a first pass over
//! hundreds of thousands of unnamed faces took minutes. Now an ask hands the work to this thread, which compares on every
//! core but one until the pass is complete, whether the page is on the screen or not; the ask waits for it at most its budget,
//! so a pass after a confirmation (a comparison for each unnamed face) is usually complete by the answer.
//!
//! The job is written to a file in the library (`face-more-<model id>/<hash of the name>.bin`, [`Suggestions::encode`]):
//! when a pass is complete (at most every [`SAVE_EVERY`]), when another person's page is opened, and when the session ends.
//! A person's page opened again in a later session reads it and compares only what changed meanwhile. At most
//! [`MOST_FILES`] people are kept; the ones written or read longest ago go first. A file is derived data: losing it costs
//! one pass.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use crate::activity::{Activity, Cancel, TaskGuard};
use crate::person_suggestions::Suggestions;

/// The most people kept in a library's folder for a model.
const MOST_FILES: usize = 32;
/// The largest file read: a person against some five million unnamed faces.
const MAX_FILE: u64 = 256 << 20;
/// How long the thread compares before it looks whether it is wanted.
const SLICE: Duration = Duration::from_millis(5);
/// A complete pass is written at most this often (and when another person is opened, and when the session ends).
const SAVE_EVERY: Duration = Duration::from_secs(30);
/// A pass that takes longer than this gets a row in the activity stack.
const ROW_AFTER: Duration = Duration::from_millis(300);

/// The job, shared with the thread.
#[derive(Default)]
pub(crate) struct Slot {
    pub job: Option<Suggestions>,
    /// The folder the job's file goes in (none: nothing is kept, as for a library that is not on disk).
    pub dir: Option<PathBuf>,
    /// The job was just made for a person: what their file holds is read once their faces are known.
    pub restore: bool,
    /// The person's name as the page shows it, for the activity row.
    pub shown: String,
    /// When the pass that runs now began.
    started: Option<Instant>,
    task: Option<TaskGuard>,
    saved: Option<Instant>,
}

impl Slot {
    /// A new job for a person, kept in `dir` (what the file holds there is read once their faces are known).
    pub fn new(job: Suggestions, dir: Option<PathBuf>, shown: &str) -> Slot {
        Slot { job: Some(job), dir, restore: true, shown: shown.to_string(), ..Slot::default() }
    }
}

#[derive(Default)]
struct Shared {
    slot: Mutex<Slot>,
    /// A caller waits for the slot: the thread lets go of it between batches and lets the caller have it.
    wanted: AtomicBool,
    /// The job is not complete (set under the slot's lock).
    busy: AtomicBool,
    /// Bumped by a caller that leaves work.
    work: Mutex<u64>,
    work_cv: Condvar,
    /// Bumped by the thread after each slice.
    done: Mutex<u64>,
    done_cv: Condvar,
    stop: AtomicBool,
    /// Tests only: the thread compares nothing while this is set.
    hold: AtomicBool,
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

#[derive(Default)]
pub(crate) struct More {
    shared: Arc<Shared>,
    thread: Mutex<Option<std::thread::JoinHandle<()>>>,
    /// No thread could be started: callers compare in their own slices, as before.
    no_thread: AtomicBool,
}

impl More {
    /// The job, for a caller: the thread lets go of it within a batch.
    pub fn lock(&self) -> MutexGuard<'_, Slot> {
        self.shared.wanted.store(true, Ordering::Relaxed);
        let slot = lock(&self.shared.slot);
        self.shared.wanted.store(false, Ordering::Relaxed);
        slot
    }

    /// Tests only: hold the thread (and a caller's own slices) so that a pass stays part-way.
    #[cfg(any(test, feature = "test-hooks"))]
    pub fn set_hold(&self, hold: bool) {
        self.shared.hold.store(hold, Ordering::Relaxed);
    }

    pub fn held(&self) -> bool {
        self.shared.hold.load(Ordering::Relaxed)
    }

    /// Leave the job in `slot` to the thread, started if need be. False when there is no thread: the caller does the work.
    pub fn kick(&self, slot: &mut Slot, activity: &Activity) -> bool {
        let busy = slot.job.as_ref().is_some_and(|j| !j.complete());
        if busy && slot.started.is_none() {
            slot.started = Some(Instant::now());
        }
        self.shared.busy.store(busy, Ordering::Relaxed);
        if !busy {
            slot.task = None;
            slot.started = None;
            return true;
        }
        if !self.ensure_thread(activity) {
            return false;
        }
        *lock(&self.shared.work) += 1;
        self.shared.work_cv.notify_all();
        true
    }

    /// Wait at most `budget` for the thread to complete the job (the caller holds no lock).
    pub fn wait(&self, budget: Duration) {
        let until = Instant::now() + budget;
        let mut done = lock(&self.shared.done);
        while self.shared.busy.load(Ordering::Relaxed) {
            let Some(left) = until.checked_duration_since(Instant::now()).filter(|d| !d.is_zero()) else { break };
            done = self.shared.done_cv.wait_timeout(done, left).unwrap_or_else(PoisonError::into_inner).0;
        }
    }

    fn ensure_thread(&self, activity: &Activity) -> bool {
        if self.no_thread.load(Ordering::Relaxed) {
            return false;
        }
        let mut thread = lock(&self.thread);
        if thread.as_ref().is_some_and(|t| !t.is_finished()) {
            return true;
        }
        let (shared, activity) = (self.shared.clone(), activity.clone());
        match std::thread::Builder::new().name("face-more".into()).spawn(move || run(&shared, &activity)) {
            Ok(t) => {
                *thread = Some(t);
                true
            }
            Err(e) => {
                log::warn!("could not start the thread that finds a person's More faces: {e}");
                self.no_thread.store(true, Ordering::Relaxed);
                false
            }
        }
    }

    /// Stop the thread and write the job if it changed; with `forget`, the job is dropped too (another library).
    pub fn close(&self, forget: bool) {
        self.shared.stop.store(true, Ordering::Relaxed);
        *lock(&self.shared.work) += 1;
        self.shared.work_cv.notify_all();
        if let Some(t) = lock(&self.thread).take() {
            let _ = t.join();
        }
        self.shared.stop.store(false, Ordering::Relaxed);
        self.shared.busy.store(false, Ordering::Relaxed);
        let unsaved = {
            let mut slot = lock(&self.shared.slot);
            slot.task = None;
            let unsaved = unsaved(&mut slot);
            if forget {
                *slot = Slot::default();
            }
            unsaved
        };
        if let Some(u) = unsaved {
            u.write();
        }
    }
}

impl Drop for More {
    fn drop(&mut self) {
        self.close(false);
    }
}

/// The job in `slot` as its file is to be written, if it changed since it was last written or read; the writing is left to
/// [`Unsaved::write`], so that it can be done without holding the slot.
pub(crate) fn unsaved(slot: &mut Slot) -> Option<Unsaved> {
    let (Some(job), Some(dir)) = (slot.job.as_mut(), slot.dir.as_ref()) else { return None };
    if !job.dirty {
        return None;
    }
    job.dirty = false;
    slot.saved = Some(Instant::now());
    Some(Unsaved { path: file_of(dir, &job.name), bytes: job.encode() })
}

/// Another person is asked about: the job in `slot` is taken out and written to its file if it changed, on a thread of its
/// own (encoding a job of hundreds of thousands of faces takes a tenth of a second), or here when none can be started.
pub(crate) fn retire(slot: &mut Slot) {
    let (Some(mut job), Some(dir)) = (slot.job.take(), slot.dir.clone()) else { return };
    if !job.dirty {
        return;
    }
    job.dirty = false;
    let write = move || Unsaved { path: file_of(&dir, &job.name), bytes: job.encode() }.write();
    let slot = Arc::new(Mutex::new(Some(write)));
    let thread_slot = slot.clone();
    let spawned = std::thread::Builder::new().name("face-more-save".into()).spawn(move || {
        if let Some(write) = lock(&thread_slot).take() {
            write();
        }
    });
    if spawned.is_err()
        && let Some(write) = lock(&slot).take()
    {
        write();
    }
}

/// A person's file, to be written.
pub(crate) struct Unsaved {
    path: PathBuf,
    bytes: Vec<u8>,
}

impl Unsaved {
    /// Write it (an error goes to the log: the file is only a head start).
    pub fn write(self) {
        if let Err(e) = write_file(&self.path, &self.bytes) {
            log::warn!("could not keep the More faces of a person in {}: {e}", self.path.display());
        }
    }
}

/// The file for the person whose lower-cased name is `name`: named by a hash of it, as a name can hold anything.
fn file_of(dir: &Path, name: &str) -> PathBuf {
    let hash = name.bytes().fold(0xcbf2_9ce4_8422_2325u64, |h, b| (h ^ u64::from(b)).wrapping_mul(0x0000_0100_0000_01b3));
    dir.join(format!("{hash:016x}.bin"))
}

/// What the person's file holds, when there is one; it is marked as used, so it is among the last to go.
pub(crate) fn read_file(dir: &Path, name: &str) -> Option<Vec<u8>> {
    let path = file_of(dir, name);
    let bytes = lightcraft_catalog::safe_file::read_regular(&path, MAX_FILE).ok()?;
    if let Ok(Some(f)) = lightcraft_catalog::safe_file::open_regular(&path, std::fs::OpenOptions::new().write(true)) {
        let _ = f.set_modified(std::time::SystemTime::now());
    }
    Some(bytes)
}

fn write_file(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let dir = path.parent().ok_or_else(|| std::io::Error::other("no folder"))?;
    std::fs::create_dir_all(dir)?;
    if !std::fs::symlink_metadata(dir)?.is_dir() {
        return Err(std::io::Error::other("not a folder"));
    }
    lightcraft_catalog::safe_file::write_atomic_nosync(path, bytes)?;
    prune(dir, path);
    Ok(())
}

/// Delete the files used longest ago, past [`MOST_FILES`] (never `keep`).
fn prune(dir: &Path, keep: &Path) {
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    let mut files: Vec<(std::time::SystemTime, PathBuf)> = entries
        .filter_map(Result::ok)
        .filter(|e| e.path().extension().is_some_and(|x| x == "bin") && e.file_type().is_ok_and(|t| t.is_file()))
        .filter_map(|e| Some((e.metadata().ok()?.modified().ok()?, e.path())))
        .collect();
    if files.len() <= MOST_FILES {
        return;
    }
    files.sort();
    let extra = files.len() - MOST_FILES;
    for (_, path) in files.into_iter().filter(|(_, p)| p != keep).take(extra) {
        let _ = std::fs::remove_file(path);
    }
}

/// The thread: waits for work, then compares in slices until the job is complete.
fn run(shared: &Shared, activity: &Activity) {
    // every core but one, so the window is never short of one
    let threads = rayon::current_num_threads().saturating_sub(1).max(1);
    let pool = rayon::ThreadPoolBuilder::new().num_threads(threads).thread_name(|i| format!("face-more-{i}")).build().ok();
    let mut seen = 0;
    loop {
        {
            let mut work = lock(&shared.work);
            while *work == seen && !shared.stop.load(Ordering::Relaxed) {
                work = shared.work_cv.wait(work).unwrap_or_else(PoisonError::into_inner);
            }
            seen = *work;
        }
        // slices until the job is complete
        loop {
            if shared.stop.load(Ordering::Relaxed) {
                return;
            }
            if !slice(shared, activity, pool.as_ref()) {
                break;
            }
        }
    }
}

/// One slice of work. True while there is more to do.
fn slice(shared: &Shared, activity: &Activity, pool: Option<&rayon::ThreadPool>) -> bool {
    if shared.hold.load(Ordering::Relaxed) {
        std::thread::sleep(Duration::from_millis(1));
        return true;
    }
    // a caller that waits for the job has it first
    while shared.wanted.load(Ordering::Relaxed) && !shared.stop.load(Ordering::Relaxed) {
        std::thread::yield_now();
    }
    let mut guard = lock(&shared.slot);
    let slot = &mut *guard;
    let Some(job) = slot.job.as_mut() else {
        shared.busy.store(false, Ordering::Relaxed);
        return false;
    };
    let start = Instant::now();
    let enough = || shared.wanted.load(Ordering::Relaxed) || shared.stop.load(Ordering::Relaxed) || start.elapsed() >= SLICE;
    match pool {
        Some(pool) => pool.install(|| job.work(enough)),
        None => job.work(enough),
    }
    let complete = job.complete();
    let (done, total) = job.progress();
    if complete {
        slot.task = None;
        slot.started = None;
    } else if slot.task.is_none() && slot.started.is_some_and(|t| t.elapsed() >= ROW_AFTER) {
        let task = activity.start("faceMore", "Comparing unnamed faces with a person's faces", Cancel::No);
        task.detail(&slot.shown);
        slot.task = Some(task);
    }
    if let Some(task) = &slot.task {
        task.progress(done as u64, total as u64);
    }
    let unsaved = if complete && job.dirty && slot.saved.is_none_or(|t| t.elapsed() >= SAVE_EVERY) { unsaved(slot) } else { None };
    shared.busy.store(!complete, Ordering::Relaxed);
    *lock(&shared.done) += 1;
    shared.done_cv.notify_all();
    drop(guard);
    if let Some(u) = unsaved {
        u.write();
    }
    !complete
}
