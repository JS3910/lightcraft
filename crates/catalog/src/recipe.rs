//! What an image generator made a photo with ([`lightcraft_meta::Recipe`]), as the library uses it: keywords for the
//! models, LoRAs and embeddings, and a filter and an order by a LoRA's strength. A strength is never a keyword: it is
//! kept with the photo ([`crate::Meta::recipe`]).

use std::collections::{BTreeMap, BTreeSet, HashMap};

use lightcraft_meta::{Lora, Recipe};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::keywords::{KeywordInfo, SEP};
use crate::rules::Issue;
use crate::{Catalog, Filter, Meta, Op, Photo, Rule, RuleSet};

/// What a photo's recipe names something as.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum RecipeKind {
    Model,
    Refiner,
    Lora,
    Embedding,
    NegativeEmbedding,
}

impl RecipeKind {
    /// The keyword the names of this kind go inside.
    pub fn parent(self) -> &'static str {
        match self {
            Self::Model => "Model",
            Self::Refiner => "Refiner",
            Self::Lora => "LORA",
            Self::Embedding => "Embedding",
            Self::NegativeEmbedding => "Negative embedding",
        }
    }

    /// The keyword for something of this kind called `name`: its own name (the last level) and its path. `None` when
    /// nothing is left of the name.
    pub(crate) fn keyword(self, name: &str) -> Option<(String, String)> {
        // a level separator in a name would make two keywords of it, and a name can't end in `*`
        let name = name.replace(SEP, "-");
        let name = name.trim().trim_end_matches('*').trim_end();
        (!name.is_empty()).then(|| (name.to_string(), format!("{}{SEP}{name}", self.parent())))
    }
}

/// A keyword a recipe names.
#[derive(Clone, Debug, PartialEq)]
pub struct RecipeKeyword {
    pub kind: RecipeKind,
    /// The keyword's own name, its last level (`waves`).
    pub name: String,
    /// The whole keyword (`LORA|waves`). The photo and the library may spell it in another case: compare with
    /// [`crate::keywords::same`].
    pub path: String,
    /// The strength a LoRA was used at, when the file says; `None` for every other kind.
    pub strength: Option<f64>,
}

/// The keywords that say what a photo was made with, each with its kind, name and strength, in the recipe's order. A
/// LoRA used at two strengths is there twice. A photo need not have them all: one may have been taken off it since.
pub fn named_keywords(r: &Recipe) -> Vec<RecipeKeyword> {
    named_things(r).filter_map(|(kind, name, strength)| kind.keyword(name).map(|(name, path)| RecipeKeyword { kind, name, path, strength })).collect()
}

/// The paths of [`named_keywords`] (`Model|dusk_v2`, `LORA|waves`).
pub fn recipe_keywords(r: &Recipe) -> Vec<String> {
    keyword_names(r).into_iter().flatten().collect()
}

/// The keyword of each thing the recipe has a place for, in order; `None` where it names none.
pub(crate) fn keyword_names(r: &Recipe) -> Vec<Option<String>> {
    named_things(r).map(|(kind, name, _)| kind.keyword(name).map(|(_, path)| path)).collect()
}

/// Everything the recipe has a place for, in order: its kind, its name as the recipe has it (empty for none) and its
/// strength.
pub(crate) fn named_things(r: &Recipe) -> impl Iterator<Item = (RecipeKind, &str, Option<f64>)> {
    [(RecipeKind::Model, r.model.as_str(), None), (RecipeKind::Refiner, r.refiner.as_str(), None)]
        .into_iter()
        .chain(r.loras.iter().map(|l| (RecipeKind::Lora, l.name.as_str(), l.strength)))
        .chain(r.embeddings.iter().map(|n| (RecipeKind::Embedding, n.as_str(), None)))
        .chain(r.negative_embeddings.iter().map(|n| (RecipeKind::NegativeEmbedding, n.as_str(), None)))
}

