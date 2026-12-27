//! Deleting photos from disk: the photo's file goes to the system's Recycle Bin (Windows) or Trash (macOS, Linux),
//! then its record leaves the library. This is what Delete from Disk, Delete Permanently and Empty Recently Deleted do.
//!
//! A file is only ever moved to the bin, never erased. Windows' usual file operation erases a file it cannot recycle
//! (one on a network share, on a drive whose bin is turned off, or too large for the bin), and reports one that is too
//! large as recycled. So `lightcraft_recycle` uses a call of the shell's that recycles or fails: a file it refuses stays
//! where it is, and so does the photo's record. On macOS and Linux the `trash` crate moves the file and returns an
//! error when it cannot.
//!
//! The bin is the way back: the delete is not an undo step. The steps before it stay, without what they did to the photos
//! that are gone ([`lightcraft_catalog::without`]), and while the files move a step that has nothing to do with them can
//! be undone or redone.
//!
//! The work is in three steps, so the app can run the slow one off its own thread (a file takes about 80 ms on
//! Windows): [`Plan::new`] (session) takes the busy lease, [`Plan::work`] (any thread) moves the files, and
//! [`Session::finish_delete`] (session) takes the photos whose files went out of the library, in one change. The app
//! hides the photos meanwhile ([`Session::hide_for_delete`]). The commands run the steps one after the other
//! ([`delete_from_disk`]).
//!
//! What moves the files is a hook ([`crate::Session::recycle_bin`]). The desktop app and the command line install the
//! system's ([`crate::Session::with_system_bin`]); a session without one (an agent's, the web build, a test) refuses
//! these commands and points at `photo.removeFromLibrary`, which keeps the file.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use lightcraft_catalog::{Op, PhotoId, Source};
use serde_json::{Value, json};

use crate::trash_job::TrashLease;
use crate::{Result, Session, UndoEntry, cmd::bad};

/// Moves each file to the system's bin and says, per file and in order, whether it went. A file it reports as moved
/// is no longer at its path; a file it could not move is untouched.
pub type RecycleBin = Arc<dyn Fn(&[PathBuf]) -> Vec<std::result::Result<(), String>> + Send + Sync>;

/// What the system calls the place deleted files go.
pub fn bin_name() -> &'static str {
    if cfg!(windows) { "Recycle Bin" } else { "Trash" }
}

/// The system's bin; `None` where there is none to move files to (the web build).
pub fn system() -> Option<RecycleBin> {
    #[cfg(any(windows, unix))]
    {
        Some(Arc::new(|paths: &[PathBuf]| platform::recycle_all(paths)))
    }
    #[cfg(not(any(windows, unix)))]
    {
        None
    }
}

#[cfg(windows)]
mod platform {
    use std::path::{Path, PathBuf};

    use lightcraft_recycle::Refused;

    pub(super) fn recycle_all(paths: &[PathBuf]) -> Vec<Result<(), String>> {
        paths.iter().map(|p| recycle(p)).collect()
    }

    fn recycle(path: &Path) -> Result<(), String> {
        if !path.is_absolute() {
            return Err("not a full path".into());
        }
        lightcraft_recycle::recycle(path).map(drop).map_err(|refused| match refused {
            Refused::NoBin => "there is no Recycle Bin for this file (a network share, or a drive with the bin turned off)".into(),
            Refused::TooLarge => "the file is larger than the Recycle Bin of its drive may hold".into(),
            Refused::Failed(why) => why,
        })
    }
}

#[cfg(unix)]
mod platform {
    use std::path::PathBuf;

    #[cfg(target_os = "macos")]
    fn context() -> trash::TrashContext {
        use trash::macos::{DeleteMethod, TrashContextExtMacos};
        // (the file manager's own call: Finder scripting would ask the user to let LightCraft control Finder)
        let mut context = trash::TrashContext::new();
        context.set_delete_method(DeleteMethod::NsFileManager);
        context
    }

    #[cfg(not(target_os = "macos"))]
    fn context() -> trash::TrashContext {
        trash::TrashContext::new()
    }

    pub(super) fn recycle_all(paths: &[PathBuf]) -> Vec<Result<(), String>> {
        let context = context();
        paths.iter().map(|p| context.delete(p).map_err(|e| e.to_string())).collect()
    }
}

impl Session {
    /// Install the system's bin ([`system`]), so Delete from Disk can move files there: the desktop app and the
    /// command line. Not an agent's session (`lightcraft-cli mcp`).
    pub fn with_system_bin(mut self) -> Self {
        self.recycle_bin = system();
        self
    }
}

