//! Recorded steps, rewritten for a library that some photos have left for good.
//!
//! An undo step holds the ops that lead from one state of the library to the one before it. When photos leave with no way
//! back (their files were deleted), those ops name photos that are gone, and would fail. [`Without`] turns each step into
//! the one between the same two states had the photos never been in the library: what it does to other photos stays, and a
//! step that is about nothing else has nothing left.
//!
//! Albums and stacks are why this follows the states instead of only dropping names. A stack with one photo left does
//! not exist, so a step that changed its photos has to make it, take it away or do nothing; and a step that only took a
//! gone photo out of an album no longer changes anything.

use std::collections::{HashMap, HashSet};

use crate::{Album, AlbumId, Catalog, Op, PhotoId, Stack, StackId};

/// What an album says about photos.
#[derive(Clone, Debug, Default, PartialEq)]
struct Holds {
    photos: Vec<PhotoId>,
    order: Vec<PhotoId>,
    cover: Option<PhotoId>,
}

impl Holds {
    fn of(album: &Album) -> Holds {
        Holds { photos: album.photos.clone(), order: album.photo_order.clone(), cover: album.cover }
    }
}

/// Follows recorded steps from the library as it was before the photos left, one step after the other.
#[derive(Clone)]
pub struct Without<'a> {
    gone: &'a HashSet<PhotoId>,
    /// Where the steps rewritten so far lead, with the gone photos still in it.
    albums: HashMap<AlbumId, Holds>,
    stacks: HashMap<StackId, Stack>,
}

impl Catalog {
    /// For rewriting steps that start from this library, which still has the photos `gone`.
    pub fn without<'a>(&self, gone: &'a HashSet<PhotoId>) -> Without<'a> {
        Without {
            gone,
            albums: self.albums.values().map(|a| (a.id, Holds::of(a))).collect(),
            stacks: self.stacks.values().map(|s| (s.id, s.clone())).collect(),
        }
    }
}

