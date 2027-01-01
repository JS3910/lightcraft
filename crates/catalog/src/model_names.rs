//! One name for each model and LoRA of the library's generated pictures, whatever its file was called when each was made.
//!
//! Pictures that record the same hash were made with the same file, so they all get one name: the one the newest of
//! them records (by capture time). A picture that records no hash goes with those that record its name and do.
//!
//! Generators hash a model in different ways (the length says which way, see [`lightcraft_meta::Lora::hash`]), so hashes
//! of different ways are one model where they share a name, unless that name was given to several files. LoRA hashes are
//! all made one way: two that differ are two LoRAs, whatever their names.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use lightcraft_meta::{Lora, Recipe};

use crate::keywords::same;
use crate::recipe::{RecipeTagger, keyword_names};
use crate::{Catalog, Meta, Op, Photo, PhotoId};

/// When a name was used: the capture time and the photo, so that one of several is always the newest.
type When = (String, u64);

/// The names and hashes pictures record for one kind of file, then ([`Names::settle`]) the name of each.
#[derive(Default)]
struct Names {
    /// By hash (empty: none recorded), then by lower-case name: the newest use, and the name as written there.
    seen: BTreeMap<String, BTreeMap<String, (When, String)>>,
    by_hash: HashMap<String, String>,
    by_name: HashMap<String, String>,
}

impl Names {
    fn see(&mut self, when: (&str, u64), name: &str, hash: &str) {
        if name.is_empty() {
            return;
        }
        let names = match self.seen.get_mut(hash) {
            Some(names) => names,
            None => self.seen.entry(hash.to_string()).or_default(),
        };
        let lower = name.to_lowercase();
        match names.get_mut(&lower) {
            Some((last, written)) => {
                if (last.0.as_str(), last.1) < when {
                    *last = (when.0.to_string(), when.1);
                    written.clear();
                    written.push_str(name);
                }
            }
            None => {
                names.insert(lower, ((when.0.to_string(), when.1), name.to_string()));
            }
        }
    }

    /// Work out which hashes are one file and what it is called. `one_way`: all hashes are made the same way.
    fn settle(&mut self, one_way: bool) {
        let hashes: Vec<&String> = self.seen.keys().filter(|h| !h.is_empty()).collect();
        // the file each hash is of, as the index of the first of its hashes
        let mut file: Vec<usize> = (0..hashes.len()).collect();
        // the same hash with fewer digits: sorted, it comes right before
        for (i, pair) in hashes.windows(2).enumerate() {
            if let [short, long] = pair
                && long.starts_with(short.as_str())
                && let Some(&first) = file.get(i)
                && let Some(next) = file.get_mut(i + 1)
            {
                *next = first;
            }
        }
        if !one_way {
            self.join_by_name(&hashes, &mut file);
        }
        // every name of a file, with its newest use
        let mut names: BTreeMap<usize, Vec<&(When, String)>> = BTreeMap::new();
        // the file a name alone stands for: the newest that was called so
        let mut called: HashMap<&String, (&When, usize)> = HashMap::new();
        for (hash, file) in hashes.iter().zip(&file) {
            for (lower, seen) in self.seen.get(*hash).into_iter().flatten() {
                names.entry(*file).or_default().push(seen);
                let newest = called.entry(lower).or_insert((&seen.0, *file));
                if *newest.0 < seen.0 {
                    *newest = (&seen.0, *file);
                }
            }
        }
        for (lower, seen) in self.seen.get("").into_iter().flatten() {
            if let Some((_, file)) = called.get(lower) {
                names.entry(*file).or_default().push(seen);
            }
        }
        let name_of: HashMap<usize, &String> =
            names.iter().filter_map(|(file, seen)| Some((*file, &seen.iter().max_by(|a, b| a.0.cmp(&b.0))?.1))).collect();
        self.by_hash = hashes.iter().zip(&file).filter_map(|(h, f)| Some(((*h).clone(), (*name_of.get(f)?).clone()))).collect();
        self.by_name = called.iter().filter_map(|(n, (_, f))| Some(((*n).clone(), (*name_of.get(f)?).clone()))).collect();
    }