/// How a path is compared with another: as written, but on Windows without regard to case or the slash used.
fn key(path: &str) -> String {
    if cfg!(windows) { path.replace('/', "\\").to_lowercase() } else { path.to_string() }
}

/// A file kept on disk, with its photo still in the library.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Kept {
    pub id: PhotoId,
    pub path: String,
    pub reason: String,
}

/// What a delete from disk did.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Outcome {
    /// The photos that left the library.
    pub removed: Vec<PhotoId>,
    /// Photo files moved to the bin.
    pub files: usize,
    /// Files that go with a photo (its XMP sidecar, its `.swarm.json`) moved to the bin.
    pub sidecars: usize,
    /// Photos removed whose file was not on disk any more, or that never had one (a demo photo).
    pub missing: usize,
    /// Photos removed whose file stays because another photo of the library is made from it (a virtual copy).
    pub shared: usize,
    /// Photos that stay, each with its file, because the file could not be moved to the bin.
    pub kept: Vec<Kept>,
    /// Photos that stay, each with its file, because the work was stopped before it reached them.
    pub stopped: usize,
}

impl Outcome {
    pub fn json(&self) -> Value {
        json!({
            "deleted": self.removed.len(),
            "ids": self.removed.iter().map(|id| id.0).collect::<Vec<_>>(),
            "files": self.files,
            "sidecars": self.sidecars,
            "missing": self.missing,
            "shared": self.shared,
            "kept": self.kept.iter().map(|k| json!({"id": k.id.0, "path": k.path, "reason": k.reason})).collect::<Vec<_>>(),
            "bin": bin_name(),
        })
    }
}

/// Why a session without a bin refuses.
pub const UNAVAILABLE: &str =
    "deleting files from disk is not available in this session; `photo.removeFromLibrary` takes photos out of the library and keeps their files";

/// The names that share a photo's stem and go with it: `IMG_1.xmp` and `IMG_1.swarm.json` beside `IMG_1.jpg`.
const STEM_COMPANIONS: [&str; 2] = ["xmp", "swarm.json"];

/// A name as it is compared with another in its folder: on Windows without regard to case.
fn name_key(name: &str) -> String {
    if cfg!(windows) { name.to_lowercase() } else { name.to_string() }
}

/// The name of `path` without its last extension.
fn stem_of(name: &str) -> String {
    Path::new(name).file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default()
}

/// Whether `name` is a sidecar named after the stem `stem` (both as [`name_key`] gives them).
fn is_companion(name: &str, stem: &str) -> bool {
    STEM_COMPANIONS.iter().any(|ext| name.strip_prefix(stem).and_then(|rest| rest.strip_prefix('.')) == Some(*ext))
}

/// What is in one folder: read once, then kept up to date as files go. Looking up a sidecar asks the disk nothing about
/// the folder's other files, so a delete costs the same per photo in a folder of ten files and of ten thousand.
#[derive(Default)]
struct Folder {
    /// Each name as compared, and as written.
    names: HashMap<String, String>,
    /// How many names have each stem, its own sidecars left out.
    stems: HashMap<String, usize>,
}

impl Folder {
    fn of(names: impl IntoIterator<Item = String>) -> Folder {
        let mut folder = Folder::default();
        for name in names {
            let key = name_key(&name);
            let stem = stem_of(&key);
            if !is_companion(&key, &stem) {
                *folder.stems.entry(stem).or_default() += 1;
            }
            folder.names.insert(key, name);
        }
        folder
    }

    fn read(dir: &Path) -> Folder {
        let entries = std::fs::read_dir(dir).map(|entries| entries.filter_map(|e| Some(e.ok()?.file_name().to_string_lossy().to_string())));
        entries.map(Folder::of).unwrap_or_default()
    }

    /// The file called `name` is not in the folder any more.
    fn gone(&mut self, name: &str) {
        let key = name_key(name);
        if self.names.remove(&key).is_none() {
            return;
        }
        let stem = stem_of(&key);
        if !is_companion(&key, &stem)
            && let Some(n) = self.stems.get_mut(&stem)
        {
            *n = n.saturating_sub(1);
        }
    }

    /// Takes out the names of the files that go with the photo file `name`, which is gone, and nothing else:
    /// `<file>.xmp` always; `<stem>.xmp` and `<stem>.swarm.json` when no other file left in the folder has that stem (a
    /// raw and its JPEG share `IMG_1.xmp`: it stays while either does).
    fn take_companions(&mut self, name: &str) -> Vec<String> {
        let key = name_key(name);
        let stem = stem_of(&key);
        let mut wanted = vec![format!("{key}.xmp")];
        if !stem.is_empty() && self.stems.get(&stem).is_none_or(|n| *n == 0) {
            wanted.extend(STEM_COMPANIONS.iter().map(|ext| format!("{stem}.{ext}")));
        }
        wanted.iter().filter_map(|w| self.names.remove(w)).collect()
    }
}

