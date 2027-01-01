//! What the library's keywords are counted from, kept up to date photo by photo: which photos have a keyword, how often
//! each spelling is used, how many photos are at or below each level, and what the photos' recipes name.
//!
//! [`crate::index::KeywordIndex`], [`crate::index::KeywordNames`] and [`Catalog::keyword_tree`] are made from it. They cost
//! as much as the library has keywords, this as much as it has photos: so an edit of a few photos' keywords makes those
//! three again, and here only takes the photos out and puts them back ([`KeywordTally::follow`]).

use std::collections::HashMap;

use crate::index::ByPhoto;
use crate::keywords::{MAX_LEVELS, SEP};
use crate::recipe::{RecipeKind, named_things};
use crate::{Catalog, Photo, PhotoId};

/// The most photos an edit may change for the tally to follow it: taking a photo into the list of a keyword that most of
/// the library has moves the rest of the list, so beyond this it is made anew when it is next asked for.
pub(crate) const MAX_FOLLOWED: usize = 512;

#[derive(Default)]
pub(crate) struct KeywordTally {
    /// The keywords as the photos spell them. One no photo has any more stays, with no uses.
    words: Vec<Word>,
    by_word: HashMap<String, usize>,
    /// The keywords in lower case.
    folds: Vec<Fold>,
    by_fold: HashMap<String, usize>,
    /// Every level of every keyword, by its path in lower case.
    levels: Vec<Level>,
    by_level: HashMap<String, usize>,
    /// What the recipes name.
    things: Vec<Thing>,
    /// By the kind, then by the name as the recipe has it.
    by_thing: HashMap<RecipeKind, HashMap<String, usize>>,
    /// What each photo was counted for. One that counts for nothing is not here.
    counted: ByPhoto<Counted>,
    /// Goes up with every photo counted, so that one photo counts once for a keyword and a level.
    turn: u64,
}

/// A keyword as spelled.
struct Word {
    uses: usize,
    fold: usize,
    levels: Box<[usize]>,
}

#[derive(Default)]
struct Fold {
    /// In id order.
    photos: Vec<PhotoId>,
    turn: u64,
}

#[derive(Default)]
struct Level {
    photos: usize,
    turn: u64,
}

/// A model, LoRA or embedding: the keyword for it, unless its name leaves none.
struct Thing {
    keyword: Option<String>,
    uses: usize,
}

struct Counted {
    words: Box<[usize]>,
    things: Box<[usize]>,
}

/// The levels of `keyword`, the top one first, each as its path and that in lower case. Those below [`MAX_LEVELS`] are left
/// out: every level holds all those above it, so a photo's keyword of any depth would take its square in memory.
pub(crate) fn levels(keyword: &str) -> Vec<(String, String)> {
    let mut levels: Vec<(String, String)> = Vec::new();
    for level in keyword.split(SEP).map(str::trim).filter(|s| !s.is_empty()).take(MAX_LEVELS) {
        let (path, lower) = match levels.last() {
            Some((path, lower)) => (format!("{path}{SEP}{level}"), format!("{lower}{SEP}{}", level.to_lowercase())),
            None => (level.to_string(), level.to_lowercase()),
        };
        levels.push((path, lower));
    }
    levels
}

/// The place of `key` in `all`, where it is put when it is new.
fn place<T: Default>(places: &mut HashMap<String, usize>, all: &mut Vec<T>, key: &str) -> usize {
    if let Some(at) = places.get(key) {
        return *at;
    }
    all.push(T::default());
    places.insert(key.to_string(), all.len() - 1);
    all.len() - 1
}

impl KeywordTally {
    fn of(c: &Catalog) -> Self {
        let mut tally = Self::default();
        for p in c.photos() {
            tally.add(p);
        }
        tally
    }

    /// `photos` of `c` came, went or have other keywords or recipes.
    pub(crate) fn follow(&mut self, c: &Catalog, photos: &[PhotoId]) {
        for id in photos {
            if let Some(was) = self.counted.remove(id) {
                self.count(*id, &was, false);
            }
            if let Some(p) = c.photo(*id) {
                self.add(p);
            }
        }
    }

    fn add(&mut self, p: &Photo) {
        // (only the library's photos count for its keywords; what a recipe names counts wherever the photo is)
        let keywords = if p.in_library() { p.meta.keywords.as_slice() } else { &[] };
        let words: Box<[usize]> = keywords.iter().map(|k| self.word(k)).collect();
        let named = p.meta.recipe.as_deref().into_iter().flat_map(named_things).filter(|(_, name, _)| !name.is_empty());
        let things: Box<[usize]> = named.map(|(kind, name, _)| self.thing(kind, name)).collect();
        if words.is_empty() && things.is_empty() {
            return;
        }
        let counted = Counted { words, things };
        self.count(p.id, &counted, true);
        self.counted.insert(p.id, counted);
    }

