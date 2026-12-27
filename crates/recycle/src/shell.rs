//! The shell's COM calls. Every `unsafe` block is a call into that API (or freeing the memory it
//! hands back); the module's functions are safe.
//!
//! Threading: the shell's transfer objects want a single-threaded apartment, and the caller's thread
//! may have another kind or none, so each call runs on a short-lived thread of its own
//! ([`in_apartment`]). No COM object leaves it, an error's own included.
#![allow(unsafe_code)]

use std::io;
use std::path::{Component, Path, PathBuf};

use windows::Win32::Foundation::ERROR_ALREADY_EXISTS;
use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE, CoInitializeEx, CoTaskMemFree, CoUninitialize};
use windows::Win32::UI::Shell::{
    BHID_Transfer, COPYENGINE_E_ACCESS_DENIED_SRC, COPYENGINE_E_RECYCLE_BIN_NOT_FOUND, COPYENGINE_E_RECYCLE_FORCE_NUKE,
    COPYENGINE_E_RECYCLE_SIZE_TOO_BIG, COPYENGINE_E_SHARING_VIOLATION_SRC, FOLDERID_RecycleBinFolder, IShellItem, ITransferSource, KF_FLAG_DEFAULT,
    SHCreateItemFromParsingName, SHGetKnownFolderItem, SIGDN_FILESYSPATH, TSF_NORMAL,
};
use windows::core::{Error, HSTRING, Result};

use crate::Refused;

/// Move `file` to the Recycle Bin of its drive. `Ok(Some(at))`: it is there now, under that path,
/// which [`put_back`] takes; `Ok(None)`: it is there, but the shell did not say where. A folder goes
/// whole: the caller refuses one where it only means a file.
pub fn recycle(file: &Path) -> std::result::Result<Option<PathBuf>, Refused> {
    let Some((folder, name)) = split(file) else {
        return Err(Refused::Failed(format!("{}: not a name the Recycle Bin can take", file.display())));
    };
    let recycled = in_apartment(|| {
        // SAFETY: both items are live, counted references of this thread's apartment; the new item is one we own.
        let new = unsafe {
            let bin: IShellItem = SHGetKnownFolderItem(&FOLDERID_RecycleBinFolder, KF_FLAG_DEFAULT, None)?;
            transfer_source(&folder)?.RecycleItem(&item(&folder.join(&name))?, &bin, TSF_NORMAL.0 as u32)?
        };
        Ok(path_of(&new).ok())
    });
    match recycled {
        Ok(Ok(at)) => Ok(at),
        // (a success that names no new item)
        Ok(Err(e)) if e.code().is_ok() && std::fs::symlink_metadata(file).is_err_and(|e| e.kind() == io::ErrorKind::NotFound) => Ok(None),
        Ok(Err(e)) => Err(match e.code() {
            COPYENGINE_E_RECYCLE_BIN_NOT_FOUND | COPYENGINE_E_RECYCLE_FORCE_NUKE => Refused::NoBin,
            COPYENGINE_E_RECYCLE_SIZE_TOO_BIG => Refused::TooLarge,
            _ => Refused::Failed(format!("{}: {}", file.display(), words(&e))),
        }),
        Err(e) => Err(Refused::Failed(format!("{}: the Recycle Bin can't be reached: {e}", file.display()))),
    }
}

/// Move the recycled file `at` (from [`recycle`]) back to `to`, whose folder is there. Whatever is at
/// `to` now is never replaced: that is an [`io::ErrorKind::AlreadyExists`], and the file stays in the
/// bin.
pub fn put_back(at: &Path, to: &Path) -> io::Result<()> {
    let (Some((bin, recycled)), Some((folder, name))) = (split(at), split(to)) else {
        return Err(io::Error::new(io::ErrorKind::InvalidInput, format!("{}: not a name the Recycle Bin can take", to.display())));
    };
    in_apartment(|| {
        // SAFETY: both items are live, counted references of this thread's apartment, and `name` outlives the call.
        // `TSF_NORMAL` is "fail if the destination already exists".
        unsafe { transfer_source(&bin)?.MoveItem(&item(&bin.join(&recycled))?, &item(&folder)?, &HSTRING::from(&name), TSF_NORMAL.0 as u32) }
            .map(drop)
    })?
    .map_err(|e| {
        if e.code() == ERROR_ALREADY_EXISTS.to_hresult() {
            io::Error::new(io::ErrorKind::AlreadyExists, format!("{}: another file is there now", to.display()))
        } else {
            io::Error::other(format!("{}: {}", to.display(), words(&e)))
        }
    })?;
    // the bin's note about it goes with it (the file is back either way: a note that can't be removed is
    // written to the log, and Explorer does not list a note without its file)
    if let Some(note) = note_of(&bin, &recycled)
        && let Err(e) = std::fs::remove_file(&note)
    {
        log::warn!("{}: the Recycle Bin's note about a file put back can't be removed: {e}", note.display());
    }
    Ok(())
}

