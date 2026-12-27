//! Deleting from disk (`photo.deletePermanently`, `photo.delete {disk: true}`, `library.emptyRecentlyDeleted`): a
//! photo's file goes to the system's bin and its record leaves the library; a file the bin does not take is never
//! erased. `photo.removeFromLibrary` drops the record and keeps the file.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use lightcraft_catalog::{Catalog, PhotoId};
use serde_json::{Value, json};

use crate::Session;
use crate::import::{ImportMode, import};
use crate::media::ProbeInfo;
use crate::recycle_bin::Plan;

/// A stand-in for the system's bin: a file "moved to the bin" is moved into the folder `bin`. A file with `locked` in
/// its name is one the bin does not take (as Windows does not recycle a file on a network share).
pub(super) fn moving_to(bin: PathBuf) -> crate::recycle_bin::RecycleBin {
    Arc::new(move |paths: &[PathBuf]| {
        paths
            .iter()
            .map(|p| {
                let name = p.file_name().unwrap().to_string_lossy().to_string();
                if name.contains("locked") {
                    return Err("there is no bin for this file".to_string());
                }
                std::fs::create_dir_all(&bin).and_then(|()| std::fs::rename(p, bin.join(&name))).map_err(|e| e.to_string())
            })
            .collect()
    })
}

