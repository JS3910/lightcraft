//! Add Generation Keywords in the app: the files are read on a worker thread, with a row in the activity stack that
//! counts them and can stop (what was read until then is kept). What they say is applied back here, unless another
//! library was opened meanwhile, and a toast says how many photos were tagged. Agents get the same in place with
//! `wait: true`.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use lightcraft_engine::EngineError;
use lightcraft_engine::cmd::recipe;
use serde_json::{Value, json};

use crate::LightcraftApp;

const LABEL: &str = "Add Generation Keywords";
const COMMAND: &str = "photo.addGenerationKeywords";

/// Whether the view is of one LoRA, so that it can be sorted by its strength.
pub(crate) fn sortable(app: &LightcraftApp) -> bool {
    app.session.view_rules().sorts_by_lora(&app.session.catalog)
}

/// `photo.addGenerationKeywords` from the app → `{background: true, count}` (`count`: the files to read). `None` hands
/// the command to the engine (`wait: true`).
pub fn command(app: &mut LightcraftApp, p: &Value) -> Option<Result<Value, String>> {
    if p.get("wait").and_then(Value::as_bool) == Some(true) {
        return None;
    }
    let items = match recipe::plan(&mut app.session, p) {
        Ok(items) => items,
        // named as `Session::execute` names a shared parameter check's refusal
        Err(EngineError::BadParams { cmd, msg }) if cmd.is_empty() => {
            return Some(Err(EngineError::BadParams { cmd: COMMAND.into(), msg }.to_string()));
        }
        Err(e) => return Some(Err(e.to_string())),
    };
    let count = items.len();
    let library = app.session.library_generation();
    let cancel = Arc::new(AtomicBool::new(false));
    let flag = cancel.clone();
    let work = move |task: lightcraft_engine::activity::TaskHandle| {
        let total = items.len() as u64;
        task.progress(0, total);
        let results = recipe::read(&items, &flag, &|done| task.progress(done as u64, total));
        (items, results, flag.load(Ordering::Relaxed))
    };
    let done = move |app: &mut LightcraftApp, ctx: &egui::Context, (items, results, stopped): (Vec<_>, Vec<_>, bool)| {
        if app.session.library_generation() != library {
            return;
        }
        match app.session.execute_fn(COMMAND, |s| recipe::apply(s, &items, results)) {
            Ok(made) => app.toast(ctx, summary(&made, stopped)),
            Err(e) => app.toast_error(ctx, e.to_string()),
        }
    };
    if let Err(e) = crate::tasks::spawn_tracked(app, LABEL, "recipe", cancel, work, done) {
        return Some(Err(e));
    }
    Some(Ok(json!({"background": true, "count": count})))
}

/// What a run did, for its toast. Stopped, the files not reached are not called unreadable.
fn summary(made: &Value, stopped: bool) -> String {
    let count = |name: &str| made.get(name).and_then(Value::as_u64).unwrap_or(0);
    let tagged = match count("tagged") {
        0 => crate::i18n::tr("No photos to tag").to_string(),
        1 => crate::i18n::tr("Tagged 1 photo").to_string(),
        n => crate::i18n::tr_format!("Tagged {n} photos", n = n),
    };
    match count("unreadable") {
        0 => tagged,
        _ if stopped => format!("{tagged}. {}", crate::i18n::tr("Stopped before the rest")),
        1 => format!("{tagged}. {}", crate::i18n::tr("1 file could not be read")),
        n => format!("{tagged}. {}", crate::i18n::tr_format!("{n} files could not be read", n = n)),
    }
}