    /// Join the hashes that share a name, where each was made another way (has another length).
    fn join_by_name(&self, hashes: &[&String], file: &mut [usize]) {
        let mut files_called: BTreeMap<&String, BTreeSet<usize>> = BTreeMap::new();
        for (i, hash) in hashes.iter().enumerate() {
            for lower in self.seen.get(*hash).into_iter().flat_map(BTreeMap::keys) {
                files_called.entry(lower).or_default().insert(i);
            }
        }
        for which in files_called.into_values() {
            let files: BTreeSet<usize> = which.iter().filter_map(|i| file.get(*i).copied()).collect();
            let Some(&first) = files.first() else { continue };
            let of_them: Vec<usize> = (0..file.len()).filter(|i| file.get(*i).is_some_and(|f| files.contains(f))).collect();
            let ways: BTreeSet<usize> = of_them.iter().filter_map(|i| hashes.get(*i)).map(|h| h.len()).collect();
            // two hashes made the same way are two files that had one name
            if files.len() > 1 && ways.len() == of_them.len() {
                of_them.iter().for_each(|i| file.iter_mut().skip(*i).take(1).for_each(|f| *f = first));
            }
        }
    }

    /// Give `name` the file's present name; `recorded` keeps what the picture says where that is another.
    fn rename(&self, name: &mut String, hash: &str, recorded: &mut String) {
        let written = if recorded.is_empty() { name.clone() } else { std::mem::take(recorded) };
        let now = self.by_hash.get(hash).or_else(|| self.by_name.get(&written.to_lowercase())).unwrap_or(&written);
        *name = now.clone();
        if *now != written {
            *recorded = written;
        }
    }
}

/// The hash of each file [`keyword_names`] names first, in its order: the model, the refiner and the LoRAs.
fn hashes(r: &Recipe) -> impl Iterator<Item = &str> {
    [&r.model_hash, &r.refiner_hash].into_iter().chain(r.loras.iter().map(|l| &l.hash)).map(String::as_str)
}

/// The name a picture records.
fn written<'a>(name: &'a str, recorded: &'a str) -> &'a str {
    if recorded.is_empty() { name } else { recorded }
}

/// [`Names`] of the models (refiners are models too) and of the LoRAs.
#[derive(Default)]
struct ModelNames {
    models: Names,
    loras: Names,
}

impl ModelNames {
    fn see(&mut self, p: &Photo, r: &Recipe) {
        let when = (p.captured.as_deref().unwrap_or(&p.imported), p.id.0);
        self.models.see(when, written(&r.model, &r.model_recorded), &r.model_hash);
        self.models.see(when, written(&r.refiner, &r.refiner_recorded), &r.refiner_hash);
        for l in &r.loras {
            self.loras.see(when, written(&l.name, &l.recorded), &l.hash);
        }
    }

    fn rename(&self, r: &mut Recipe) {
        self.models.rename(&mut r.model, &r.model_hash, &mut r.model_recorded);
        self.models.rename(&mut r.refiner, &r.refiner_hash, &mut r.refiner_recorded);
        for Lora { name, hash, recorded, .. } in &mut r.loras {
            self.loras.rename(name, hash, recorded);
        }
    }
}

