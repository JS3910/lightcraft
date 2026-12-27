//! Delete from Disk in the background ([`crate::delete_run`]): the window is free while the files go to the bin.
//!
//! The tests use a bin of their own (a folder in a scratch directory) that holds every file back until it is let through.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, Mutex};
use std::time::Duration;

use lightcraft_catalog::{Op, Photo, PhotoId, Source};
use serde_json::json;

use crate::headless::Headless;
use crate::{LightcraftApp, Services};

const T: Duration = Duration::from_secs(60);

/// How many files may go to the bin, and what waits for more. Lets everything through when a test ends, however it ends,
/// so no worker is left waiting.
#[derive(Clone, Default)]
struct Gate(Arc<(Mutex<usize>, Condvar)>);

impl Gate {
    fn pass(&self) {
        let mut let_through = self.0.0.lock().unwrap();
        while *let_through == 0 {
            let_through = self.0.1.wait(let_through).unwrap();
        }
        *let_through -= 1;
    }

    fn let_through(&self, files: usize) {
        let mut n = self.0.0.lock().unwrap();
        *n = n.saturating_add(files);
        self.0.1.notify_all();
    }
}

struct Fixture {
    h: Headless,
    ids: Vec<PhotoId>,
    dir: PathBuf,
    gate: Gate,
}