/// The bin keeps where a file was in a note beside it: `$IABC123.dng` for `$RABC123.dng`. `None` for
/// a file that is not in a bin, whose neighbours are nobody's notes.
fn note_of(folder: &Path, recycled: &str) -> Option<PathBuf> {
    let in_a_bin = folder.components().any(|c| matches!(c, Component::Normal(n) if n.eq_ignore_ascii_case("$Recycle.Bin")));
    recycled.strip_prefix("$R").filter(|_| in_a_bin).map(|rest| folder.join(format!("$I{rest}")))
}

/// The folder and the name of `path` as the shell reads them: absolute, with `\` only and without the
/// `\\?\` prefix. `None` when it can't be said that way: a name that is not text, or one the shell reads
/// as another. It drops the spaces and dots a file's or a folder's name ends in, so for a file in `2024 `
/// it would take the one of that name in `2024`.
fn split(path: &Path) -> Option<(PathBuf, String)> {
    let full = std::path::absolute(path).ok()?;
    let text = full.to_str()?;
    let plain = match text.strip_prefix(r"\\?\") {
        Some(rest) => PathBuf::from(rest.strip_prefix(r"UNC\").map_or_else(|| rest.to_string(), |share| format!(r"\\{share}"))),
        None => full,
    };
    // (Windows cleans the end of a path the same way: a folder's name is only looked at when it is last)
    let as_written = |part: &Path| std::path::absolute(part).is_ok_and(|cleaned| cleaned.as_os_str() == part.as_os_str());
    if !plain.ancestors().all(as_written) {
        return None;
    }
    Some((plain.parent()?.to_path_buf(), plain.file_name()?.to_str()?.to_string()))
}

/// What to say about an error of the shell's: its copy engine's own codes have no text.
fn words(e: &Error) -> String {
    match e.code() {
        COPYENGINE_E_SHARING_VIOLATION_SRC => "another program has the file open".into(),
        COPYENGINE_E_ACCESS_DENIED_SRC => "you don't have permission to move the file".into(),
        code if code.is_ok() => "the shell did not say what became of the file".into(),
        code => match e.message() {
            text if text.trim().is_empty() => format!("the shell refused ({:#010x})", code.0),
            text => text.trim().to_string(),
        },
    }
}

/// `work` on a new thread, with COM ready on it. The outer error: the thread could not start or stopped
/// unexpectedly. COM that could not start is an error like `work`'s own.
fn in_apartment<T: Send>(work: impl FnOnce() -> Result<T> + Send) -> io::Result<Result<T>> {
    /// COM on this thread, for as long as this lives.
    struct Apartment;
    impl Drop for Apartment {
        fn drop(&mut self) {
            // SAFETY: balances the successful `CoInitializeEx` below, on the same thread.
            unsafe { CoUninitialize() }
        }
    }
    std::thread::scope(|scope| {
        let thread = std::thread::Builder::new().name("lc-recycle".into()).spawn_scoped(scope, || {
            // SAFETY: plain COM initialization of this new thread, balanced by `Apartment`.
            unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE) }.ok()?;
            let _com = Apartment;
            // (the code alone: an error can hold a COM object with its text)
            work().map_err(|e| Error::from_hresult(e.code()))
        })?;
        thread.join().map_err(|_| io::Error::other("the shell's file operation stopped unexpectedly"))
    })
}

fn item(path: &Path) -> Result<IShellItem> {
    let name = HSTRING::from(&*path.to_string_lossy());
    // SAFETY: `name` is a NUL-terminated string that outlives the call; the result is a counted reference.
    unsafe { SHCreateItemFromParsingName(&name, None) }
}

/// What moves files out of `folder`.
fn transfer_source(folder: &Path) -> Result<ITransferSource> {
    // SAFETY: the item is a live reference, and the handler asked for is an `ITransferSource`.
    unsafe { item(folder)?.BindToHandler(None, &BHID_Transfer) }
}

fn path_of(item: &IShellItem) -> Result<PathBuf> {
    // SAFETY: the item is a live reference. The name is a NUL-terminated CoTaskMemAlloc string that is ours to
    // free, once, after it was copied.
    unsafe {
        let name = item.GetDisplayName(SIGDN_FILESYSPATH)?;
        let path = name.to_string();
        CoTaskMemFree(Some(name.0 as *const _));
        Ok(PathBuf::from(path?))
    }
}