impl Catalog {
    /// The ops that record what generated pictures were made with (`read`: new to their photos, or read again) and
    /// give them its keywords, and that bring every other photo's names and keywords up to date with that: a model or
    /// LoRA goes by the name in the newest picture made with it. A keyword the user took off a photo stays off.
    pub fn recipe_ops(&self, read: Vec<(PhotoId, Box<Recipe>)>) -> Vec<Op> {
        if read.is_empty() && !self.photos().any(|p| p.meta.recipe.is_some()) {
            return Vec::new();
        }
        let mut read: HashMap<PhotoId, Box<Recipe>> = read.into_iter().collect();
        let mut names = ModelNames::default();
        // (a folder only browsed names nothing in the library)
        for p in self.photos().filter(|p| !p.local || read.contains_key(&p.id)) {
            if let Some(r) = read.get(&p.id).or(p.meta.recipe.as_ref()) {
                names.see(p, r);
            }
        }
        names.models.settle(false);
        names.loras.settle(true);
        let mut tagger = RecipeTagger::new(self);
        let mut ops = Vec::new();
        // keywords taken off photos for a new name
        let mut left: BTreeSet<String> = BTreeSet::new();
        let mut followed = Vec::new();
        // (those read last: by then it is known what the keywords of the others stand for)
        for (is_new, p) in [false, true].into_iter().flat_map(|is_new| self.photos().map(move |p| (is_new, p))) {
            if read.contains_key(&p.id) != is_new {
                continue;
            }
            let new = read.remove(&p.id);
            let Some(mut recipe) = new.or_else(|| p.meta.recipe.clone().filter(|_| !p.local)) else { continue };
            names.rename(&mut recipe);
            if !is_new && p.meta.recipe.as_ref() == Some(&recipe) {
                continue;
            }
            let mut meta = Meta { recipe: Some(recipe), ..p.meta.clone() };
            if is_new {
                tagger.tag(&mut meta);
            } else if let (Some(before), Some(after)) = (p.meta.recipe.as_deref(), meta.recipe.as_deref()) {
                for ((from, to), hash) in keyword_names(before).iter().zip(keyword_names(after)).zip(hashes(after)) {
                    let (Some(from), Some(to)) = (from, to) else { continue };
                    if *from != to {
                        if tagger.follow(from, &to) {
                            followed.push((to.clone(), hash.to_owned()));
                        }
                        tagger.rename(&mut meta.keywords, from, &to, &mut left);
                    }
                }
            }
            if meta != p.meta {
                ops.push(Op::SetMeta { id: p.id, meta: Box::new(meta) });
            }
        }
        self.follow_on_photos(&followed, &tagger, &mut ops, &mut left);
        ops.splice(0..0, tagger.listing_ops());
        ops.extend(self.unlist_ops(left, &ops));
        ops
    }

    /// A picture whose new name for a file is `followed` by a keyword that goes by another name came in with the plain
    /// keyword of that name: an import tags its photos before it is known which file is which. Give it the keyword that
    /// stands for the name instead. `followed`: each such name as the recipes' keyword, and the file's hash, for another
    /// file may be called the same.
    fn follow_on_photos(&self, followed: &[(String, String)], tagger: &RecipeTagger, ops: &mut Vec<Op>, left: &mut BTreeSet<String>) {
        if followed.is_empty() {
            return;
        }
        let changed: HashMap<PhotoId, usize> =
            ops.iter().enumerate().filter_map(|(at, op)| if let Op::SetMeta { id, .. } = op { Some((*id, at)) } else { None }).collect();
        // (the same hash can be written with fewer digits)
        let same_file = |a: &str, b: &str| !a.is_empty() && !b.is_empty() && (a.starts_with(b) || b.starts_with(a));
        for p in self.photos().filter(|p| !p.local) {
            let at = changed.get(&p.id).copied();
            let meta = match at.and_then(|at| ops.get(at)) {
                Some(Op::SetMeta { meta, .. }) => &**meta,
                _ => &p.meta,
            };
            let Some(recipe) = meta.recipe.as_deref() else { continue };
            let mut keywords = None;
            for (name, hash) in keyword_names(recipe).into_iter().zip(hashes(recipe)) {
                let Some(name) = name.filter(|name| followed.iter().any(|(to, file)| same(to, name) && same_file(file, hash))) else { continue };
                let Some(stands) = tagger.followed(&name) else { continue };
                if !meta.keywords.iter().any(|k| same(k, &name)) {
                    continue;
                }
                let keywords: &mut Vec<String> = keywords.get_or_insert_with(|| meta.keywords.clone());
                keywords.retain(|k| !same(k, &name));
                if !keywords.iter().any(|k| same(k, stands)) {
                    keywords.push(stands.clone());
                }
                left.insert(name.to_lowercase());
                // (the import lists what the plain keyword is inside too; one changed by hand stays)
                let parent = name.split(crate::keywords::SEP).next().unwrap_or(&name);
                if self.keyword_info(parent).is_some_and(|info| *info == crate::recipe::new_keyword()) {
                    left.insert(parent.to_lowercase());
                }
            }
            let Some(keywords) = keywords else { continue };
            let meta = Box::new(Meta { keywords, ..meta.clone() });
            match at.and_then(|at| ops.get_mut(at)) {
                Some(op) => *op = Op::SetMeta { id: p.id, meta },
                None => ops.push(Op::SetMeta { id: p.id, meta }),
            }
        }
    }