/// A library of the `photos` in a folder that also holds `others`, read by a stand-in for the probe, with
/// [`moving_to`] a folder next to the photos as its bin.
fn library(tag: &str, photos: &[&str], others: &[&str]) -> (Session, PathBuf, PathBuf) {
    let root = std::env::temp_dir().join(format!("lc-recycle-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let (dir, bin) = (root.join("photos"), root.join("bin"));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::create_dir_all(&bin).unwrap();
    for name in photos.iter().chain(others) {
        std::fs::write(dir.join(name), name.as_bytes()).unwrap();
    }
    let mut s = Session::new();
    s.catalog = Catalog::new();
    s.media.file_probe = Some(Arc::new(|path: &str| {
        let name = Path::new(path).file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
        if !name.ends_with(".jpg") && !name.ends_with(".jpeg") {
            return Err(format!("{name}: not a photo"));
        }
        Ok(ProbeInfo {
            format: "JPEG".into(),
            width: 6,
            height: 4,
            file_size: 8,
            content_hash: Some(format!("hash-of-{name}")),
            ..Default::default()
        })
    }));
    s.recycle_bin = Some(moving_to(bin.clone()));
    let report = import(&mut s, &[dir.to_string_lossy().to_string()], ImportMode::Add).unwrap();
    assert_eq!(report.imported.len(), photos.len());
    // (the commands are for a library with something selected; each test names its photos)
    s.execute("library.selectAll", &json!({})).unwrap();
    (s, dir, bin)
}

fn id_of(s: &Session, name: &str) -> PhotoId {
    s.catalog.photos().find(|p| p.file_name == name).map(|p| p.id).unwrap_or_else(|| panic!("{name} is in the library"))
}

fn has(s: &Session, name: &str) -> bool {
    s.catalog.photos().any(|p| p.file_name == name)
}

/// The names of the photos the view shows, sorted.
fn listed(s: &mut Session) -> Vec<String> {
    let mut names: Vec<String> = s.visible_cloned().iter().map(|id| s.catalog.photo(*id).unwrap().file_name.clone()).collect();
    names.sort();
    names
}

/// The names in `dir`, sorted.
fn names(dir: &Path) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(dir).unwrap().map(|e| e.unwrap().file_name().to_string_lossy().to_string()).collect();
    names.sort();
    names
}

#[test]
fn a_deleted_photo_goes_to_the_bin_with_the_files_that_are_only_its_own() {
    // `a` has all three kinds of sidecar; `pair.jpg` shares its stem (and so `pair.xmp`) with `pair.dng`, which stays
    let (mut s, dir, bin) = library(
        "sidecars",
        &["a.jpg", "pair.jpg", "keep.jpg"],
        &["a.xmp", "a.jpg.xmp", "a.swarm.json", "pair.dng", "pair.xmp", "keep.xmp", "notes.txt"],
    );
    let (a, pair) = (id_of(&s, "a.jpg"), id_of(&s, "pair.jpg"));
    // an earlier step that is about the photos about to go alone
    s.execute("photo.rate", &json!({"ids": [a.0, pair.0], "rating": 3})).unwrap();
    let r = s.execute("photo.deletePermanently", &json!({"ids": [a.0, pair.0]})).unwrap();
    assert_eq!((r["deleted"].as_u64(), r["files"].as_u64(), r["sidecars"].as_u64()), (Some(2), Some(2), Some(3)), "{r}");
    assert_eq!(r["kept"], json!([]));
    assert_eq!(names(&bin), ["a.jpg", "a.jpg.xmp", "a.swarm.json", "a.xmp", "pair.jpg"]);
    assert_eq!(names(&dir), ["keep.jpg", "keep.xmp", "notes.txt", "pair.dng", "pair.xmp"], "another photo's files and a shared sidecar stay");
    assert!(!has(&s, "a.jpg") && !has(&s, "pair.jpg") && has(&s, "keep.jpg"));
    // the bin is the way back, not undo: of the steps before it, only the import still has something to take back
    s.execute("edit.undo", &json!({})).unwrap();
    assert!(s.catalog.is_empty() && s.undo.is_empty());
    s.execute("edit.redo", &json!({})).unwrap();
    assert!(!has(&s, "a.jpg") && !has(&s, "pair.jpg") && has(&s, "keep.jpg"));
}

/// A delete leaves alone what undo and redo do to other photos, while its files move and after.
#[test]
fn steps_about_other_photos_are_undone_and_redone_during_and_after_a_delete() {
    let (mut s, ..) = library("undo", &["a.jpg", "b.jpg", "c.jpg", "d.jpg"], &[]);
    let [a, b, c, d] = ["a.jpg", "b.jpg", "c.jpg", "d.jpg"].map(|name| id_of(&s, name));
    let rating = |s: &Session, id: PhotoId| s.catalog.photo(id).unwrap().rating;
    let run = |s: &mut Session, command: &str| s.execute(command, &json!({}));
    s.execute("photo.rate", &json!({"ids": [a.0, b.0], "rating": 3})).unwrap();
    s.execute("photo.rate", &json!({"ids": [c.0], "rating": 5})).unwrap();
    s.execute("photo.rate", &json!({"ids": [d.0], "rating": 1})).unwrap();
    run(&mut s, "edit.undo").unwrap();

    // while the files of `b` move
    s.hide_for_delete(&[b]).unwrap();
    let plan = Plan::new(&s, "photo.delete", &[b]).unwrap();
    run(&mut s, "edit.undo").unwrap();
    assert_eq!(rating(&s, c), 0);
    assert!(run(&mut s, "edit.undo").is_err(), "the next step changes `b` too: it waits");
    assert_eq!((rating(&s, a), rating(&s, b)), (3, 3));
    run(&mut s, "edit.redo").unwrap();
    assert_eq!(rating(&s, c), 5);

    let out = s.finish_delete("photo.delete", plan.work(&AtomicBool::new(false), &|_, _| ())).unwrap();
    s.show_after_delete(&[b]);
    assert_eq!(out.removed, [b]);
    run(&mut s, "edit.redo").unwrap();
    assert_eq!(rating(&s, d), 1, "what was undone before the delete can still be done again");
    for _ in 0..3 {
        run(&mut s, "edit.undo").unwrap();
    }
    assert_eq!([a, c, d].map(|id| rating(&s, id)), [0, 0, 0], "and `a` has its own part of the shared step undone");
    assert!(!has(&s, "b.jpg"));
}

/// Two files share a sidecar, are renamed together, and the one the sidecar belonged to is deleted: undoing the rename
/// takes the sidecar along with the file that has it to itself now.
#[test]
fn undoing_a_rename_brings_the_sidecar_a_deleted_photo_left_to_the_other() {
    let (mut s, dir, _) = library("undo-rename", &["p.jpeg", "p.jpg"], &["p.xmp"]);
    let ids = ["p.jpeg", "p.jpg"].map(|name| id_of(&s, name).0);
    s.execute("photo.rename", &json!({"ids": ids, "template": "{name}-new"})).unwrap();
    assert_eq!(names(&dir), ["p-new.jpeg", "p-new.jpg", "p-new.xmp"]);
    s.execute("photo.deletePermanently", &json!({"ids": [ids[0]]})).unwrap();
    assert_eq!(names(&dir), ["p-new.jpg", "p-new.xmp"]);
    s.execute("edit.undo", &json!({})).unwrap();
    assert_eq!(names(&dir), ["p.jpg", "p.xmp"]);
    assert!(has(&s, "p.jpg"));
}

#[test]
fn a_file_the_bin_does_not_take_stays_with_its_photo() {
    let (mut s, dir, bin) = library("refused", &["a.jpg", "locked.jpg", "b.jpg"], &["locked.xmp"]);
    let ids: Vec<u64> = ["a.jpg", "locked.jpg", "b.jpg"].iter().map(|n| id_of(&s, n).0).collect();
    let r = s.execute("photo.deletePermanently", &json!({"ids": ids})).unwrap();
    assert_eq!((r["deleted"].as_u64(), r["files"].as_u64()), (Some(2), Some(2)), "{r}");
    let kept = r["kept"].as_array().unwrap();
    assert_eq!(kept.len(), 1, "{r}");
    assert_eq!(kept[0]["id"], json!(ids[1]));
    assert!(kept[0]["reason"].as_str().is_some_and(|why| !why.is_empty()), "{r}");
    assert_eq!(names(&dir), ["locked.jpg", "locked.xmp"], "neither the file nor its sidecar is touched");
    assert_eq!(names(&bin), ["a.jpg", "b.jpg"]);
    assert!(has(&s, "locked.jpg") && !has(&s, "a.jpg") && !has(&s, "b.jpg"));
}

#[test]
fn a_bin_that_says_it_took_a_file_still_there_is_not_believed() {
    let (mut s, dir, _) = library("liar", &["a.jpg"], &[]);
    s.recycle_bin = Some(Arc::new(|paths: &[PathBuf]| paths.iter().map(|_| Ok(())).collect()));
    let r = s.execute("photo.deletePermanently", &json!({"ids": [id_of(&s, "a.jpg").0]})).unwrap();
    assert_eq!((r["deleted"].as_u64(), r["kept"].as_array().map(Vec::len)), (Some(0), Some(1)), "{r}");
    assert!(has(&s, "a.jpg") && dir.join("a.jpg").is_file());
}

#[test]
fn without_a_bin_nothing_is_deleted_and_remove_from_library_keeps_the_file() {
    let (mut s, dir, _) = library("no-bin", &["a.jpg", "b.jpg"], &[]);
    s.recycle_bin = None;
    let a = id_of(&s, "a.jpg");
    s.execute("photo.delete", &json!({"ids": [id_of(&s, "b.jpg").0]})).unwrap();
    let refused: [(&str, Value); 3] = [
        ("photo.deletePermanently", json!({"ids": [a.0]})),
        ("photo.delete", json!({"ids": [a.0], "disk": true})),
        ("library.emptyRecentlyDeleted", json!({})),
    ];
    for (command, params) in refused {
        let e = s.execute(command, &params).unwrap_err().to_string();
        assert!(e.contains("photo.removeFromLibrary"), "{command} says what does work here: {e}");
    }
    assert!(has(&s, "a.jpg") && has(&s, "b.jpg"));
    assert_eq!(names(&dir), ["a.jpg", "b.jpg"]);

    assert_eq!(s.execute("photo.removeFromLibrary", &json!({"ids": [a.0]})).unwrap(), json!({"removed": 1}));
    assert!(!has(&s, "a.jpg"));
    assert!(dir.join("a.jpg").is_file(), "the file stays");
    s.execute("edit.undo", &json!({})).unwrap();
    assert!(has(&s, "a.jpg"), "and the photo comes back with undo");
}

#[test]
fn a_file_another_photo_is_made_from_stays_until_the_last_of_them_goes() {
    let (mut s, dir, bin) = library("copies", &["a.jpg"], &[]);
    let a = id_of(&s, "a.jpg");
    let copy = PhotoId(s.execute("photo.virtualCopy", &json!({"ids": [a.0]})).unwrap()["ids"][0].as_u64().unwrap());
    let r = s.execute("photo.deletePermanently", &json!({"ids": [copy.0]})).unwrap();
    assert_eq!((r["deleted"].as_u64(), r["files"].as_u64(), r["shared"].as_u64()), (Some(1), Some(0), Some(1)), "{r}");
    assert!(dir.join("a.jpg").is_file() && s.catalog.photo(a).is_some() && s.catalog.photo(copy).is_none());

    // both at once: the file is nobody else's, and goes once
    let copy = PhotoId(s.execute("photo.virtualCopy", &json!({"ids": [a.0]})).unwrap()["ids"][0].as_u64().unwrap());
    let r = s.execute("photo.deletePermanently", &json!({"ids": [a.0, copy.0]})).unwrap();
    assert_eq!((r["deleted"].as_u64(), r["files"].as_u64(), r["shared"].as_u64()), (Some(2), Some(1), Some(0)), "{r}");
    assert_eq!(names(&bin), ["a.jpg"]);
    assert_eq!(s.catalog.len(), 0);
}

#[test]
fn delete_from_disk_takes_a_collapsed_stack_and_emptying_takes_recently_deleted_only() {
    let (mut s, dir, bin) = library("stack", &["a.jpg", "b.jpg", "c.jpg", "d.jpg"], &[]);
    let [a, b, c] = ["a.jpg", "b.jpg", "c.jpg"].map(|n| id_of(&s, n));
    s.execute("stack.group", &json!({"ids": [a.0, b.0], "top": a.0})).unwrap();
    s.execute("library.select", &json!({"ids": [a.0]})).unwrap();
    let r = s.execute("photo.delete", &json!({"disk": true})).unwrap();
    assert_eq!((r["changed"].as_u64(), r["files"].as_u64()), (Some(2), Some(2)), "{r}");
    assert_eq!(names(&bin), ["a.jpg", "b.jpg"]);

    s.execute("photo.delete", &json!({"ids": [c.0]})).unwrap();
    assert!(dir.join("c.jpg").is_file(), "Recently Deleted keeps the file");
    let r = s.execute("library.emptyRecentlyDeleted", &json!({})).unwrap();
    assert_eq!((r["deleted"].as_u64(), r["files"].as_u64()), (Some(1), Some(1)), "{r}");
    assert_eq!(names(&dir), ["d.jpg"]);
    assert!(has(&s, "d.jpg") && s.catalog.len() == 1);
}

/// A delete that is stopped has deleted the photos it reached, file and record, and left the others as they were: hidden
/// while it was at work, shown again after it.
#[test]
fn a_stopped_delete_leaves_the_photos_it_did_not_reach() {
    let photos: Vec<String> = (0..30).map(|i| format!("p{i:02}.jpg")).collect();
    let (mut s, dir, bin) = library("stopped", &photos.iter().map(String::as_str).collect::<Vec<_>>(), &[]);
    let ids: Vec<PhotoId> = photos[..28].iter().map(|name| id_of(&s, name)).collect();
    // (the ✕ comes while the first files move)
    let stop = Arc::new(AtomicBool::new(false));
    let (moving, pressed) = (moving_to(bin.clone()), stop.clone());
    s.recycle_bin = Some(Arc::new(move |paths: &[PathBuf]| {
        pressed.store(true, Ordering::Relaxed);
        moving(paths)
    }));

    s.hide_for_delete(&ids).unwrap();
    assert_eq!(listed(&mut s), ["p28.jpg", "p29.jpg"], "they leave the view at once");
    assert!(s.selected().iter().all(|id| !ids.contains(id)), "and the selection");
    let plan = Plan::new(&s, "photo.delete", &ids).unwrap();
    assert!(Plan::new(&s, "photo.delete", &ids).is_err(), "one at a time");
    assert!(s.execute("photo.rename", &json!({"template": "x"})).is_err(), "no file is renamed under it");
    let work = plan.work(&stop, &|_, _| ());
    let out = s.finish_delete("photo.delete", work).unwrap();
    s.show_after_delete(&ids);

    assert!(!out.removed.is_empty() && out.stopped > 0 && out.removed.len() + out.stopped == ids.len(), "{out:?}");
    assert_eq!(listed(&mut s), names(&dir), "the library lists the files that are there, and shows them again");
    assert_eq!(names(&bin).len(), out.files);
    assert!(!s.trash_busy(), "another delete may start");
}
