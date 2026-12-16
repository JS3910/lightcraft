//! Auto-Stack by Generation (`stack.autoGeneration`): the files one run of an image generator wrote become one
//! collapsed stack, the run's final image on top ([`lightcraft_catalog::Catalog::generation_stack_ops`]).
//!
//! Import reads which generation a file came from ([`lightcraft_meta::generation`]) and stacks what it brings in.
//! This command does the same for photos already in the library. A photo imported before generations were read has
//! none recorded, so its file is read first; like Reload from Disk the command is split so the app can do that on a
//! worker thread: [`plan`] lists the photos and the files to read (no file-system calls), [`super::reload::probe`]
//! reads them, and [`apply`] records what was found and stacks. The command itself (agents, CLI, MCP) does all three
//! at once.
//!
//! What the files say is LightCraft's own bookkeeping ([`Session::apply_system`]: no undo step, no sidecar write, as
//! for a focus point read later); the stacks are one undo step. A photo whose file says nothing is read again by the
//! next run that includes it.

use lightcraft_catalog::{Op, PhotoId, Source};
use serde_json::{Value, json};

use super::bool_or;
use super::reload::Item;
use crate::media::ProbeInfo;
use crate::{Result, Session};

/// The file types an image generator's parameters are read from.
const EXTENSIONS: [&str; 4] = ["jpg", "jpeg", "png", "webp"];

/// Whether a file is of a type an image generator writes its parameters into.
pub(super) fn holds_parameters(path: &str) -> bool {
    let ext = std::path::Path::new(path).extension().and_then(|e| e.to_str()).map(str::to_ascii_lowercase);
    ext.is_some_and(|e| EXTENSIONS.contains(&e.as_str()))
}

/// What a run works on.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Plan {
    /// The photos to stack: `ids`, else the selection when it is several photos, else the current view.
    pub pool: Vec<PhotoId>,
    /// Those of them whose file has to be read first: unstacked library photos with no generation recorded.
    pub read: Vec<Item>,
}

/// The photos `p` names and the files to read for them. No file-system calls.
pub fn plan(s: &mut Session, p: &Value) -> Result<Plan> {
    let explicit = p.get("ids").is_some_and(|v| !v.is_null());
    let pool = if explicit || s.selection.ids.len() > 1 { s.targets(p)? } else { s.visible_cloned() };
    let read = pool
        .iter()
        .filter_map(|id| s.catalog.photo(*id))
        .filter(|ph| ph.in_library() && ph.copy_of.is_none() && ph.meta.generation.is_none() && s.catalog.stack_of(ph.id).is_none())
        .filter_map(|ph| match &ph.source {
            Source::File { path } => holds_parameters(path).then(|| Item { id: ph.id, path: path.clone(), ticket: 0 }),
            Source::Demo { .. } => None,
        })
        .collect();
    Ok(Plan { pool, read })
}

/// What a run would do with what is recorded now: `{stacks, photos, unread}` (`unread`: the files it would read
/// first, which can add to both). Changes nothing.
pub fn preview(s: &mut Session, plan: &Plan) -> Value {
    // (ids are taken for the stacks it would make and never used: an id is only a number)
    let made = s.catalog.generation_stack_ops(&plan.pool);
    json!({"stacks": made.stacks, "photos": made.photos, "unread": plan.read.len()})
}

/// Record what the files read for `plan` say, then stack the plan's photos by generation as one undo step →
/// `{stacks, photos, read, unreadable}`. A photo removed, relinked or given a generation since it was listed keeps
/// what it has; a file that couldn't be read (`unreadable`) changes nothing.
pub fn apply(s: &mut Session, plan: Plan, results: Vec<std::result::Result<ProbeInfo, String>>) -> Result<Value> {
    let (mut found, mut unreadable) = (Vec::new(), 0usize);
    for (item, info) in plan.read.iter().zip(results) {
        let Ok(info) = info else {
            unreadable += 1;
            continue;
        };
        let Some(generation) = info.meta.generation else { continue };
        let Some(ph) = s.catalog.photo(item.id) else { continue };
        let same_file = matches!(&ph.source, Source::File { path } if *path == item.path);
        if same_file && ph.meta.generation.is_none() {
            let mut meta = ph.meta.clone();
            meta.generation = Some(generation);
            found.push(Op::SetMeta { id: item.id, meta: Box::new(meta) });
        }
    }
    if !found.is_empty() {
        s.apply_system(Op::Batch { ops: found })?;
        // which generation a file came from is never written to XMP: no sidecar is rewritten for it
        s.skip_auto_write = true;
    }
    let made = s.catalog.generation_stack_ops(&plan.pool);
    if !made.ops.is_empty() {
        s.commit("Auto-Stack by Generation", Op::Batch { ops: made.ops })?;
        super::organize::fix_active(s);
    }
    Ok(json!({"stacks": made.stacks, "photos": made.photos, "read": plan.read.len() - unreadable, "unreadable": unreadable}))
}

/// The command in place: [`plan`], read the files, [`apply`] (or [`preview`] with `preview: true`).
pub(super) fn run(s: &mut Session, p: &Value) -> Result<Value> {
    let plan = plan(s, p)?;
    if bool_or(p, "preview", false) {
        return Ok(preview(s, &plan));
    }
    let probe = super::reload::file_probe(s);
    let results = super::reload::probe(probe.as_ref(), &plan.read, &std::sync::atomic::AtomicBool::new(false), &|_| {});
    apply(s, plan, results)
}