    /// Take the keywords `left` off the keyword list where no photo has them, or one below them, once `ops` are done.
    fn unlist_ops(&self, mut left: BTreeSet<String>, ops: &[Op]) -> Vec<Op> {
        if left.is_empty() {
            return Vec::new();
        }
        let changed: HashMap<PhotoId, &Meta> =
            ops.iter().filter_map(|op| if let Op::SetMeta { id, meta } = op { Some((*id, &**meta)) } else { None }).collect();
        // a keyword that stays keeps those it is inside
        let stay = |left: &mut BTreeSet<String>, keyword: &str| {
            let mut path = keyword;
            loop {
                left.remove(path);
                match path.rsplit_once(crate::keywords::SEP) {
                    Some((parent, _)) => path = parent,
                    None => break,
                }
            }
        };
        for p in self.photos() {
            for k in &changed.get(&p.id).copied().unwrap_or(&p.meta).keywords {
                stay(&mut left, &k.to_lowercase());
            }
        }
        let listed: Vec<String> = self.listed_keywords().map(|l| l.path.to_lowercase()).filter(|path| !left.contains(path)).collect();
        for path in listed {
            stay(&mut left, &path);
        }
        self.listed_keywords()
            .filter(|l| left.contains(&l.path.to_lowercase()))
            .map(|l| Op::SetKeyword { path: l.path.clone(), info: None })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Source;
    use crate::keywords::KeywordInfo;

    /// A picture of day `day`: its model and its LoRA, each as (name, hash).
    type Made<'a> = (u8, (&'a str, &'a str), (&'a str, &'a str));

    fn add(c: &mut Catalog, (day, model, lora): Made) -> PhotoId {
        let id = c.alloc_photo_id();
        let mut p = Photo::new(id, Source::File { path: format!("/p/{}.jpg", id.0) }, "x.jpg", "JPEG", 4, 3, "2026-01-01");
        p.captured = Some(format!("2025-01-{day:02}T00:00:00"));
        c.apply(Op::AddPhoto { photo: Box::new(p) }).unwrap();
        let loras = vec![Lora { name: lora.0.into(), strength: Some(0.5), hash: lora.1.into(), ..Lora::default() }];
        let loras = if lora.0.is_empty() { Vec::new() } else { loras };
        let r = Recipe { model: model.0.into(), model_hash: model.1.into(), loras, ..Recipe::default() };
        let ops = c.recipe_ops(vec![(id, Box::new(r))]);
        c.apply(Op::Batch { ops }).unwrap();
        id
    }

    /// The keywords of each photo after adding them one at a time.
    fn tagged(made: &[Made]) -> Vec<String> {
        let mut c = Catalog::new();
        for m in made {
            add(&mut c, *m);
        }
        c.photos().map(|p| p.meta.keywords.join(", ")).collect()
    }

    const SWARM: &str = "aaaaaaaaaaaa";
    const TEXT: &str = "bbbbbbbbbb";
    const NONE: (&str, &str) = ("", "");

    #[test]
    fn a_renamed_model_goes_by_its_newest_name_whatever_order_the_pictures_come_in() {
        let mut made = [(1, ("dusk", SWARM), NONE), (3, ("Dusk XL", SWARM), NONE), (2, ("dusk_old", SWARM), NONE), (4, ("dusk_old", ""), NONE)];
        // the one without a hash is of the file that was called so, and it is the newest to name it
        assert_eq!(tagged(&made), ["Model|dusk_old"; 4]);
        made[3].0 = 1;
        assert_eq!(tagged(&made), ["Model|Dusk XL"; 4]);
        made.reverse();
        assert_eq!(tagged(&made), ["Model|Dusk XL"; 4]);
    }

    #[test]
    fn hashes_made_in_different_ways_are_one_model_by_a_name_they_share() {
        let made = [(1, ("dusk", TEXT), NONE), (2, ("dusk", SWARM), NONE), (3, ("noon", SWARM), NONE)];
        assert_eq!(tagged(&made), ["Model|noon"; 3]);
        // two files had the name: it says nothing about which of them the other hash is of
        let two = [made[0], (1, ("dusk", "cccccccccc"), NONE), made[1], made[2]];
        assert_eq!(tagged(&two), ["Model|dusk", "Model|dusk", "Model|noon", "Model|noon"]);
    }

    #[test]
    fn loras_are_the_same_by_hash_alone_however_much_of_it_is_written() {
        let made = [
            (1, NONE, ("waves", "dddddddd")),
            (2, NONE, ("Waves v1", "dddddddd1234")),
            (3, NONE, ("waves", "eeeeeeeeeeee")),
            (4, NONE, ("waves", "")),
        ];
        assert_eq!(tagged(&made), ["LORA|Waves v1", "LORA|Waves v1", "LORA|waves", "LORA|waves"]);
    }

    #[test]
    fn a_rename_leaves_no_old_keyword_and_brings_none_back() {
        let mut c = Catalog::new();
        let (a, b) = (add(&mut c, (1, ("dusk", SWARM), NONE)), add(&mut c, (1, ("dusk", SWARM), NONE)));
        let taken_off = Meta { keywords: vec!["sea".into()], ..c.photo(b).unwrap().meta.clone() };
        c.apply(Op::SetMeta { id: b, meta: Box::new(taken_off) }).unwrap();
        add(&mut c, (2, ("noon", SWARM), NONE));
        assert_eq!(c.photo(a).unwrap().meta.keywords, ["Model|noon"]);
        assert_eq!(c.photo(b).unwrap().meta.keywords, ["sea"]);
        assert!(!c.has_keyword("Model|dusk") && c.has_keyword("Model|noon"));
        assert!(c.export_keywords(&["Model|noon".into()]).flat.is_empty(), "left out of export as the old one was");
        let recipe = c.photo(a).unwrap().meta.recipe.clone().unwrap();
        assert_eq!((recipe.model.as_str(), recipe.model_recorded.as_str()), ("noon", "dusk"));
        assert!(c.recipe_ops(Vec::new()).is_empty(), "nothing is left to change");
    }

    /// Given a LoRA's keyword the photographer renamed, a picture made with it that comes in gets that keyword and not the
    /// recipe's again, also once the file has another name; and the keyword stands for both names.
    #[test]
    fn a_keyword_renamed_by_hand_is_the_one_new_pictures_get() {
        let mut c = Catalog::new();
        let a = add(&mut c, (1, NONE, ("waves", SWARM)));
        c.apply(c.rename_keyword_ops("LORA|waves", "Looks|Sea").unwrap()).unwrap();
        let b = add(&mut c, (2, NONE, ("waves", SWARM)));
        let renamed = add(&mut c, (3, NONE, ("waves v2", SWARM)));
        for id in [a, b, renamed] {
            assert_eq!(c.photo(id).unwrap().meta.keywords, ["Looks|Sea"]);
        }
        assert!(!c.has_keyword("LORA|waves") && !c.has_keyword("LORA|waves v2"));
        for name in ["LORA|waves", "LORA|waves v2"] {
            assert!(c.keywords_for_recipe(name).contains(&"looks|sea".to_owned()), "{name}");
        }
        assert!(c.recipe_ops(Vec::new()).is_empty(), "nothing is left to change");
    }

    /// Given two LoRAs' keywords merged into the one of them, when a picture brings that one's file another name, then the
    /// merged keyword stays on the photos of both.
    #[test]
    fn a_merged_keyword_stays_whole_when_a_file_gets_another_name() {
        let mut c = Catalog::new();
        let a = add(&mut c, (1, NONE, ("waves", SWARM)));
        let b = add(&mut c, (1, NONE, ("fog", "dddddddddddd")));
        c.apply(c.merge_keywords_ops(&["LORA|fog".into()], "LORA|waves").unwrap()).unwrap();
        let newest = add(&mut c, (2, NONE, ("waves v2", SWARM)));
        for id in [a, b, newest] {
            assert_eq!(c.photo(id).unwrap().meta.keywords, ["LORA|waves"]);
        }
        assert!(!c.has_keyword("LORA|waves v2"));
    }

    /// A keyword a recipe names stands for it wherever it is renamed, moved or merged to, also with its parent, and is not
    /// suggested; with the recipe's own name back it needs no note. Merged into a keyword of the photographer's own it
    /// becomes that one.
    #[test]
    fn a_renamed_keyword_says_what_photos_were_made_with() {
        let mut c = Catalog::new();
        add(&mut c, (1, ("dusk", ""), ("waves", "")));
        add(&mut c, (1, ("noon", ""), ("fog", "")));
        let own = add(&mut c, (1, NONE, NONE));
        c.apply(Op::SetMeta { id: own, meta: Box::new(Meta { keywords: vec!["Harbour".into()], ..Meta::default() }) }).unwrap();
        let start = c.clone();
        let notes = |c: &Catalog| c.listed_keywords().flat_map(|l| l.info.made_with.iter().map(|n| (l.path.clone(), n.clone()))).collect::<Vec<_>>();
        let note = |k: &str, n: &str| (k.to_owned(), n.to_owned());
        let mut undo = Vec::new();
        undo.push(c.apply(c.rename_keyword_ops("LORA", "Looks").unwrap()).unwrap());
        assert_eq!(notes(&c), [note("Looks|fog", "LORA|fog"), note("Looks|waves", "LORA|waves")]);
        undo.push(c.apply(c.edit_keyword_ops("Looks|waves", "Sea", KeywordInfo::default()).unwrap()).unwrap());
        undo.push(c.apply(c.merge_keywords_ops(&["Looks|fog".into()], "Looks|Sea").unwrap()).unwrap());
        assert_eq!(notes(&c), [note("Looks|Sea", "LORA|waves"), note("Looks|Sea", "LORA|fog")]);
        assert_eq!(c.keyword_suggestions(&[], "", 9), ["Harbour"]);
        undo.push(c.apply(c.rename_keyword_ops("Looks|Sea", "LORA|waves").unwrap()).unwrap());
        assert_eq!(notes(&c), [note("LORA|waves", "LORA|fog")]);
        undo.push(c.apply(c.merge_keywords_ops(&["Model|dusk".into()], "Harbour").unwrap()).unwrap());
        assert_eq!(notes(&c).len(), 1);
        // ("Looks" is an empty keyword of the photographer's by now)
        assert_eq!(c.keyword_suggestions(&[], "", 9), ["Harbour", "Looks"]);
        for op in undo.into_iter().rev() {
            c.apply(op).unwrap();
        }
        // (an undo is a change too)
        c.revision = start.revision;
        assert!(c == start, "all undone");
    }
}
