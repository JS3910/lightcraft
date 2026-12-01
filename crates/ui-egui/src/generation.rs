//! Auto-Stack by Generation in the app: the files of photos imported before generations were read are read on a
//! worker thread, with a row in the activity stack that counts them and can stop. What they say is applied back here
//! through the session's command wrapper (one undo step for the stacks, saved), unless another library was opened
//! meanwhile, and a toast says what was stacked. Agents get the same in place with `wait: true`; a preview reads
//! nothing and is answered by the engine at once.

use std::sync::Arc;
use std::sync::atomic::AtomicBool;

use lightcraft_engine::EngineError;
use lightcraft_engine::cmd::{generation, reload};
use serde_json::{Value, json};

use crate::LightcraftApp;

/// The activity stack's label while the files are read (the menu item's name, already translated).
pub const LABEL: &str = "Auto-Stack by Generation";
const COMMAND: &str = "stack.autoGeneration";

/// `stack.autoGeneration` from the app: read the files it needs in the background, then stack →
/// `{background: true, count}` (`count`: the files to read). `None` hands the command to the engine: with
/// `wait: true` or `preview: true`.
pub fn command(app: &mut LightcraftApp, p: &Value) -> Option<Result<Value, String>> {
    let flag = |name: &str| p.get(name).and_then(Value::as_bool) == Some(true);
    if flag("wait") || flag("preview") {
        return None;
    }
    let plan = match generation::plan(&mut app.session, p) {
        Ok(plan) => plan,
        // named as `Session::execute` names a shared parameter check's refusal
        Err(EngineError::BadParams { cmd, msg }) if cmd.is_empty() => {
            return Some(Err(EngineError::BadParams { cmd: COMMAND.into(), msg }.to_string()));
        }
        Err(e) => return Some(Err(e.to_string())),
    };
    let count = plan.read.len();
    let library = app.session.library_generation();
    let probe = reload::file_probe(&app.session);
    let cancel = Arc::new(AtomicBool::new(false));
    let flag = cancel.clone();
    let work = move |task: lightcraft_engine::activity::TaskHandle| {
        let total = plan.read.len() as u64;
        task.progress(0, total);
        let results = reload::probe(probe.as_ref(), &plan.read, &flag, &|done| task.progress(done as u64, total));
        (plan, results)
    };
    let done = move |app: &mut LightcraftApp, ctx: &egui::Context, (plan, results)| {
        if app.session.library_generation() != library {
            return;
        }
        match app.session.execute_fn(COMMAND, |s| generation::apply(s, plan, results)) {
            Ok(made) => app.toast(ctx, summary(&made)),
            Err(e) => app.toast_error(ctx, e.to_string()),
        }
    };
    if let Err(e) = crate::tasks::spawn_tracked(app, LABEL, "generation", cancel, work, done) {
        return Some(Err(e));
    }
    Some(Ok(json!({"background": true, "count": count})))
}

/// What a run did, for its toast: the photos stacked and the stacks they went into, and the files that could not be
/// read (their photos were left as they were).
fn summary(made: &Value) -> String {
    let count = |name: &str| made.get(name).and_then(Value::as_u64).unwrap_or(0);
    let (stacks, photos, unreadable) = (count("stacks"), count("photos"), count("unreadable"));
    let stacked = match (stacks, photos) {
        (0, _) => crate::i18n::tr("No generations to stack").to_string(),
        (1, 1) => crate::i18n::tr("Stacked 1 photo with its generation").to_string(),
        (1, n) => crate::i18n::tr_format!("Stacked {n} photos into 1 stack", n = n),
        (k, n) => crate::i18n::tr_format!("Stacked {n} photos into {k} stacks", n = n, k = k),
    };
    match unreadable {
        0 => stacked,
        1 => format!("{stacked}. {}", crate::i18n::tr("1 file could not be read")),
        n => format!("{stacked}. {}", crate::i18n::tr_format!("{n} files could not be read", n = n)),
    }
}