/// The folders files are being deleted from.
#[derive(Default)]
struct Folders(HashMap<PathBuf, Folder>);

impl Folders {
    /// The files that go with the photo files in `gone`, each already moved to the bin ([`Folder::take_companions`]).
    fn companions(&mut self, gone: &[PathBuf]) -> Vec<PathBuf> {
        let parts = || gone.iter().filter_map(|file| Some((file.parent()?, file.file_name()?.to_string_lossy())));
        // (all of them first: a raw and its JPEG that went together leave their sidecar to nobody)
        for (dir, name) in parts() {
            self.0.entry(dir.to_path_buf()).or_insert_with(|| Folder::read(dir)).gone(&name);
        }
        let mut found = Vec::new();
        for (dir, name) in parts() {
            let Some(folder) = self.0.get_mut(dir) else { continue };
            found.extend(folder.take_companions(&name).into_iter().map(|n| dir.join(n)).filter(|p| p.is_file()));
        }
        found
    }
}

/// How many files are handed to the bin at a time: the work can be stopped, and says how far it is, between two hands.
const AT_ONCE: usize = 8;

/// A delete from disk that is about to start: what is to go, worked out from the library. While it (or its [`Work`])
/// lives, the commands that would move or bring back a file wait ([`Session::trash_busy`]).
pub struct Plan {
    /// The photos, each with the file it is made from (none for a demo photo).
    photos: Vec<(PhotoId, Option<String>)>,
    /// Those of their files that a photo which stays is made from too ([`key`]).
    used_elsewhere: HashSet<String>,
    bin: RecycleBin,
    library: u64,
    lease: TrashLease,
}

/// What a [`Plan`] did, for [`Session::finish_delete`] to take into the library.
pub struct Work {
    out: Outcome,
    /// The file each photo of the plan was made from.
    files: HashMap<PhotoId, Option<String>>,
    library: u64,
    _lease: TrashLease,
}

fn file_of(s: &Session, id: PhotoId) -> Option<Option<String>> {
    s.catalog.photo(id).map(|p| match &p.source {
        Source::File { path } => Some(path.clone()),
        _ => None,
    })
}

impl Plan {
    /// Refused without a bin, and while files are on their way to the bin already.
    pub fn new(s: &Session, command: &str, ids: &[PhotoId]) -> Result<Plan> {
        let bin = s.recycle_bin.clone().ok_or_else(|| bad(command, UNAVAILABLE))?;
        let lease = TrashLease::take(s, command)?;
        let mut going = HashSet::new();
        let photos: Vec<_> = ids.iter().filter(|id| going.insert(**id)).filter_map(|id| Some((*id, file_of(s, *id)?))).collect();
        let files: HashSet<String> = photos.iter().filter_map(|(_, path)| path.as_deref().map(key)).collect();
        let used_elsewhere = s
            .catalog
            .photos()
            .filter(|p| !going.contains(&p.id))
            .filter_map(|p| match &p.source {
                Source::File { path } => Some(key(path)).filter(|k| files.contains(k)),
                _ => None,
            })
            .collect();
        Ok(Plan { photos, used_elsewhere, bin, library: s.library_generation(), lease })
    }

    /// Move the files to the bin, on any thread. `progress` is told how many photos are done, of how many; `stop` ends the
    /// work after the files in hand, and what it has not reached stays.
    pub fn work(self, stop: &AtomicBool, progress: &dyn Fn(usize, usize)) -> Work {
        let Plan { photos, used_elsewhere, bin, library, lease } = self;
        let mut out = Outcome::default();
        // each file once, with the photos made from it
        let mut files: Vec<(PathBuf, Vec<PhotoId>)> = Vec::new();
        let mut place: HashMap<String, usize> = HashMap::new();
        for (id, path) in &photos {
            let Some(path) = path else {
                out.missing += 1;
                out.removed.push(*id);
                continue;
            };
            let k = key(path);
            if used_elsewhere.contains(&k) {
                out.shared += 1;
                out.removed.push(*id);
            } else if let Some((_, made_from_it)) = place.get(&k).and_then(|i| files.get_mut(*i)) {
                made_from_it.push(*id);
            } else {
                place.insert(k, files.len());
                files.push((PathBuf::from(path), vec![*id]));
            }
        }
        let total = photos.len();
        let mut folders = Folders::default();
        let mut hands = files.chunks(AT_ONCE);
        progress(out.removed.len(), total);
        while !stop.load(Ordering::Relaxed)
            && let Some(hand) = hands.next()
        {
            move_hand(hand, &bin, &mut folders, &mut out);
            progress(out.removed.len() + out.kept.len(), total);
        }
        out.stopped = hands.flatten().map(|(_, photos)| photos.len()).sum();
        Work { out, files: photos.into_iter().collect(), library, _lease: lease }
    }
}