/// The options a keyword of a recipe is listed with.
pub(crate) fn new_keyword() -> KeywordInfo {
    KeywordInfo { include_on_export: false, ..KeywordInfo::default() }
}

/// Gives photos the keywords of their recipes. Keywords the library has keep their spelling and their options; new ones
/// are listed as left out of exported files, for they are about how the photo was made, not what it shows.
pub struct RecipeTagger {
    /// Every keyword of the library by its lower-case path, as spelled there.
    spelled: HashMap<String, String>,
    new: Vec<String>,
    /// The listed keywords that go by another name than the recipes' ([`KeywordInfo::made_with`]).
    renamed: BTreeMap<String, KeywordInfo>,
    /// Those of `renamed` to list again.
    changed: BTreeSet<String>,
    /// The recipes' new names (lower-case keywords) that one of `renamed` stands for since [`RecipeTagger::follow`].
    followed: HashMap<String, String>,
}

impl RecipeTagger {
    pub fn new(cat: &Catalog) -> Self {
        fn walk(nodes: Vec<crate::KeywordNode>, out: &mut HashMap<String, String>) {
            for n in nodes {
                out.insert(n.path.to_lowercase(), n.path);
                walk(n.children, out);
            }
        }
        let mut spelled = HashMap::new();
        walk(cat.keyword_tree(), &mut spelled);
        let renamed = cat.listed_keywords().filter(|l| !l.info.made_with.is_empty()).map(|l| (l.path.clone(), l.info.clone())).collect();
        RecipeTagger { spelled, new: Vec::new(), renamed, changed: BTreeSet::new(), followed: HashMap::new() }
    }

    /// The recipes' name for something changed `from` one keyword `to` another: a keyword that goes by another name than
    /// the recipes' and stood for the first stands for the second too. True when it does so from now on.
    pub(crate) fn follow(&mut self, from: &str, to: &str) -> bool {
        use crate::keywords::same;
        let mut follows = false;
        for (path, info) in &mut self.renamed {
            let has = |name: &str| same(path, name) || info.made_with.iter().any(|n| same(n, name));
            if has(from) && !has(to) {
                info.made_with.push(to.to_owned());
                self.changed.insert(path.clone());
                self.followed.insert(to.to_lowercase(), path.clone());
                follows = true;
            }
        }
        follows
    }

    /// The keyword that stands for the recipes' `keyword` since [`RecipeTagger::follow`].
    pub(crate) fn followed(&self, keyword: &str) -> Option<&String> {
        self.followed.get(&keyword.to_lowercase())
    }

    /// Add the keywords of `meta`'s recipe to its keywords.
    pub fn tag(&mut self, meta: &mut Meta) {
        for keyword in meta.recipe.as_deref().map(recipe_keywords).unwrap_or_default() {
            let keyword = self.spell(&keyword);
            if !meta.keywords.iter().any(|k| crate::keywords::same(k, &keyword)) {
                meta.keywords.push(keyword);
            }
        }
    }

    /// Change the one of `keywords` that is `from` to the library's keyword for the recipes' `to`. `left` gets the one
    /// changed (lower-case).
    pub(crate) fn rename(&mut self, keywords: &mut Vec<String>, from: &str, to: &str, left: &mut BTreeSet<String>) {
        // (the keyword for the new name is asked for only when a photo needs it: that makes it)
        let Some(at) = keywords.iter().position(|k| crate::keywords::same(k, from)) else { return };
        let to = self.followed(to).cloned().unwrap_or_else(|| self.spell(to));
        if crate::keywords::same(from, &to) {
            return;
        }
        left.insert(from.to_lowercase());
        if keywords.iter().any(|k| crate::keywords::same(k, &to)) {
            keywords.remove(at);
        } else if let Some(k) = keywords.get_mut(at) {
            *k = to;
        }
    }

