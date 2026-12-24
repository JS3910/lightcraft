//! How clear the faces are (`docs/faces.md`, *The worst boxes last*): `faces.quality` reports it, and the part of `faces.pump` that
//! measures the faces embedded before there was a quality.

use serde_json::{Value, json};

use super::{CommandSpec, bad, cmd};
use crate::{Result, Session};

#[cfg(not(target_arch = "wasm32"))]
pub(super) use imp::{feed_backfill, list_backfill};

#[cfg(not(target_arch = "wasm32"))]
mod imp {
    use std::collections::HashSet;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};

    use lightcraft_catalog::{Photo, PhotoId};
    use lightcraft_develop::DevelopSettings;
    use lightcraft_faces::runtime::Embedder;
    use lightcraft_geom::Rect;
    use lightcraft_meta::RegionKind;
    use serde_json::{Value, json};

    use super::super::face_detect::detector;
    use crate::Session;
    use crate::activity::Cancel;
    use crate::faces_quality::CUT;
    use crate::faces_worker::{EDGE, Prepared, queued_behind};

    /// The photo's faces that are embedded and were not measured.
    fn unmeasured(s: &Session, photo: &Photo) -> Vec<Rect> {
        let faces = photo.meta.regions.iter().filter(|r| r.kind == RegionKind::Face).map(|r| r.rect);
        faces.filter(|r| s.faces.quality.needs(photo.id.0, r) && s.faces.index.get(photo.id.0, r).is_some()).collect()
    }

    /// List the photos with faces to measure, once the scan has nothing left to do and faces were embedded since the last look (or
    /// the grid shows other photos, which go first). Nothing without the detector, and nothing once it was cancelled.
    pub fn list_backfill(s: &mut Session) {
        if s.faces.backfill.task.as_ref().is_some_and(|(_, cancel)| cancel.load(Ordering::Relaxed)) {
            s.faces.backfill.stopped = true;
            s.faces.backfill.clear();
        }
        if s.faces.backfill.stopped || !s.faces.queue.is_empty() || !s.faces.in_flight.is_empty() {
            return;
        }
        let now = (s.faces.index.generation, s.view_question());
        match &s.faces.backfill.made_for {
            Some(then) if *then == now => return,
            Some(then) if then.0 == now.0 && s.faces.backfill.queue.is_empty() => return,
            _ => {}
        }
        if detector(s).is_err() {
            return;
        }
        let view: HashSet<PhotoId> = s.people_view_photos().into_iter().collect();
        let busy = &s.faces.backfill.in_flight;
        let mut queue: Vec<PhotoId> =
            s.catalog.photos().filter(|p| p.in_library() && !busy.contains(&p.id) && !unmeasured(s, p).is_empty()).map(|p| p.id).collect();
        // (taken from the end)
        queue.sort_by_key(|id| std::cmp::Reverse((!view.contains(id), id.0)));
        s.faces.backfill.queue = queue;
        s.faces.backfill.made_for = Some(now);
    }

    fn prepare(s: &mut Session, id: PhotoId) -> Option<Prepared> {
        let photo = s.catalog.photo(id).filter(|p| p.in_library())?.clone();
        let measure = unmeasured(s, &photo);
        if measure.is_empty() {
            return None;
        }
        let detector = detector(s).ok()?;
        let job = s.preview_job(id, EDGE, EDGE, false, &DevelopSettings::default())?;
        Some(Prepared {
            tag: s.faces.index.tag.clone(),
            epoch: s.faces.epoch,
            id,
            content: crate::media::content_key(&photo),
            job,
            preview: s.scan_preview_of(&photo),
            todo: Vec::new(),
            measure,
            detect: false,
            detector: Some(detector),
        })
    }

    /// Hand the worker photos to measure, `target` of which may run at once, and keep the row in the activity stack. Only while the
    /// scan and the building of previews have nothing to do: they are waited for. The reserve is small, since a new face waits for
    /// what is in it.
    pub fn feed_backfill(s: &mut Session, embedder: &Arc<Embedder>, target: usize) {
        let others = !s.faces.queue.is_empty() || !s.faces.in_flight.is_empty() || s.activity.any_of(&["previews"]);
        while !others && target > 0 && s.faces.backfill.in_flight.len() < target + queued_behind(target) {
            let Some(id) = s.faces.backfill.queue.pop() else { break };
            let Some(job) = prepare(s, id) else { continue };
            if s.faces.worker.as_ref().is_some_and(|w| w.submit(embedder.clone(), job)) {
                s.faces.backfill.in_flight.insert(id);
            } else {
                break;
            }
        }
        let pending = s.faces.backfill.pending() as u64;
        let b = &mut s.faces.backfill;
        if pending == 0 {
            (b.task, b.peak) = (None, 0);
            return;
        }
        b.peak = b.peak.max(pending);
        let (row, _) = b.task.get_or_insert_with(|| {
            let cancel = Arc::new(AtomicBool::new(false));
            (s.activity.start("faceQuality", "Checking how clear the faces are", Cancel::Flag(cancel.clone())), cancel)
        });
        row.progress(b.peak - pending, b.peak);
    }

    pub fn restart(s: &mut Session) {
        s.faces.backfill.stopped = false;
        s.faces.backfill.made_for = None;
    }

    /// What is known of the face `rect` of photo `id`.
    pub fn of_face(s: &Session, id: PhotoId, index: usize, rect: &Rect) -> Value {
        let (quality, m) = (s.faces.quality.get(id.0, rect), s.faces.quality.measured(id.0, rect));
        json!({"index": index, "quality": quality, "look": m.map(|m| m.look), "length": m.map(|m| m.length), "last": quality.is_some_and(|q| q < CUT)})
    }

    pub fn totals(s: &Session) -> Value {
        json!({"cut": CUT, "measured": s.faces.quality.len(), "pendingPhotos": s.faces.backfill.pending(), "stopped": s.faces.backfill.stopped})
    }
}