/// Move a few files to the bin, then the files that go with those that went.
fn move_hand(hand: &[(PathBuf, Vec<PhotoId>)], bin: &RecycleBin, folders: &mut Folders, out: &mut Outcome) {
    let keep = |out: &mut Outcome, path: &Path, photos: &[PhotoId], reason: String| {
        out.kept.extend(photos.iter().map(|id| Kept { id: *id, path: path.to_string_lossy().to_string(), reason: reason.clone() }));
    };
    let mut there = Vec::new();
    for (path, photos) in hand {
        match std::fs::symlink_metadata(path) {
            Ok(meta) if meta.is_dir() => keep(out, path, photos, "this is a folder, not a file".into()),
            Ok(_) => there.push((path, photos)),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                out.missing += photos.len();
                out.removed.extend(photos);
            }
            Err(e) => keep(out, path, photos, e.to_string()),
        }
    }
    if there.is_empty() {
        return;
    }
    let mut results = bin(&there.iter().map(|(path, _)| (*path).clone()).collect::<Vec<_>>()).into_iter();
    let mut gone = Vec::new();
    for (path, photos) in there {
        // (a hook that answered for fewer files than it was given moved none of the rest)
        let result = results.next().unwrap_or_else(|| Err(format!("not moved to the {}", bin_name())));
        // believed only when the file is really gone from its place
        let result = result.and_then(|()| if std::fs::symlink_metadata(path).is_ok() { Err("the file is still there".to_string()) } else { Ok(()) });
        match result {
            Ok(()) => {
                out.files += 1;
                out.removed.extend(photos);
                gone.push(path.clone());
            }
            Err(reason) => keep(out, path, photos, reason),
        }
    }
    let with = folders.companions(&gone);
    if !with.is_empty() {
        out.sidecars += bin(&with).into_iter().filter(|moved| moved.is_ok()).count();
    }
}

impl Session {
    /// Leave photos `ids` out of the views while their files are on the way to the bin, and move the selection on as when
    /// they are gone. They are in the library until [`Session::finish_delete`]; [`Session::show_after_delete`] brings
    /// back those that stay.
    pub fn hide_for_delete(&mut self, ids: &[PhotoId]) -> Result<()> {
        let before = self.visible_cloned();
        // an open drag ends first, as its own undo step (the selection moves on)
        self.end_interaction()?;
        self.leaving.extend(ids);
        self.visible_key = None;
        crate::cmd::library::select_after_deletion(self, &before);
        Ok(())
    }

    /// Photos `ids` are shown again, those of them that are still in the library.
    pub fn show_after_delete(&mut self, ids: &[PhotoId]) {
        for id in ids {
            self.leaving.remove(id);
        }
        self.visible_key = None;
    }

    /// Whether photo `id` is left out of the views because it is being deleted ([`Session::hide_for_delete`]).
    pub fn is_leaving(&self, id: PhotoId) -> bool {
        self.leaving.contains(&id)
    }

    /// Refuses `step`, the next undo or redo step, while files are on their way to the bin or the Trash. During a delete from
    /// disk that is only a step the delete has to do with: the others go ahead.
    pub(crate) fn refuse_step_while_trashing(&self, command: &str, step: Option<&UndoEntry>) -> Result<()> {
        if self.leaving.is_empty() {
            return self.refuse_while_trashing(command);
        }
        if self.trash_busy() && step.is_some_and(|step| self.waits_for_delete(step)) {
            return Err(bad(command, "this step changes photos that are being deleted, or moves files: try again when the delete has finished"));
        }
        Ok(())
    }

    /// Whether `step` changes a photo that is being deleted, moves files, or points a photo at a file on its way to the bin.
    fn waits_for_delete(&self, step: &UndoEntry) -> bool {
        let files_too = step.folder.is_some() || step.trash.is_some() || step.preserve_faces.is_some() || !step.retry_sidecars.is_empty();
        if files_too || !crate::changed_photos(&step.op).is_disjoint(&self.leaving) {
            return true;
        }
        let leaving: HashSet<String> = self.leaving.iter().filter_map(|id| file_of(self, *id).flatten()).map(|path| key(&path)).collect();
        let mut pending = vec![&step.op];
        while let Some(op) = pending.pop() {
            let source = match op {
                Op::Batch { ops } => {
                    pending.extend(ops);
                    continue;
                }
                Op::SetFile { .. } => return true,
                Op::AddPhoto { photo } => &photo.source,
                Op::Relink { source, .. } => source,
                _ => continue,
            };
            if matches!(source, Source::File { path } if leaving.contains(&key(path))) {
                return true;
            }
        }
        false
    }

