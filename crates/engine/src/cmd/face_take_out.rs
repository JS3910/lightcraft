//! `faces.takeOut`: take faces out of a suggested person ([`Region::taken_out`]). They go back to the Unnamed faces and are
//! gathered with nobody again, until they are named. The mark is in the catalog only.

use std::collections::{BTreeMap, BTreeSet};

use lightcraft_catalog::{Op, PhotoId};
use lightcraft_meta::{Region, RegionKind};
use serde_json::{Value, json};

use super::face_reject::face_targets;
use super::{CommandSpec, bad, cmd};
use crate::{Result, Session};

const C: &str = "faces.takeOut";

fn take_out(s: &mut Session, p: &Value) -> Result<Value> {
    let mut by_photo: BTreeMap<u64, BTreeSet<usize>> = BTreeMap::new();
    for (photo, index) in face_targets(p, C)? {
        by_photo.entry(photo).or_default().insert(index);
    }
    let (mut ops, mut found, mut taken) = (Vec::new(), false, 0usize);
    for (photo, indexes) in by_photo {
        let id = PhotoId(photo);
        let Some(ph) = s.catalog.photo(id) else { continue };
        let mut meta = ph.meta.clone();
        let before = taken;
        for i in indexes {
            let unnamed = |r: &&mut Region| r.kind == RegionKind::Face && r.person.is_none();
            let Some(region) = meta.regions.get_mut(i).filter(unnamed) else { continue };
            found = true;
            taken += usize::from(!region.taken_out);
            region.taken_out = true;
        }
        if taken > before {
            ops.push(Op::SetMeta { id, meta: Box::new(meta) });
        }
    }
    if !found {
        return Err(bad(C, "none of those are unnamed faces"));
    }
    let photos = ops.len();
    if !ops.is_empty() {
        s.prepare_people_save(&ops)?;
        s.commit(if taken == 1 { "Take Face Out" } else { "Take Faces Out" }, Op::Batch { ops })?;
        // (nothing a sidecar holds changed)
        s.skip_auto_write = true;
    }
    Ok(json!({"takenOut": taken, "photos": photos}))
}

pub fn specs() -> Vec<CommandSpec> {
    vec![cmd!(
        "faces.takeOut",
        "Take Faces out of a Suggested Person",
        [],
        None,
        "{faces: [{photo, index}]} → {takenOut, photos} — say these unnamed faces do not belong in the suggested person they were gathered in (`faces.suggestedPeople`), as one undoable step. They go back to `faces.unnamed`, where they can still be stacked, get a suggested name and be named, and they join no suggested person again, however often the groups are made. The mark is kept on each face in the catalog only (never in a sidecar or a file) and survives reading the photo's file again; naming the face clears it. `takenOut` counts the faces that were not taken out before; missing entries, named faces and other regions are skipped, and the call is refused when nothing is left",
        super::always,
        take_out
    )]
}