#[cfg(target_arch = "wasm32")]
mod imp {
    use serde_json::{Value, json};

    use crate::Session;

    pub fn restart(_: &mut Session) {}

    pub fn of_face(_: &Session, _: lightcraft_catalog::PhotoId, index: usize, _: &lightcraft_geom::Rect) -> Value {
        json!({"index": index, "quality": null, "look": null, "length": null, "last": false})
    }

    pub fn totals(_: &Session) -> Value {
        json!({"cut": null, "measured": 0, "pendingPhotos": 0, "stopped": false})
    }
}

/// `faces.quality {id?, index?, restart?}`: how clear the faces of a photo are (or one of them), and how far measuring them is.
fn quality(s: &mut Session, p: &Value) -> Result<Value> {
    const C: &str = "faces.quality";
    let index = match p.get("index") {
        None | Some(Value::Null) => None,
        Some(v) => Some(v.as_u64().and_then(|i| usize::try_from(i).ok()).ok_or_else(|| bad(C, "invalid `index`"))?),
    };
    let restart = match p.get("restart") {
        None | Some(Value::Null) => false,
        Some(v) => v.as_bool().ok_or_else(|| bad(C, "`restart` must be true or false"))?,
    };
    let id = super::photo_id(p, C)?.or_else(|| index.and_then(|_| s.active()));
    if index.is_some() && id.is_none() {
        return Err(bad(C, "no photo"));
    }
    let faces = match id {
        None => None,
        Some(id) => {
            let photo = s.catalog.photo(id).ok_or_else(|| bad(C, "no such photo"))?;
            let faces: Vec<Value> = photo
                .meta
                .regions
                .iter()
                .enumerate()
                .filter(|(i, r)| r.kind == lightcraft_meta::RegionKind::Face && index.is_none_or(|n| n == *i))
                .map(|(i, r)| imp::of_face(s, id, i, &r.rect))
                .collect();
            if index.is_some() && faces.is_empty() {
                return Err(bad(C, "no such face"));
            }
            Some(json!({"photo": id.0, "faces": faces}))
        }
    };
    if restart {
        imp::restart(s);
    }
    let mut out = imp::totals(s);
    if let Some(faces) = faces {
        out["photo"] = faces["photo"].clone();
        out["faces"] = faces["faces"].clone();
    }
    Ok(out)
}

pub fn specs() -> Vec<CommandSpec> {
    vec![cmd!(
        query "faces.quality",
        "Face Quality",
        [],
        None,
        "{id?, index?, restart?: false} → {cut, measured, pendingPhotos, stopped, photo?, faces?: [{index, quality, look, length, last}]} — how clear the faces of a photo are, or the one face `index` (of the active photo without an `id`); without either only how far measuring is. `quality` is `look` plus up to 0.3 for `length`: `look` (0 to 1) is how sure the detector is of the box shown alone at twice its size (a cut-out it is not sure of is also shown turned by quarters, and the best look counts), `length` is how long the recognition model's output for the face was before it was scaled (15 and more count in full; with another model than SFace every face counts in full, since only SFace's lengths are known to tell clear faces from others). A face under `cut` is `last`: `faces.unnamed` lists it after all clearer faces (a stack goes by its most typical face). All four are null, and `last` false, for a face that was not measured: it keeps its place in the list. New faces are measured by the scan; the ones scanned before that get it from `faces.pump` when the scan has nothing else to do (a `faceQuality` row in `activity.list`, `pendingPhotos` here), which needs the face detector to be installed. Cancelling the row stops it until the next launch (`stopped`); `restart: true` goes on now",
        super::always,
        quality
    )]
}