    /// Take the photos whose files went out of the library: albums and stacks lose them as with
    /// [`lightcraft_catalog::Catalog::delete_photos_permanently_ops`]. A photo whose file could not be moved to the bin
    /// stays, with its file ([`Outcome::kept`]). Not an undo step; the undo and redo steps lose what they did to the photos
    /// that left.
    pub fn finish_delete(&mut self, command: &str, work: Work) -> Result<Outcome> {
        let Work { mut out, files, library, _lease } = work;
        if library != self.library_generation() {
            // (these ids are other photos here)
            return Err(bad(command, "another library was opened while the photos were being deleted: it still lists those whose files are gone"));
        }
        // a photo made from another file by now is not the one whose file went
        out.removed.retain(|id| file_of(self, *id).is_some_and(|now| files.get(id) == Some(&now)));
        if !out.removed.is_empty() {
            self.commit_final(&out.removed)?;
        }
        Ok(out)
    }
}

/// Move the files of photos `ids` to the system's bin and take the photos out of the library, one step after the other
/// on this thread.
pub(crate) fn delete_from_disk(s: &mut Session, command: &str, ids: &[PhotoId]) -> Result<Outcome> {
    let work = Plan::new(s, command, ids)?.work(&AtomicBool::new(false), &|_, _| ());
    s.finish_delete(command, work)
}

#[cfg(test)]
mod tests {
    use super::Folder;

    /// The shell drops the space a folder's name ends in, and would take the file of the folder beside it.
    #[cfg(windows)]
    #[test]
    fn a_file_in_a_folder_the_shell_reads_as_another_stays_and_so_does_the_others() {
        let dir = std::env::temp_dir().join(format!("lc-recycle-space-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let dir = dir.canonicalize().unwrap();
        let (asked, other) = (dir.join("2024 ").join("a.jpg"), dir.join("2024").join("a.jpg"));
        for file in [&asked, &other] {
            std::fs::create_dir(file.parent().unwrap()).unwrap();
            std::fs::write(file, "x").unwrap();
        }
        let results = (super::system().unwrap())(std::slice::from_ref(&asked));
        assert!(results[0].is_err() && asked.exists() && other.exists(), "{results:?}");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// Windows' usual call erases such a file and reports success.
    #[cfg(windows)]
    #[test]
    fn a_file_larger_than_the_recycle_bin_may_hold_stays() {
        let dir = std::env::temp_dir().join(format!("lc-recycle-large-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let (large, small) = (dir.join("large.mov"), dir.join("small.jpg"));
        std::fs::write(&small, "x").unwrap();
        std::fs::write(&large, "x").unwrap();
        // as large as its drive, and no space taken: a sparse file
        let sparse = std::process::Command::new("fsutil").args(["sparse", "setflag"]).arg(&large).output().unwrap();
        let file = std::fs::OpenOptions::new().write(true).open(&large).unwrap();
        if !sparse.status.success() || file.set_len(fs4::total_space(&dir).unwrap()).is_err() {
            lightcraft_testkit::skip!(System, "the temporary folder's drive has no sparse files");
            return;
        }
        drop(file);
        let results = (super::system().unwrap())(&[large.clone(), small.clone()]);
        assert!(results[0].is_err() && large.exists(), "{results:?}");
        assert!(results[1].is_ok() && !small.exists(), "{results:?}");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    fn taken(folder: &mut Folder, photo: &str) -> Vec<String> {
        folder.gone(photo);
        let mut taken = folder.take_companions(photo);
        taken.sort();
        taken
    }

    /// The sidecar two files share goes with the last of them, whichever delete takes it.
    #[test]
    fn a_shared_sidecar_goes_with_the_last_file_that_uses_it() {
        let mut folder = Folder::of(["p.jpg", "p.dng", "p.xmp", "p.dng.xmp", "p.swarm.json", "p2.xmp"].map(String::from));
        assert!(taken(&mut folder, "p.jpg").is_empty(), "the raw is still there");
        assert_eq!(taken(&mut folder, "p.dng"), ["p.dng.xmp", "p.swarm.json", "p.xmp"]);
        assert!(folder.names.contains_key("p2.xmp"), "another photo's sidecar stays");
    }
}