impl Without<'_> {
    /// `op` without the gone photos; `None` when nothing is left of it. An op that has nothing to do with them comes back
    /// as it is. The ops must come in the order they would be applied in.
    pub fn rewrite(&mut self, op: Op) -> Option<Op> {
        match op {
            Op::Batch { ops } => {
                let ops: Vec<Op> = ops.into_iter().filter_map(|op| self.rewrite(op)).collect();
                (!ops.is_empty()).then_some(Op::Batch { ops })
            }
            Op::AddAlbum { album } => {
                self.albums.insert(album.id, Holds::of(&album));
                Some(Op::AddAlbum {
                    album: Album {
                        photos: self.left(&album.photos),
                        photo_order: self.left(&album.photo_order),
                        cover: album.cover.filter(|id| !self.gone.contains(id)),
                        ..album
                    },
                })
            }
            Op::RemoveAlbum { id } => {
                self.albums.remove(&id);
                Some(Op::RemoveAlbum { id })
            }
            Op::SetAlbumPhotos { id, photos } => {
                let now = self.albums.entry(id).or_default();
                let before = std::mem::replace(&mut now.photos, photos.clone());
                // (as the catalog does: a photo taken out leaves the custom order)
                let members: HashSet<PhotoId> = photos.iter().copied().collect();
                now.order.retain(|id| members.contains(id));
                self.list(&before, photos).map(|photos| Op::SetAlbumPhotos { id, photos })
            }
            Op::SetAlbumPhotoOrder { id, order } => {
                let now = self.albums.entry(id).or_default();
                let before = std::mem::replace(&mut now.order, order.clone());
                self.list(&before, order).map(|order| Op::SetAlbumPhotoOrder { id, order })
            }
            Op::SetAlbumCover { id, cover } => {
                // (a cover that is gone is as good as none)
                let before = std::mem::replace(&mut self.albums.entry(id).or_default().cover, cover);
                let list = self.list(before.as_slice(), cover.into_iter().collect())?;
                Some(Op::SetAlbumCover { id, cover: list.first().copied() })
            }
            Op::AddStack { stack } => self.stack(stack.id, Some(stack)),
            Op::RemoveStack { id } => self.stack(id, None),
            Op::SetStack { id, photos, collapsed } => self.stack(id, Some(Stack { id, photos, collapsed })),
            // (the others are about one photo, or about none)
            op => {
                let mut about_gone = false;
                op.photo_ids(&mut |id| about_gone |= self.gone.contains(&id));
                (!about_gone).then_some(op)
            }
        }
    }

    fn names_gone(&self, photos: &[PhotoId]) -> bool {
        photos.iter().any(|id| self.gone.contains(id))
    }

    fn left(&self, photos: &[PhotoId]) -> Vec<PhotoId> {
        photos.iter().copied().filter(|id| !self.gone.contains(id)).collect()
    }

    /// The list an op that changes `before` to `after` sets; `None` when only gone photos made the difference.
    fn list(&self, before: &[PhotoId], after: Vec<PhotoId>) -> Option<Vec<PhotoId>> {
        if !self.names_gone(before) && !self.names_gone(&after) {
            return Some(after);
        }
        let left = self.left(&after);
        (left != self.left(before)).then_some(left)
    }

    /// The op that makes stack `id` what is left of `after` (`None`: no such stack) from what is left of it now.
    fn stack(&mut self, id: StackId, after: Option<Stack>) -> Option<Op> {
        let before = match &after {
            Some(stack) => self.stacks.insert(id, stack.clone()),
            None => self.stacks.remove(&id),
        };
        // (one photo is no stack: the last but one that goes takes it along)
        let left = |s: Stack| Some(Stack { photos: self.left(&s.photos), ..s }).filter(|s| s.photos.len() > 1);
        match (before.and_then(left), after.and_then(left)) {
            (None, None) => None,
            (None, Some(stack)) => Some(Op::AddStack { stack }),
            (Some(_), None) => Some(Op::RemoveStack { id }),
            (Some(before), Some(after)) => (before != after).then_some(Op::SetStack { id, photos: after.photos, collapsed: after.collapsed }),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Filter, Photo, Sort, Source};

    /// What an undo history is to the engine: the inverses, newest last.
    struct History {
        c: Catalog,
        undo: Vec<Op>,
    }

    impl History {
        fn step(&mut self, op: Op) {
            let inverse = self.c.apply(op).unwrap();
            self.undo.push(inverse);
        }
    }

    /// The library, as far as a step that was about other photos has to bring it back.
    fn state(c: &Catalog) -> (Vec<(PhotoId, u8)>, Vec<Holds>, Vec<Stack>) {
        let photos = c.query(&Filter::default(), &Sort::default()).into_iter().map(|id| (id, c.photo(id).unwrap().rating)).collect();
        let cover = |a: &Album| a.cover.filter(|id| c.photo(*id).is_some());
        let albums = c.albums.values().map(|a| Holds { cover: cover(a), ..Holds::of(a) }).collect();
        (photos, albums, c.stacks.values().cloned().collect())
    }

    /// The same steps made with and without photos 1 and 2 in the library, then undone after the two were deleted from the
    /// first: both histories pass through the same states, and steps about the two alone are no longer there.
    #[test]
    fn steps_lead_where_they_would_have_had_the_photos_never_been_there() {
        let ids: Vec<PhotoId> = (1..=5).map(PhotoId).collect();
        let gone: HashSet<PhotoId> = ids[..2].iter().copied().collect();
        let (album, stack, other) = (AlbumId(1), StackId(1), StackId(2));
        let pick = |of: &[usize]| of.iter().map(|i| PhotoId(*i as u64)).collect::<Vec<_>>();
        let library = || {
            let mut c = Catalog::new();
            for id in &ids {
                let source = Source::File { path: format!("/p/{}.jpg", id.0) };
                c.apply(Op::AddPhoto { photo: Box::new(Photo::new(*id, source, "p.jpg", "JPEG", 4, 3, "2026-01-01")) }).unwrap();
            }
            c
        };
        let rate = |of: &[usize], rating| Op::Batch { ops: pick(of).into_iter().map(|id| Op::SetRating { id, rating }).collect() };
        let steps = [
            rate(&[1, 3], 2),
            rate(&[1, 2], 4),
            Op::AddAlbum { album: Album { photos: pick(&[1, 3, 4]), ..Album::new(album, "A") } },
            Op::SetAlbumPhotoOrder { id: album, order: pick(&[4, 1, 3]) },
            Op::SetAlbumCover { id: album, cover: Some(PhotoId(1)) },
            Op::SetAlbumPhotos { id: album, photos: pick(&[3, 4]) },
            Op::SetAlbumPhotos { id: album, photos: pick(&[3, 4, 2, 5]) },
            Op::SetAlbumCover { id: album, cover: Some(PhotoId(3)) },
            Op::SetAlbumCover { id: album, cover: Some(PhotoId(2)) },
            // a stack that is down to one photo without the two, and grows again
            Op::AddStack { stack: Stack { id: stack, photos: pick(&[1, 3, 4]), collapsed: false } },
            Op::SetStack { id: stack, photos: pick(&[1, 3]), collapsed: false },
            Op::SetStack { id: stack, photos: pick(&[1, 3]), collapsed: true },
            Op::AddStack { stack: Stack { id: other, photos: pick(&[2, 5]), collapsed: false } },
            rate(&[5], 1),
        ];
        let mut h = History { c: library(), undo: Vec::new() };
        steps.iter().for_each(|op| h.step(op.clone()));

        let mut never = History { c: library(), undo: Vec::new() };
        never.c.apply(Op::Batch { ops: pick(&[1, 2]).into_iter().map(|id| Op::RemovePhoto { id }).collect() }).unwrap();
        let mut follow = never.c.without(&gone);
        let mut states = vec![state(&never.c)];
        for op in steps {
            if let Some(op) = follow.rewrite(op) {
                never.step(op);
                states.push(state(&never.c));
            }
        }

        let mut follow = h.c.without(&gone);
        let undo: Vec<Op> = std::mem::take(&mut h.undo).into_iter().rev().filter_map(|op| follow.rewrite(op)).collect();
        let delete = h.c.delete_photos_permanently_ops(&pick(&[1, 2]));
        h.c.apply(delete).unwrap();
        assert!(h.c.stacks.is_empty(), "neither stack has two photos left");
        assert_eq!(state(&h.c), states.pop().unwrap());
        let mut redo = Vec::new();
        for op in undo {
            redo.push(h.c.apply(op).unwrap());
            assert_eq!(state(&h.c), states.pop().expect("no step more than without the photos"));
        }
        assert!(states.is_empty(), "and none less");
        assert_eq!(
            redo.len(),
            9,
            "a rating, a cover, a photo taken out of the album, a stack's collapse and a stack of two were about the gone photos alone"
        );
        for op in redo.into_iter().rev() {
            h.c.apply(op).unwrap();
        }
        assert_eq!(state(&h.c), state(&never.c), "what was undone can be done again");
    }

    #[test]
    fn a_step_that_only_concerned_gone_photos_has_nothing_left() {
        let mut c = Catalog::new();
        for id in 1..=3 {
            let source = Source::File { path: format!("/p/{id}.jpg") };
            c.apply(Op::AddPhoto { photo: Box::new(Photo::new(PhotoId(id), source, "p.jpg", "JPEG", 4, 3, "2026-01-01")) }).unwrap();
        }
        let id = AlbumId(1);
        c.apply(Op::AddAlbum { album: Album { photos: vec![PhotoId(1), PhotoId(3)], ..Album::new(id, "A") } }).unwrap();
        let gone = HashSet::from([PhotoId(1)]);
        let mut follow = c.without(&gone);
        assert_eq!(follow.rewrite(Op::SetAlbumPhotos { id, photos: vec![PhotoId(3)] }), None, "1 left the album");
        assert_eq!(follow.rewrite(Op::RemovePhoto { id: PhotoId(1) }), None, "undo of its import");
        assert_eq!(follow.rewrite(Op::Batch { ops: vec![Op::SetRating { id: PhotoId(1), rating: 1 }] }), None);
        let untouched = Op::SetAlbumPhotos { id, photos: vec![PhotoId(3), PhotoId(2)] };
        assert_eq!(follow.rewrite(untouched.clone()), Some(untouched));
    }
}
