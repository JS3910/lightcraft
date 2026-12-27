//! Stacking by generation: the files one run of an image generator wrote become one stack at import, and
//! `stack.autoGeneration` does the same for photos imported before generations were read.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use lightcraft_catalog::{Catalog, Op, Photo, PhotoId, Source};
use lightcraft_meta::Generation;
use serde_json::json;

use crate::Session;
use crate::import::{ImportMode, import};
use crate::media::ProbeInfo;

/// What the stand-in probe says a file is: which run wrote it (`""`: no generation parameters), whether it is an
/// intermediate, and how far into the run it was made. A file it doesn't list can't be read.
type Files = &'static [(&'static str, &'static str, bool, f64)];

const RUN: Files = &[
    ("a.jpg", "one", true, 1.0),
    ("a-1.jpg", "one", false, 5.0),
    ("a-2.jpg", "one", true, 3.0),
    ("b.jpg", "two", false, 2.0),
    ("photo.jpg", "", false, 0.0),
];

/// An empty library whose files are read by a stand-in for the probe, and a folder holding `files`.
fn session(tag: &str, files: Files, on_disk: &[&str]) -> (Session, PathBuf) {
    let dir = std::env::temp_dir().join(format!("lc-generation-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    for name in on_disk {
        std::fs::write(dir.join(name), name.as_bytes()).unwrap();
    }
    let mut s = Session::new();
    s.catalog = Catalog::new();
    s.media.file_probe = Some(Arc::new(move |path: &str| {
        let name = Path::new(path).file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
        let (_, key, intermediate, seconds) = files.iter().find(|f| f.0 == name).ok_or(format!("{name}: unreadable"))?;
        let mut info = ProbeInfo {
            format: "JPEG".into(),
            width: 6,
            height: 4,
            file_size: 8,
            content_hash: Some(format!("hash-of-{name}")),
            ..Default::default()
        };
        info.meta.generation = (!key.is_empty()).then(|| Generation { key: key.to_string(), intermediate: *intermediate, seconds: Some(*seconds) });
        Ok(info)
    }));
    (s, dir)
}

fn id_of(s: &Session, name: &str) -> PhotoId {
    s.catalog.photos().find(|p| p.file_name == name).map(|p| p.id).unwrap_or_else(|| panic!("{name} is in the library"))
}

/// The file names of the stack `name` is in, top first.
fn stack_of(s: &Session, name: &str) -> Vec<String> {
    let names = |st: &lightcraft_catalog::Stack| st.photos.iter().map(|p| s.catalog.photo(*p).unwrap().file_name.clone()).collect();
    s.catalog.stack_of(id_of(s, name)).map(names).unwrap_or_default()
}

#[test]
fn an_import_stacks_each_generation_in_its_own_undo_step() {
    let names: Vec<&str> = RUN.iter().map(|f| f.0).collect();
    let (mut s, dir) = session("import", RUN, &names);
    let report = import(&mut s, &[dir.to_string_lossy().to_string()], ImportMode::Add).unwrap();
    assert_eq!(report.imported.len(), 5);
    assert_eq!((report.stacked, report.stacks), (3, 1));
    assert_eq!(stack_of(&s, "a.jpg"), ["a-1.jpg", "a-2.jpg", "a.jpg"], "the final on top, then the stages from the latest back");
    assert!(s.catalog.stack_of(id_of(&s, "a.jpg")).unwrap().collapsed);
    assert!(stack_of(&s, "b.jpg").is_empty() && stack_of(&s, "photo.jpg").is_empty());
    // the grid shows the final in place of the generation's three files
    let shown = s.visible_cloned();
    assert_eq!(shown.len(), 3);
    assert!(shown.contains(&id_of(&s, "a-1.jpg")) && !shown.contains(&id_of(&s, "a.jpg")));
    // one step back takes the import and its stacks away together
    s.execute("edit.undo", &json!({})).unwrap();
    assert_eq!((s.catalog.photos().count(), s.catalog.stacks().count()), (0, 0));
    let _ = std::fs::remove_dir_all(&dir);
}

/// The stacking is a commit of its own inside the import, and must not count towards the steps the command folds.
#[test]
fn undoing_an_import_that_stacked_leaves_the_step_before_it() {
    let (mut s, dir) = session("before", RUN, &["a.jpg", "a-1.jpg"]);
    s.execute("album.create", &json!({"name": "Mine"})).unwrap();
    let r = s.execute("library.import", &json!({"paths": [dir.to_string_lossy()], "mode": "add"})).unwrap();
    assert_eq!(r["stacks"], 1, "{r}");
    s.execute("edit.undo", &json!({})).unwrap();
    assert_eq!(s.catalog.photos().count(), 0);
    assert!(s.catalog.albums().any(|a| a.name == "Mine"), "the album made before the import stays");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_file_imported_later_joins_the_stack_of_its_generation() {
    let (mut s, dir) = session("later", RUN, &["a.jpg", "a-2.jpg"]);
    let folder = [dir.to_string_lossy().to_string()];
    assert_eq!(import(&mut s, &folder, ImportMode::Add).unwrap().stacks, 1);
    assert_eq!(stack_of(&s, "a.jpg"), ["a-2.jpg", "a.jpg"], "no final yet: the latest stage is on top");
    // the run's final image is written after the first import
    std::fs::write(dir.join("a-1.jpg"), b"a-1.jpg").unwrap();
    let report = import(&mut s, &folder, ImportMode::Add).unwrap();
    assert_eq!((report.imported.len(), report.stacked, report.stacks), (1, 1, 1));
    assert_eq!(stack_of(&s, "a.jpg"), ["a-1.jpg", "a-2.jpg", "a.jpg"]);
    assert_eq!(s.catalog.stacks().count(), 1);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_command_reads_photos_imported_before_and_stacks_them() {
    // (`gone.jpg` is in the library and its file can't be read)
    let (mut s, dir) = session("command", RUN, &[]);
    for name in RUN.iter().map(|f| f.0).chain(["gone.jpg"]) {
        let id = s.catalog.alloc_photo_id();
        let path = dir.join(name).to_string_lossy().to_string();
        s.catalog.apply(Op::AddPhoto { photo: Box::new(Photo::new(id, Source::File { path }, name, "JPEG", 6, 4, "2026-01-01")) }).unwrap();
    }
    s.refresh_view();
    // a preview reads nothing: it says what it would have to read
    let preview = s.execute("stack.autoGeneration", &json!({"preview": true})).unwrap();
    assert_eq!(preview, json!({"stacks": 0, "photos": 0, "unread": 6}));
    assert!(s.catalog.photos().all(|p| p.meta.generation.is_none()) && s.catalog.stacks().count() == 0);

    let done = s.execute("stack.autoGeneration", &json!({})).unwrap();
    assert_eq!(done, json!({"stacks": 1, "photos": 3, "read": 5, "unreadable": 1}));
    assert_eq!(stack_of(&s, "a.jpg"), ["a-1.jpg", "a-2.jpg", "a.jpg"]);
    assert_eq!(s.selection.active.filter(|a| !s.visible_cloned().contains(a)), None, "the active photo is one the grid shows");
    // undo takes the stack apart; what the files said stays, so the next run reads only the files that said nothing
    s.execute("edit.undo", &json!({})).unwrap();
    assert_eq!(s.catalog.stacks().count(), 0);
    assert!(s.catalog.photo(id_of(&s, "a.jpg")).unwrap().meta.generation.is_some());
    let again = s.execute("stack.autoGeneration", &json!({})).unwrap();
    assert_eq!(again, json!({"stacks": 1, "photos": 3, "read": 1, "unreadable": 1}));
    // named photos only: two files of the run are a stack of two, and a third named later joins it
    s.execute("edit.undo", &json!({})).unwrap();
    let two = [id_of(&s, "a.jpg").0, id_of(&s, "a-2.jpg").0];
    assert_eq!(s.execute("stack.autoGeneration", &json!({"ids": two})).unwrap()["photos"], 2);
    assert_eq!(s.execute("stack.autoGeneration", &json!({"ids": [id_of(&s, "a-1.jpg").0]})).unwrap()["photos"], 1);
    assert_eq!(stack_of(&s, "a.jpg"), ["a-1.jpg", "a-2.jpg", "a.jpg"]);
}
