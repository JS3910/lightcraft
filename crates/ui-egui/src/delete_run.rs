//! Delete from Disk at work in the background (see `lightcraft_engine::recycle_bin`): once the question is answered it
//! closes, the photos leave the views and the selection moves on, and their files go to the system's bin on a worker
//! thread under a row in the activity stack, whose ✕ stops the work after the files in hand. The library lets the
//! photos go when their files have gone; a photo that stays (its file could not be moved, or the work was stopped) is
//! shown again.
//!
//! One delete is at work at a time: another one asked for meanwhile waits for it, its photos out of the views too.

use std::collections::VecDeque;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use lightcraft_catalog::PhotoId;
use lightcraft_engine::recycle_bin::{Plan, UNAVAILABLE};
use serde_json::{Value, json};

use crate::LightcraftApp;

/// The task's name (its row in the activity stack).
pub(crate) const LABEL: &str = "Deleting photos from disk";
/// What a panic on the worker thread is reported as.
const WHAT: &str = "delete photos from disk";
/// How long a process that ends without drawing another frame waits for the files in hand.
#[cfg(not(target_arch = "wasm32"))]
const EXIT_WAIT: std::time::Duration = std::time::Duration::from_secs(5);

/// The deletes from disk that were asked for and are not done.
#[derive(Default)]
pub struct Deletes {
    /// Stops the one at work.
    stop: Option<Arc<AtomicBool>>,
    waiting: VecDeque<Asked>,
}

struct Asked {
    command: &'static str,
    photos: Vec<PhotoId>,
    /// The library they are photos of (`Session::library_generation`).
    library: u64,
}

impl Deletes {
    /// Whether one is at work or waits to be.
    pub(crate) fn at_work(&self) -> bool {
        self.stop.is_some() || !self.waiting.is_empty()
    }
}

/// Delete `photos` from disk, as `command` does. The answer says how many were asked for: what became of them is said in a
/// notice when the work is done.
pub(crate) fn start(app: &mut LightcraftApp, command: &'static str, mut photos: Vec<PhotoId>) -> Result<Value, String> {
    if app.session.recycle_bin.is_none() {
        return Err(format!("{command}: {UNAVAILABLE}"));
    }
    // (those of a delete still at work are on their way already)
    photos.retain(|id| !app.session.is_leaving(*id));
    app.session.execute_fn(command, |s| s.hide_for_delete(&photos).map(|()| Value::Null)).map_err(|e| e.to_string())?;
    let answer = json!({"pending": true, "photos": photos.len()});
    app.deletes.waiting.push_back(Asked { command, photos, library: app.session.library_generation() });
    start_next(app)?;
    Ok(answer)
}

/// Start the delete that waited longest, unless files are on their way already ([`poll`] asks again).
fn start_next(app: &mut LightcraftApp) -> Result<(), String> {
    if app.deletes.stop.is_some() || app.session.trash_busy() || app.quit_waiting_for_trash.is_some() {
        return Ok(());
    }
    let Some(Asked { command, photos, library }) = app.deletes.waiting.pop_front() else { return Ok(()) };
    if library != app.session.library_generation() {
        return Ok(());
    }
    let started = Plan::new(&app.session, command, &photos).map_err(|e| e.to_string()).and_then(|plan| run(app, command, photos.clone(), plan));
    if started.is_err() {
        app.deletes.stop = None;
        app.session.show_after_delete(&photos);
    }
    started
}

fn run(app: &mut LightcraftApp, command: &'static str, photos: Vec<PhotoId>, plan: Plan) -> Result<(), String> {
    let stop = Arc::new(AtomicBool::new(false));
    app.deletes.stop = Some(stop.clone());
    let library = app.session.library_generation();
    crate::tasks::spawn_tracked(
        app,
        LABEL,
        "deleteFiles",
        stop.clone(),
        move |task| {
            // (a panic must not leave the photos out of the views)
            lightcraft_engine::guard::catch(WHAT, || plan.work(&stop, &|done, total| task.progress(done as u64, total as u64)))
        },
        move |app, ctx, work| {
            app.deletes.stop = None;
            let mut said = String::new();
            let finished = work.and_then(|work| {
                let finish = |s: &mut lightcraft_engine::Session| {
                    said = crate::menus::deleted_text(&s.finish_delete(command, work)?);
                    Ok(Value::Null)
                };
                app.session.execute_fn(command, finish).map_err(|e| e.to_string())
            });
            if library == app.session.library_generation() {
                app.session.show_after_delete(&photos);
            }
            match finished {
                Ok(_) => app.toast(ctx, said),
                Err(e) => app.toast_error(ctx, e),
            }
        },
    )
}

/// Start what waits, once nothing is in its way (called every frame).
pub(crate) fn poll(app: &mut LightcraftApp, ctx: &egui::Context) {
    if let Err(e) = start_next(app) {
        app.toast_error(ctx, e);
    }
}

/// The app is about to quit: stop after the files in hand, and drop what waits (its photos stay, with their files).
pub(crate) fn stop_for_quit(app: &mut LightcraftApp) {
    if let Some(stop) = &app.deletes.stop {
        stop.store(true, Ordering::Relaxed);
    }
    for asked in std::mem::take(&mut app.deletes.waiting) {
        if asked.library == app.session.library_generation() {
            app.session.show_after_delete(&asked.photos);
        }
    }
}

/// No more frames will be drawn: give the files in hand time to go, so the library lets go of the photos whose files went.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn settle_at_exit(app: &mut LightcraftApp) {
    if !app.deletes.at_work() {
        return;
    }
    stop_for_quit(app);
    let ctx = app.tasks.repaint.clone().unwrap_or_default();
    if !crate::tasks::wait_for(app, &ctx, LABEL, EXIT_WAIT) {
        log::warn!("quit: photos whose files just went to the bin are still in the library");
    }
}