    fn word(&mut self, keyword: &str) -> usize {
        if let Some(at) = self.by_word.get(keyword) {
            return *at;
        }
        let fold = place(&mut self.by_fold, &mut self.folds, &keyword.to_lowercase());
        let levels = levels(keyword).iter().map(|(_, lower)| place(&mut self.by_level, &mut self.levels, lower)).collect();
        self.words.push(Word { uses: 0, fold, levels });
        self.by_word.insert(keyword.to_string(), self.words.len() - 1);
        self.words.len() - 1
    }

    fn thing(&mut self, kind: RecipeKind, name: &str) -> usize {
        let names = self.by_thing.entry(kind).or_default();
        if let Some(at) = names.get(name) {
            return *at;
        }
        self.things.push(Thing { keyword: kind.keyword(name).map(|(_, path)| path), uses: 0 });
        names.insert(name.to_string(), self.things.len() - 1);
        self.things.len() - 1
    }

    /// Counts photo `id` in, or out again.
    fn count(&mut self, id: PhotoId, counted: &Counted, add: bool) {
        let step = |n: &mut usize| *n = if add { n.saturating_add(1) } else { n.saturating_sub(1) };
        self.turn += 1;
        for word in &counted.words {
            let Some(word) = self.words.get_mut(*word) else { continue };
            step(&mut word.uses);
            if let Some(fold) = self.folds.get_mut(word.fold).filter(|f| f.turn != self.turn) {
                fold.turn = self.turn;
                match (fold.photos.binary_search(&id), add) {
                    (Err(at), true) => fold.photos.insert(at, id),
                    (Ok(at), false) => {
                        fold.photos.remove(at);
                    }
                    _ => {}
                }
            }
            for level in &word.levels {
                if let Some(level) = self.levels.get_mut(*level).filter(|l| l.turn != self.turn) {
                    level.turn = self.turn;
                    step(&mut level.photos);
                }
            }
        }
        for thing in &counted.things {
            if let Some(thing) = self.things.get_mut(*thing) {
                step(&mut thing.uses);
            }
        }
    }

    /// The keywords on the library's photos, each as spelled with how often it is used, by name.
    pub(crate) fn words(&self) -> Vec<(&str, usize)> {
        let uses = |at: &usize| self.words.get(*at).map_or(0, |w| w.uses);
        let mut words: Vec<(&str, usize)> = self.by_word.iter().map(|(word, at)| (word.as_str(), uses(at))).filter(|(_, n)| *n > 0).collect();
        words.sort_unstable();
        words
    }

    /// The library's photos that have `keyword`, however it is capitalized, in id order.
    pub(crate) fn photos_of(&self, keyword: &str) -> &[PhotoId] {
        self.by_fold.get(&keyword.to_lowercase()).and_then(|at| self.folds.get(*at)).map_or(&[], |f| &f.photos)
    }

    /// How many of the library's photos have the keyword with this path in lower case, or one below it.
    pub(crate) fn photos_at(&self, lower: &str) -> usize {
        self.by_level.get(lower).and_then(|at| self.levels.get(*at)).map_or(0, |l| l.photos)
    }

    /// The keywords for what photos' recipes name, whether or not a photo has them. Two that differ in case can both be here.
    pub(crate) fn recipe_keywords(&self) -> impl Iterator<Item = &str> {
        self.things.iter().filter(|t| t.uses > 0).filter_map(|t| t.keyword.as_deref())
    }

    /// The keywords on the library's photos, each once whatever its case, as the first photo that has it spells it, in the
    /// order a walk through the photos meets them.
    fn first_written<'a>(&self, c: &'a Catalog) -> Vec<&'a str> {
        let mut first: Vec<(PhotoId, usize, &str)> = self
            .by_fold
            .iter()
            .filter_map(|(lower, at)| {
                let id = *self.folds.get(*at)?.photos.first()?;
                let (at, k) = c.photo(id)?.meta.keywords.iter().enumerate().find(|(_, k)| k.to_lowercase() == *lower)?;
                Some((id, at, k.as_str()))
            })
            .collect();
        first.sort_unstable();
        first.into_iter().map(|(_, _, k)| k).collect()
    }
}

impl Catalog {
    /// What the library's keywords are counted from (built on first use).
    pub(crate) fn keyword_tally(&self) -> &KeywordTally {
        self.index.keyword_tally.get_or_init(|| {
            let t = web_time::Instant::now();
            let tally = KeywordTally::of(self);
            log::info!("catalog: keywords counted for {} photos in {:.1} ms", self.photos.len(), t.elapsed().as_secs_f64() * 1e3);
            tally
        })
    }

    /// Every keyword of the library as it is spelled there: the keyword list's first, which spells a keyword and the levels
    /// above it, then those on photos.
    pub(crate) fn spellings(&self) -> impl Iterator<Item = &str> {
        self.keyword_list.values().map(|l| l.path.as_str()).chain(self.keyword_tally().first_written(self))
    }
}