impl Drop for Fixture {
    fn drop(&mut self) {
        self.gate.let_through(1_000_000);
        crate::tasks::wait(&mut self.h.app, &self.h.view.ctx, T);
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

/// A library of `n` photos, each with a file, in the grid.
fn fixture(tag: &str, n: u64) -> Fixture {
    let dir = std::env::temp_dir().join(format!("lc-delete-run-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(dir.join("bin")).unwrap();
    let mut s = lightcraft_engine::Session::new();
    for id in 1..=n {
        let name = format!("p{id:02}.jpg");
        let path = dir.join(&name);
        std::fs::write(&path, "x").unwrap();
        let source = Source::File { path: path.to_string_lossy().to_string() };
        let photo = Photo::new(PhotoId(id), source, &name, "JPEG", 60, 40, "2026-01-01T00:00:00");
        s.catalog.apply(Op::AddPhoto { photo: Box::new(photo) }).unwrap();
    }
    let gate = Gate::default();
    let (held, bin) = (gate.clone(), dir.join("bin"));
    s.recycle_bin = Some(Arc::new(move |paths: &[PathBuf]| {
        let to_bin = |p: &PathBuf| {
            held.pass();
            std::fs::rename(p, bin.join(p.file_name().unwrap())).map_err(|e| e.to_string())
        };
        paths.iter().map(to_bin).collect()
    }));
    let mut h = Headless::new(LightcraftApp::new(s, Services { png: None, ..Default::default() }), [1200.0, 800.0], 1.0);
    h.app.ui.settings.delete_from_disk = true;
    assert_eq!(h.request("ui.set", json!({"view": "photoGrid"}), T)["ok"], true);
    h.settle(T);
    let ids = h.app.session.visible_cloned();
    assert_eq!(ids.len() as u64, n);
    Fixture { h, ids, dir, gate }
}

impl Fixture {
    fn run(&mut self, command: &str, params: serde_json::Value) {
        let r = self.h.request("engine.execute", json!({"command": command, "params": params}), T);
        assert_eq!(r["ok"], true, "{command}: {r}");
    }

    /// Select `photos`, press Delete and answer the question with Return.
    fn delete(&mut self, photos: &[PhotoId]) {
        self.run("library.select", json!({"ids": photos.iter().map(|id| id.0).collect::<Vec<_>>()}));
        for key in ["delete", "Enter"] {
            assert_eq!(self.h.request("ui.key", json!({"key": key}), T)["ok"], true);
            assert!(self.h.step_until(T, |h| h.app.ui.dialog.is_some() == (key == "delete")), "{key}: {:?}", self.h.app.ui.dialog);
        }
    }

    fn in_library(&self, id: PhotoId) -> bool {
        self.h.app.session.catalog.photo(id).is_some()
    }

    /// The photo files that are still in their folder.
    fn files(&self) -> usize {
        std::fs::read_dir(&self.dir).unwrap().filter(|e| Path::is_file(&e.as_ref().unwrap().path())).count()
    }
}

#[test]
fn the_window_is_free_and_shows_progress_while_files_go_to_the_bin() {
    let mut f = fixture("free", 24);
    let ids = f.ids.clone();
    let (first, second, rest) = (&ids[..20], &ids[20..22], &ids[22..]);

    // no file has moved yet, and the question is closed, the photos are out of the grid and the selection moved on
    f.delete(first);
    assert_eq!(f.h.app.session.visible_cloned(), ids[20..]);
    assert_eq!(f.h.app.session.selected(), [ids[20]]);
    assert!(first.iter().all(|id| f.in_library(*id)) && f.files() == 24, "the library lets go of them when their files have gone");

    // the row counts the photos, and can stop the work
    f.gate.let_through(10);
    let row = |f: &Fixture| f.h.app.session.activity.list().into_iter().find(|t| t.kind == "deleteFiles");
    assert!(f.h.step_until(T, |h| h.app.session.activity.list().iter().any(|t| t.kind == "deleteFiles" && t.done > 0)));
    let shown = row(&f).unwrap();
    assert!(shown.cancellable && shown.done < shown.total && shown.total == 20, "{shown:?}");

    // other photos are worked on meanwhile, undo included, and deleted: that waits its turn
    let rating = |f: &Fixture| f.h.app.session.catalog.photo(rest[0]).unwrap().rating;
    f.run("photo.rate", json!({"ids": [rest[0].0], "rating": 4}));
    f.run("edit.undo", json!({}));
    assert_eq!(rating(&f), 0);
    f.run("edit.redo", json!({}));
    f.delete(second);
    assert_eq!(f.h.app.session.visible_cloned(), rest);

    f.gate.let_through(100);
    assert!(f.h.step_until(T, |h| !h.app.deletes.at_work()));
    assert!(ids[..22].iter().all(|id| !f.in_library(*id)) && rest.iter().all(|id| f.in_library(*id)));
    assert_eq!(f.files(), 2);
    assert_eq!(rating(&f), 4);
    f.run("edit.undo", json!({}));
    assert_eq!(rating(&f), 0, "the delete left the step before it alone");
    assert!(row(&f).is_none(), "the row goes with the work");
}

#[test]
fn stopping_a_delete_shows_the_photos_it_did_not_reach_again() {
    let mut f = fixture("stop", 24);
    let ids = f.ids.clone();
    f.delete(&ids);
    let row = f.h.app.session.activity.list().into_iter().find(|t| t.kind == "deleteFiles").unwrap();
    f.h.app.session.activity.cancel(row.id).unwrap();
    f.gate.let_through(100);
    assert!(f.h.step_until(T, |h| !h.app.deletes.at_work()));
    let shown = f.h.app.session.visible_cloned();
    assert!(!shown.is_empty() && shown.len() == f.files() && shown.iter().all(|id| f.in_library(*id)), "{} shown, {} files", shown.len(), f.files());
    assert!(f.h.app.ui.toast.as_ref().is_some_and(|t| t.0.contains(&shown.len().to_string())), "{:?}", f.h.app.ui.toast);
}

#[test]
fn quitting_waits_until_the_library_let_go_of_the_photos_whose_files_went() {
    let mut f = fixture("quit", 24);
    let ids = f.ids.clone();
    f.delete(&ids[..20]);
    f.delete(&ids[20..22]);
    f.h.app.run("app.quit", json!({})).unwrap();
    assert!(f.h.step_until(T, |h| h.app.widgets.iter().any(|(w, _)| w == "button:quitAnyway")));
    f.h.step();
    assert_eq!(f.h.request("ui.clickWidget", json!({"id": "button:quitAnyway"}), T)["ok"], true);
    assert!(f.h.step_until(T, |h| h.app.quit_waiting_for_trash.is_some()));
    assert!(!f.h.quit_requested());
    f.gate.let_through(100);
    assert!(f.h.step_until(T, Headless::quit_requested));
    let left = ids.iter().filter(|id| f.in_library(**id)).count();
    assert!(left == f.files() && left > 4, "stopped, and the library lists the files that are left: {left} photos, {} files", f.files());
}