    /// The library's keyword for the recipes' `keyword`: that one as it is spelled there, else the one it was renamed to,
    /// else a new one.
    fn spell(&mut self, keyword: &str) -> String {
        if !self.spelled.contains_key(&keyword.to_lowercase())
            && let Some((path, _)) = self.renamed.iter().find(|(_, info)| info.made_with.iter().any(|n| crate::keywords::same(n, keyword)))
        {
            return path.clone();
        }
        let parent = keyword.split(SEP).next().unwrap_or(keyword).to_string();
        for path in [parent.as_str(), keyword] {
            if !self.spelled.contains_key(&path.to_lowercase()) {
                // inside the parent as the library spells it
                let parent = self.spelled.get(&parent.to_lowercase()).unwrap_or(&parent);
                let path = path.split_once(SEP).map_or_else(|| path.to_string(), |(_, name)| format!("{parent}{SEP}{name}"));
                self.spelled.insert(path.to_lowercase(), path.clone());
                self.new.push(path);
            }
        }
        self.spelled.get(&keyword.to_lowercase()).cloned().unwrap_or_else(|| keyword.to_string())
    }

    /// The ops that list the keywords that are new, or stand for another name of the recipes, since the last call.
    pub fn listing_ops(&mut self) -> Vec<Op> {
        let new = self.new.drain(..).map(|path| (path, new_keyword()));
        let changed = std::mem::take(&mut self.changed).into_iter().filter_map(|path| self.renamed.get(&path).cloned().map(|info| (path, info)));
        new.chain(changed).map(|(path, info)| Op::SetKeyword { path, info: Some(info) }).collect()
    }
}

/// A LoRA by name (whatever its case), and the strengths asked for, ends included: the filter bar's LoRA and the value
/// of a LoRA rule. Without a range every use counts.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct LoraFilter {
    pub name: String,
    pub min: Option<f64>,
    pub max: Option<f64>,
}

impl LoraFilter {
    /// A rule's value `{name, min?, max?}`; the numbers may be written as text, and an empty one is none.
    pub fn parse(value: &Value) -> Result<LoraFilter, Issue> {
        let name = value.get("name").and_then(Value::as_str).map(str::trim).filter(|n| !n.is_empty()).ok_or(Issue::NeedsText)?;
        let number = |key: &str| match value.get(key) {
            None | Some(Value::Null) => Ok(None),
            Some(Value::String(s)) if s.trim().is_empty() => Ok(None),
            Some(Value::String(s)) => s.trim().parse::<f64>().ok().filter(|n| n.is_finite()).map(Some).ok_or(Issue::NeedsNumber),
            Some(v) => v.as_f64().map(Some).ok_or(Issue::NeedsNumber),
        };
        Ok(LoraFilter { name: name.to_string(), min: number("min")?, max: number("max")? })
    }

    /// Whether one of the photo's LoRAs is called so (or, `within`, has that in its name) and was used in the range.
    pub fn matches(&self, p: &Photo, within: bool) -> bool {
        let want = self.name.trim().to_lowercase();
        // (either way round, as "is between" reads its two numbers)
        let (min, max) = match (self.min, self.max) {
            (Some(a), Some(b)) if a > b => (Some(b), Some(a)),
            ends => ends,
        };
        let in_range = |s: Option<f64>| match s {
            Some(s) => min.is_none_or(|m| s >= m - 1e-9) && max.is_none_or(|m| s <= m + 1e-9),
            None => min.is_none() && max.is_none(),
        };
        loras(p).iter().any(|l| in_range(l.strength) && named(l, &want, within))
    }

    /// `dark`, `dark 0.2 – 0.5`, `dark ≥ 0.2`, `dark ≤ 0.5`.
    pub fn describe(&self) -> String {
        match (self.min, self.max) {
            (None, None) => self.name.clone(),
            (Some(a), None) => format!("{} ≥ {a}", self.name),
            (None, Some(b)) => format!("{} ≤ {b}", self.name),
            (Some(a), Some(b)) => format!("{} {} – {}", self.name, a.min(b), a.max(b)),
        }
    }
}

fn loras(p: &Photo) -> &[Lora] {
    p.meta.recipe.as_deref().map_or(&[], |r| &r.loras)
}

