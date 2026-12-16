//! Add Generation Keywords (`photo.addGenerationKeywords`): what an image generator made the library's photos with, read
//! from their files ([`lightcraft_meta::recipe`]): the model, refiner, LoRAs and embeddings become keywords, and the
//! LoRAs' strengths and the settings are kept with the photo ([`lightcraft_catalog::Meta::recipe`]).
//!
//! Import does this for the files it brings in. This command does it for photos imported before that, split like Reload
//! from Disk so the app can read the files on a worker thread: [`plan`] lists them (no file-system calls), [`read`] reads
//! them, and [`apply`] records what was found. The command itself (agents, CLI, MCP) does all three at once.
//!
//! It is no undo step: it can be every photo of the library, and deleting the keyword (`LORA`, `Model`…) takes the
//! keywords off again. No sidecar is written for it, and the image files are not changed.

use std::io::Read as _;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;

use lightcraft_catalog::{Op, RecipeTagger, Source};
use serde_json::{Value, json};

use super::reload::Item;
use super::{CommandSpec, cmd};
use crate::media::{FileProbe, ProbeInfo};
use crate::{Result, Session};

/// How much of a file is read first. Generators write their parameters ahead of the picture, so this is nearly always
/// enough; a file that shows none there is read whole.
const HEAD: u64 = 256 << 10;

/// The photos to read: `ids` (read again when they were before), else every library photo not read yet or whose file
/// said nothing. No file-system calls.
pub fn plan(s: &mut Session, p: &Value) -> Result<Vec<Item>> {
    let item = |ph: &lightcraft_catalog::Photo| match &ph.source {
        Source::File { path } if ph.in_library() && super::generation::holds_parameters(path) => {
            Some(Item { id: ph.id, path: path.clone(), ticket: 0 })
        }
        _ => None,
    };
    if p.get("ids").is_some_and(|v| !v.is_null()) {
        let ids = s.targets(p)?;
        return Ok(ids.iter().filter_map(|id| s.catalog.photo(*id)).filter_map(|ph| item(ph)).collect());
    }
    Ok(s.catalog.photos().filter(|ph| ph.meta.recipe.is_none()).filter_map(|ph| item(ph)).collect())
}

/// Read the listed files, several at once (see [`super::reload::probe`] for `cancel` and `progress`).
pub fn read(items: &[Item], cancel: &AtomicBool, progress: &dyn Fn(usize)) -> Vec<std::result::Result<ProbeInfo, String>> {
    let probe: FileProbe = Arc::new(|path: &str| {
        let recipe = read_file(path).map_err(|e| format!("{path}: {e}"))?;
        let mut info = ProbeInfo::default();
        info.meta.recipe = recipe.map(Box::new);
        Ok(info)
    });
    super::reload::probe(Some(&probe), items, cancel, progress)
}

fn read_file(path: &str) -> std::io::Result<Option<lightcraft_meta::Recipe>> {
    let mut file = std::fs::File::open(path)?;
    let mut bytes = Vec::new();
    (&mut file).take(HEAD).read_to_end(&mut bytes)?;
    if let Some(r) = lightcraft_meta::recipe(&bytes) {
        return Ok(Some(r));
    }
    file.read_to_end(&mut bytes)?;
    Ok(lightcraft_meta::recipe(&bytes))
}

/// Record what the files said → `{tagged, none, unreadable}`: photos given their recipe and its keywords, files without
/// a generator's parameters, and files that couldn't be read (or weren't reached), which change nothing. A photo
/// removed or relinked since it was listed keeps what it has.
pub fn apply(s: &mut Session, items: &[Item], results: Vec<std::result::Result<ProbeInfo, String>>) -> Result<Value> {
    let (mut tagged, mut none, mut unreadable) = (0usize, 0usize, 0usize);
    let mut tagger = RecipeTagger::new(&s.catalog);
    let mut changes = Vec::new();
    for (item, info) in items.iter().zip(results) {
        let Ok(info) = info else {
            unreadable += 1;
            continue;
        };
        let Some(recipe) = info.meta.recipe else {
            none += 1;
            continue;
        };
        let Some(ph) = s.catalog.photo(item.id) else { continue };
        if !matches!(&ph.source, Source::File { path } if *path == item.path) {
            continue;
        }
        let mut meta = ph.meta.clone();
        meta.recipe = Some(recipe);
        tagger.tag(&mut meta);
        tagged += 1;
        if meta != ph.meta {
            changes.push(Op::SetMeta { id: item.id, meta: Box::new(meta) });
        }
    }
    let mut ops = tagger.listing_ops();
    ops.append(&mut changes);
    if !ops.is_empty() {
        s.apply_system(Op::Batch { ops })?;
        s.skip_auto_write = true;
    }
    Ok(json!({"tagged": tagged, "none": none, "unreadable": unreadable}))
}

fn run(s: &mut Session, p: &Value) -> Result<Value> {
    let items = plan(s, p)?;
    let results = read(&items, &AtomicBool::new(false), &|_| {});
    apply(s, &items, results)
}

pub fn specs() -> Vec<CommandSpec> {
    vec![cmd!(
        "photo.addGenerationKeywords",
        "Add Generation Keywords",
        ["Photo", "Metadata"],
        None,
        "{ids? (default: every library photo not read yet)} → {tagged, none, unreadable} — read what an image generator (SwarmUI, Automatic1111, Forge, SD.Next) made the photos with from their files: keywords `Model|…`, `Refiner|…` (when it is another model), `LORA|…`, `Embedding|…` and `Negative embedding|…`, new ones left out of export; each LoRA's strength and the seed, steps, CFG, sampler and scheduler go to the photo's `meta.recipe`, shown in the Info panel (strengths: `library.filter {lora}`, the `lora` rule, `library.sort loraStrength`). A LoRA at strength 0 is left out. Import does this by itself. No undo step (delete the keyword to take its keywords off), no sidecar write; the image files are not changed",
        super::always,
        run
    )]
}
