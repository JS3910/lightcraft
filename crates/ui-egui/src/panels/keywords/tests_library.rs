//! What the unit tests of the panel's files share: a small library, and its chips in short form.

use lightcraft_catalog::{Catalog, Op, Photo, PhotoId, Source};

use super::Chip;

pub(super) fn library(keywords: &[&[&str]]) -> (Catalog, Vec<PhotoId>) {
    let mut c = Catalog::new();
    let mut ids = Vec::new();
    for k in keywords {
        let id = c.alloc_photo_id();
        let mut p = Photo::new(id, Source::Demo { scene: 1 }, "a.jpg", "JPEG", 3, 2, "2026-01-01");
        p.meta.keywords = k.iter().map(|s| s.to_string()).collect();
        c.apply(Op::AddPhoto { photo: Box::new(p) }).unwrap();
        ids.push(id);
    }
    (c, ids)
}

pub(super) fn shown(chips: &[Chip]) -> Vec<(&str, usize, usize)> {
    chips.iter().map(|c| (c.path.as_str(), c.have, c.of)).collect()
}