/// Whether `l` is called `want` (lower-cased), or has it in its name.
fn named(l: &Lora, want: &str, within: bool) -> bool {
    let name = l.name.to_lowercase();
    if within { name.contains(want) } else { name == want }
}

/// The LoRA a view in [`crate::SortKey::LoraStrength`] order is ordered by: the one its filter asks for.
pub(crate) struct SortedLora {
    want: String,
    within: bool,
}

impl SortedLora {
    /// The filter's own LoRA, else the first of its rules that asks for one, else its smart album's.
    pub(crate) fn of(f: &Filter, cat: &Catalog) -> Option<SortedLora> {
        fn in_filter(f: &Filter) -> Option<SortedLora> {
            let own = f.lora.as_ref().map(|l| SortedLora { want: l.name.trim().to_lowercase(), within: false });
            own.or_else(|| f.rule_set.as_ref().and_then(in_rules))
        }
        fn in_rules(rules: &RuleSet) -> Option<SortedLora> {
            rules.rules.iter().find_map(|r| match r {
                Rule::Group { group } => in_rules(group),
                Rule::Field { field, op, value } if field == "lora" && matches!(op.as_str(), "is" | "contains") => {
                    LoraFilter::parse(value).ok().map(|l| SortedLora { want: l.name.to_lowercase(), within: op == "contains" })
                }
                Rule::Field { .. } => None,
            })
        }
        in_filter(f).or_else(|| in_filter(cat.album(f.album?)?.smart.as_deref()?))
    }

    /// The strength the photo used it at (the greatest, when it used it at several); `None` comes before any.
    pub(crate) fn strength(&self, p: &Photo) -> Option<f64> {
        loras(p).iter().filter(|l| named(l, &self.want, self.within)).filter_map(|l| l.strength).max_by(f64::total_cmp)
    }
}

