//! Deleting photos from disk: the photo's file goes to the system's Recycle Bin (Windows) or Trash (macOS, Linux),
//! then its record leaves the library. This is what Delete from Disk, Delete Permanently and Empty Recently Deleted do.
//!
//! A file is only ever moved to the bin, never erased. Windows erases a file it cannot recycle (one on a network
//! share, on a drive whose bin is turned off, or too large for the bin) when asked without a prompt, and one such
//! file in an operation makes it erase the others of that operation too. So each file is its own operation, and
//! Windows is asked before it acts whether it will recycle ([`system`]): when it will not, the operation is aborted,
//! the file stays where it is, and so does the photo's record. On macOS and Linux the `trash` crate moves the file
//! and returns an error when it cannot.
//!
//! The bin is the way back: the step is not an undo step, and the undo history is dropped with it (its steps name
//! photos that are no longer in the library).
//!
//! What moves the files is a hook ([`crate::Session::recycle_bin`]). The desktop app and the command line install the
//! system's ([`crate::Session::with_system_bin`]); a session without one (an agent's, the web build, a test) refuses
//! these commands and points at `photo.removeFromLibrary`, which keeps the file.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use lightcraft_catalog::{PhotoId, Source};
use serde_json::{Value, json};

use crate::{Result, Session, cmd::bad};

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
    use winsafe::{self as w, co, prelude::*};

    /// On a thread of its own: the shell's file operation wants a single-threaded COM apartment, and the caller's
    /// thread may have another kind or none.
    pub(super) fn recycle_all(paths: &[PathBuf]) -> Vec<Result<(), String>> {
        let failed = |why: &str| paths.iter().map(|_| Err(why.to_string())).collect();
        std::thread::scope(|scope| {
            let worker = scope.spawn(|| {
                let _com = match w::CoInitializeEx(co::COINIT::APARTMENTTHREADED | co::COINIT::DISABLE_OLE1DDE) {
                    Ok(guard) => guard,
                    Err(e) => return paths.iter().map(|_| Err(format!("the Recycle Bin can't be reached: {e}"))).collect(),
                };
                paths.iter().map(|p| recycle(p)).collect()
            });
            worker.join().unwrap_or_else(|_| failed("the Recycle Bin call stopped unexpectedly"))
        })
    }

    /// One file, one operation: see the module docs for why.
    fn recycle(path: &Path) -> Result<(), String> {
        if !path.is_absolute() {
            return Err("not a full path".into());
        }
        // (the shell reads `\` only)
        let name = path.to_string_lossy().replace('/', "\\");
        let op =
            w::CoCreateInstance::<w::IFileOperation>(&co::CLSID::FileOperation, None::<&w::IUnknown>, co::CLSCTX::ALL).map_err(|e| e.to_string())?;
        op.SetOperationFlags(co::FOF::NO_UI | co::FOF::ALLOWUNDO).map_err(|e| e.to_string())?;
        let sink = w::IFileOperationProgressSink::new_impl();
        // Asked before each delete: Windows sets this flag only for a file it will move to the Recycle Bin. Without it
        // the file would be erased, so the operation is aborted and the file stays.
        sink.PreDeleteItem(|flags, _| if flags.has(co::TSF::DELETE_RECYCLE_IF_POSSIBLE) { Ok(()) } else { Err(Box::new(co::HRESULT::E_ABORT)) });
        op.Advise(&sink).map_err(|e| e.to_string())?;
        let item = w::SHCreateItemFromParsingName::<w::IShellItem>(&name, None::<&w::IBindCtx>).map_err(|e| e.to_string())?;
        op.DeleteItem(&item, None).map_err(|e| e.to_string())?;
        match op.PerformOperations() {
            Ok(()) => Ok(()),
            Err(co::HRESULT::E_ABORT) => {
                Err("there is no Recycle Bin for this file (a network share, a drive with the bin turned off, or a file too large for it)".into())
            }
            Err(e) => Err(e.to_string()),
        }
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

/// The files that go with the photo files in `gone` (each already moved to the bin) and nothing else: `<file>.xmp`
/// always; `<stem>.xmp` and `<stem>.swarm.json` when no other file left in the folder has that stem (a raw and its
/// JPEG share `IMG_1.xmp`: it stays while either does).
fn companions(gone: &[PathBuf]) -> Vec<PathBuf> {
    let mut found = Vec::new();
    let mut folders: HashMap<PathBuf, Vec<PathBuf>> = HashMap::new();
    for file in gone {
        let Some(dir) = file.parent() else { continue };
        let listing = folders
            .entry(dir.to_path_buf())
            .or_insert_with(|| std::fs::read_dir(dir).map(|entries| entries.filter_map(|e| e.ok().map(|e| e.path())).collect()).unwrap_or_default());
        let Some(name) = file.file_name().map(|n| n.to_string_lossy().to_string()) else { continue };
        let same = |a: &str, b: &str| if cfg!(windows) { a.eq_ignore_ascii_case(b) } else { a == b };
        let named = |listing: &[PathBuf], wanted: &str| {
            listing.iter().find(|p| p.is_file() && p.file_name().is_some_and(|n| same(&n.to_string_lossy(), wanted))).cloned()
        };
        if let Some(own) = named(listing, &format!("{name}.xmp")) {
            found.push(own);
        }
        let stem = Path::new(&name).file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
        if stem.is_empty() {
            continue;
        }
        let is_companion = |n: &str| STEM_COMPANIONS.iter().any(|ext| same(n, &format!("{stem}.{ext}")));
        // another file of this stem still in the folder (the photo itself is gone from disk by now)
        let stem_in_use = listing.iter().any(|p| {
            p.exists()
                && p.file_name().is_some_and(|n| {
                    let n = n.to_string_lossy();
                    !is_companion(&n) && Path::new(n.as_ref()).file_stem().is_some_and(|s| same(&s.to_string_lossy(), &stem))
                })
        });
        if stem_in_use {
            continue;
        }
        for ext in STEM_COMPANIONS {
            if let Some(p) = named(listing, &format!("{stem}.{ext}"))
                && !found.contains(&p)
            {
                found.push(p);
            }
        }
    }
    found
}

/// Move the files of photos `ids` to the system's bin and take the photos out of the library: albums and stacks lose
/// them as with [`lightcraft_catalog::Catalog::delete_photos_permanently_ops`]. A photo whose file cannot be moved to
/// the bin stays, with its file ([`Outcome::kept`]). Not an undo step; the undo history is dropped when a photo left.
pub(crate) fn delete_from_disk(s: &mut Session, command: &str, ids: &[PhotoId]) -> Result<Outcome> {
    let trash = s.recycle_bin.clone().ok_or_else(|| bad(command, UNAVAILABLE))?;
    let mut seen = HashSet::new();
    let ids: Vec<PhotoId> = ids.iter().copied().filter(|id| seen.insert(*id) && s.catalog.photo(*id).is_some()).collect();
    // files other photos of the library are made from stay
    let used_elsewhere: HashSet<String> = s
        .catalog
        .photos()
        .filter(|p| !seen.contains(&p.id))
        .filter_map(|p| match &p.source {
            Source::File { path } => Some(key(path)),
            _ => None,
        })
        .collect();
    let mut out = Outcome::default();
    // each file once, with the photos made from it
    let mut files: Vec<(PathBuf, String, Vec<PhotoId>)> = Vec::new();
    let mut place: HashMap<String, usize> = HashMap::new();
    for id in &ids {
        let path = match s.catalog.photo(*id).map(|p| &p.source) {
            Some(Source::File { path }) => path.clone(),
            _ => {
                out.missing += 1;
                out.removed.push(*id);
                continue;
            }
        };
        let k = key(&path);
        if used_elsewhere.contains(&k) {
            out.shared += 1;
            out.removed.push(*id);
            continue;
        }
        match std::fs::symlink_metadata(&path) {
            Ok(meta) if meta.is_dir() => out.kept.push(Kept { id: *id, path, reason: "this is a folder, not a file".into() }),
            Ok(_) => match place.get(&k) {
                Some(i) => {
                    if let Some(entry) = files.get_mut(*i) {
                        entry.2.push(*id);
                    }
                }
                None => {
                    place.insert(k, files.len());
                    files.push((PathBuf::from(&path), path, vec![*id]));
                }
            },
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                out.missing += 1;
                out.removed.push(*id);
            }
            Err(e) => out.kept.push(Kept { id: *id, path, reason: e.to_string() }),
        }
    }
    let paths: Vec<PathBuf> = files.iter().map(|(p, ..)| p.clone()).collect();
    let mut results = if paths.is_empty() { Vec::new() } else { trash(&paths) }.into_iter();
    let mut gone = Vec::new();
    for (path, text, photos) in files {
        // (a hook that answered for fewer files than it was given moved none of the rest)
        let result = results.next().unwrap_or_else(|| Err(format!("not moved to the {}", bin_name())));
        // believed only when the file is really gone from its place
        let result = result.and_then(|()| if std::fs::symlink_metadata(&path).is_ok() { Err("the file is still there".to_string()) } else { Ok(()) });
        match result {
            Ok(()) => {
                out.files += 1;
                out.removed.extend(photos);
                gone.push(path);
            }
            Err(reason) => out.kept.extend(photos.into_iter().map(|id| Kept { id, path: text.clone(), reason: reason.clone() })),
        }
    }
    let with = companions(&gone);
    if !with.is_empty() {
        out.sidecars = trash(&with).into_iter().filter(|moved| moved.is_ok()).count();
    }
    if !out.removed.is_empty() {
        let op = s.catalog.delete_photos_permanently_ops(&out.removed);
        s.commit_final(op)?;
    }
    Ok(out)
}