impl Filter {
    /// Whether [`crate::SortKey::LoraStrength`] has a LoRA to order this filter's photos by.
    pub fn sorts_by_lora(&self, cat: &Catalog) -> bool {
        SortedLora::of(self, cat).is_some()
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::{PhotoId, Sort, SortKey, Source};

    fn lora(name: &str, strength: f64) -> Lora {
        Lora { name: name.into(), strength: Some(strength), ..Lora::default() }
    }

    /// A library with a photo for each list of LoRAs.
    fn library(photos: &[&[Lora]]) -> Catalog {
        let mut c = Catalog::new();
        for (i, loras) in photos.iter().enumerate() {
            let id = c.alloc_photo_id();
            let mut p = Photo::new(id, Source::File { path: format!("/p/{i}.jpg") }, &format!("{i}.jpg"), "JPEG", 4, 3, "2026-01-01");
            p.meta.recipe = Some(Box::new(Recipe { loras: loras.to_vec(), ..Recipe::default() }));
            c.apply(Op::AddPhoto { photo: Box::new(p) }).unwrap();
        }
        c
    }

    fn found(c: &Catalog, f: &Filter, sort: &Sort) -> Vec<u64> {
        c.query(f, sort).into_iter().map(|id: PhotoId| id.0).collect()
    }

    #[test]
    fn each_role_has_its_own_parent_and_no_strength_is_a_keyword() {
        let r = Recipe {
            model: "dusk|v2".into(),
            refiner: "noon".into(),
            loras: vec![lora("waves", 0.5), lora("waves", 0.8)],
            embeddings: vec!["glow".into()],
            negative_embeddings: vec!["glow-neg".into()],
            ..Recipe::default()
        };
        let mut meta = Meta { recipe: Some(Box::new(r)), keywords: vec!["sea".into()], ..Meta::default() };
        let mut c = Catalog::new();
        // the library has one of them already, spelled its own way and exported
        c.apply(Op::SetKeyword { path: "Lora|Waves".into(), info: Some(KeywordInfo::default()) }).unwrap();
        let mut tagger = RecipeTagger::new(&c);
        tagger.tag(&mut meta);
        assert_eq!(meta.keywords, ["sea", "Model|dusk-v2", "Refiner|noon", "Lora|Waves", "Embedding|glow", "Negative embedding|glow-neg"]);
        let once = meta.clone();
        tagger.tag(&mut meta);
        assert_eq!(meta, once, "tagging again adds nothing");
        c.apply(Op::Batch { ops: tagger.listing_ops() }).unwrap();
        assert_eq!(c.export_keywords(&meta.keywords).flat, ["sea", "Waves", "Lora"], "new ones are not exported");
        assert!(tagger.listing_ops().is_empty());
    }

    #[test]
    fn a_recipes_keywords_say_their_kind_and_strength() {
        let r = Recipe {
            model: "dusk".into(),
            loras: vec![lora("wa|ves", 0.5), Lora { name: "sun".into(), ..Lora::default() }, lora(" * ", 1.0)],
            negative_embeddings: vec!["glow-neg".into()],
            ..Recipe::default()
        };
        let named = named_keywords(&r);
        let told: Vec<_> = named.iter().map(|k| (k.kind, k.name.as_str(), k.path.as_str(), k.strength)).collect();
        assert_eq!(
            told,
            [
                (RecipeKind::Model, "dusk", "Model|dusk", None),
                (RecipeKind::Lora, "wa-ves", "LORA|wa-ves", Some(0.5)),
                (RecipeKind::Lora, "sun", "LORA|sun", None),
                (RecipeKind::NegativeEmbedding, "glow-neg", "Negative embedding|glow-neg", None),
            ]
        );
    }

    #[test]
    fn a_lora_is_found_by_name_and_strength() {
        let c = library(&[&[lora("dark", 0.3)], &[lora("dark", -1.0), lora("dark", 0.8)], &[lora("darker", 0.3)], &[]]);
        let bar =
            |min, max| found(&c, &Filter { lora: Some(LoraFilter { name: "Dark".into(), min, max }), ..Filter::default() }, &up(SortKey::FileName));
        assert_eq!(bar(None, None), [1, 2], "the name is the whole name");
        assert_eq!(bar(Some(0.2), Some(0.5)), [1]);
        assert_eq!(bar(Some(0.5), None), [2]);
        assert_eq!(bar(None, Some(0.0)), [2]);
        let rule = |op: &str, value: Value| {
            let rules = RuleSet { rules: vec![Rule::Field { field: "lora".into(), op: op.into(), value }], ..RuleSet::default() };
            assert!(rules.check(&c).is_empty());
            found(&c, &Filter { rule_set: Some(rules), ..Filter::default() }, &up(SortKey::FileName))
        };
        assert_eq!(rule("contains", json!({"name": "dark", "min": "0.2", "max": "0.5"})), [1, 3]);
        assert_eq!(rule("is", json!({"name": "dark", "min": ""})), [1, 2]);
        assert_eq!(rule("isNot", json!({"name": "dark"})), [3, 4]);
    }

    fn up(key: SortKey) -> Sort {
        Sort { key, ascending: true, ..Sort::default() }
    }

    #[test]
    fn a_view_of_a_lora_sorts_by_its_strength() {
        let c = library(&[&[lora("dark", 0.8), lora("sun", -2.0)], &[lora("dark", -0.5), lora("sun", 1.0)], &[lora("dark", 0.2)]]);
        let by = |name: &str| Filter { lora: Some(LoraFilter { name: name.into(), ..LoraFilter::default() }), ..Filter::default() };
        assert_eq!(found(&c, &by("dark"), &up(SortKey::LoraStrength)), [2, 3, 1]);
        assert_eq!(found(&c, &by("sun"), &up(SortKey::LoraStrength)), [1, 2], "the LoRA the filter asks for, not the first");
        // with no LoRA asked for there is nothing to order by: the file names
        assert!(!Filter::default().sorts_by_lora(&c));
        assert_eq!(found(&c, &Filter::default(), &up(SortKey::LoraStrength)), [1, 2, 3]);
    }
}
