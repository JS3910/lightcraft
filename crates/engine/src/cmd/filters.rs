//! Filter presets: the filter bar's settings saved under a name ("Five stars", "Unedited raws")
//! and applied in one step. Saved with the library.

use lightcraft_catalog::{Filter, PersonId};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::{CommandSpec, always, bad, cmd, str_param};
use crate::{Result, Session};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct FilterPreset {
    pub name: String,
    pub filter: Filter,
}

/// A misspelled field must not turn a command into an unrestricted query. Check just
/// the filter object against the field names Serde derives (including optional fields
/// omitted from serialized defaults). Stored presets and albums stay forward compatible.
struct CommandFilter(Value);

impl<'de> serde::Deserializer<'de> for CommandFilter {
    type Error = serde_json::Error;

    fn deserialize_struct<V: serde::de::Visitor<'de>>(
        self,
        name: &'static str,
        fields: &'static [&'static str],
        visitor: V,
    ) -> std::result::Result<V::Value, Self::Error> {
        use serde::de::Error;
        let object = self.0.as_object().ok_or_else(|| Self::Error::custom("filter must be an object"))?;
        if let Some(key) = object.keys().find(|k| !fields.contains(&k.as_str())) {
            return Err(Self::Error::unknown_field(key, fields));
        }
        self.0.deserialize_struct(name, fields, visitor)
    }

    fn deserialize_any<V: serde::de::Visitor<'de>>(self, visitor: V) -> std::result::Result<V::Value, Self::Error> {
        self.0.deserialize_any(visitor)
    }

    serde::forward_to_deserialize_any! {
        bool i8 i16 i32 i64 i128 u8 u16 u32 u64 u128 f32 f64 char str string bytes byte_buf option
        unit unit_struct newtype_struct seq tuple tuple_struct map enum identifier ignored_any
    }
}

pub(super) fn merged_filter_value(base: &Filter, patch: &Value) -> Value {
    let mut value = serde_json::to_value(base).unwrap_or_default();
    lightcraft_develop::presets::deep_merge(&mut value, patch);
    value
}

/// Check the filter supplied by the caller, optionally overlaying it on stored settings. People in it can be given by name
/// or by id ([`super::person_ref`]); a name somebody has is that person from here on, whatever they are called later.
pub(super) fn command_filter(cat: &lightcraft_catalog::Catalog, command: &str, request: &Value, base: Option<&Filter>) -> Result<Filter> {
    let request = &*super::person_ref::filter_by_name(cat, command, request)?;
    let value = base.map_or_else(|| request.clone(), |base| merged_filter_value(base, request));
    let mut f = Filter::deserialize(CommandFilter(value)).map_err(|e| bad(command, e.to_string()))?;
    // An album or preset may carry a key from a newer version. Only validate and
    // canonicalise the field when the caller sets it.
    if request.get("missing").is_some()
        && let Some(field) = &f.missing
    {
        let key =
            lightcraft_catalog::rules::missing_key(field).ok_or_else(|| bad(command, format!("unknown metadata field for missing: {field:?}")))?;
        f.missing = Some(key.to_owned());
    }
    if let Some(rules) = f.rule_set.as_mut() {
        rules.upgrade();
    }
    if let Some(rules) = f.rule_set.as_mut().filter(|_| request.pointer("/ruleSet/rules").is_some()) {
        super::person_ref::rules_by_name(cat, command, rules)?;
    }
    cat.link_filter(&mut f);
    Ok(f)
}

/// The presets as the library's preferences hold them. They lie outside the catalog, and can be read beside another one (a
/// backup put back, preferences copied from another library), where an id would be somebody else: so people are there by
/// name, as they always were, and [`load`] finds who has the name.
pub(crate) fn to_save(s: &Session) -> Vec<FilterPreset> {
    s.filter_presets.iter().map(|p| FilterPreset { name: p.name.clone(), filter: p.filter.by_name(&s.catalog) }).collect()
}

/// The presets of the library's preferences, with the people of its catalog.
pub(crate) fn load(cat: &lightcraft_catalog::Catalog, mut presets: Vec<FilterPreset>) -> Vec<FilterPreset> {
    presets.iter_mut().for_each(|p| cat.link_filter(&mut p.filter));
    presets
}

/// The names [`to_save`] has now: others than at the last save mean that a rename, a combine or their undo changed what the
/// preferences should hold.
pub(crate) fn names_to_save(s: &Session) -> Vec<String> {
    s.filter_presets.iter().flat_map(|p| p.filter.people_meant()).map(|who| s.catalog.name_of(&who)).collect()
}

/// Two people became one, or that was undone: the faces of `from` are now `to`'s. Whoever holds on to a person outside the
/// session (a window with somebody's page open) follows it ([`Session::take_person_moves`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PersonMove {
    pub from: PersonId,
    pub to: PersonId,
    /// An undo: only what had been `to`'s before goes back to them, and what was `from`'s all along stays.
    pub back: bool,
}

/// What a combine of two people changed outside the catalog: who became whom, and the filters that asked for them, each
/// before and after it. The undo step carries it, and puts back only what is still as the step left it.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct PeopleSwap {
    people: PersonMove,
    filters: Vec<(Holder, Filter, Filter)>,
}

#[derive(Clone, Debug, PartialEq)]
enum Holder {
    /// The view's filter, or the one put aside: Enable Filters moves one to the other.
    View,
    Preset(String),
}

impl PeopleSwap {
    /// What putting `to` in the place of `from` everywhere changes.
    pub(crate) fn new(s: &Session, from: PersonId, to: PersonId) -> Self {
        let view = std::iter::once(&s.filter).chain(&s.shelved_filter).map(|f| (Holder::View, f));
        let presets = s.filter_presets.iter().map(|p| (Holder::Preset(p.name.clone()), &p.filter));
        let filters = view.chain(presets).filter_map(|(holder, f)| Some((holder, f.clone(), f.with_person_replaced(from, to)?))).collect();
        PeopleSwap { people: PersonMove { from, to, back: false }, filters }
    }

    /// Makes the change; what takes it back.
    pub(crate) fn apply(self, s: &mut Session) -> Self {
        let mut back = Vec::new();
        for (holder, from, to) in self.filters {
            let held = match &holder {
                Holder::View => std::iter::once(&mut s.filter).chain(&mut s.shelved_filter).find(|f| **f == from),
                Holder::Preset(name) => s.filter_presets.iter_mut().find(|p| p.name == *name).map(|p| &mut p.filter).filter(|f| **f == from),
            };
            if let Some(f) = held {
                *f = to.clone();
            }
            back.push((holder, to, from));
        }
        let PersonMove { from, to, back: undone } = self.people;
        s.person_moves.push(self.people);
        PeopleSwap { people: PersonMove { from: to, to: from, back: !undone }, filters: back }
    }
}

/// Every name of someone in the filters outside the catalog becomes that person: a name nobody had when the filter was made
/// can be somebody's by now, and is to follow them.
pub(crate) fn link_people(s: &mut Session) {
    let presets = s.filter_presets.iter_mut().map(|p| &mut p.filter);
    for f in std::iter::once(&mut s.filter).chain(&mut s.shelved_filter).chain(presets) {
        s.catalog.link_filter(f);
    }
}

fn list(s: &Session) -> Value {
    s.filter_presets.iter().map(|p| json!({"name": p.name, "filter": super::person_ref::filter_answer(&s.catalog, &p.filter)})).collect()
}

fn save(s: &mut Session, p: &Value) -> Result<Value> {
    const C: &str = "filter.savePreset";
    let name = str_param(p, "name").map(str::trim).filter(|n| !n.is_empty()).ok_or_else(|| bad(C, "missing `name`"))?.to_string();
    if s.filter == Filter::default() {
        return Err(bad(C, "the filter is empty: set some filters first"));
    }
    let preset = FilterPreset { name: name.clone(), filter: s.filter.clone() };
    s.prepare_filter_save(&preset.filter.by_name(&s.catalog))?;
    match s.filter_presets.iter_mut().find(|f| f.name.eq_ignore_ascii_case(&name)) {
        Some(f) => *f = preset,
        None => s.filter_presets.push(preset),
    }
    s.save_prefs()?;
    Ok(list(s))
}

fn apply(s: &mut Session, p: &Value) -> Result<Value> {
    const C: &str = "filter.applyPreset";
    let name = str_param(p, "name").ok_or_else(|| bad(C, "missing `name`"))?;
    let f = s.filter_presets.iter().find(|f| f.name.eq_ignore_ascii_case(name)).ok_or_else(|| bad(C, format!("no filter preset `{name}`")))?;
    s.filter = f.filter.clone();
    s.shelved_filter = None;
    let suspects = super::face_suspects::view_status(s);
    Ok(super::face_suspects::with(json!({"photos": s.visible().len()}), suspects))
}

fn delete(s: &mut Session, p: &Value) -> Result<Value> {
    const C: &str = "filter.deletePreset";
    let name = str_param(p, "name").ok_or_else(|| bad(C, "missing `name`"))?;
    let n = s.filter_presets.len();
    s.filter_presets.retain(|f| !f.name.eq_ignore_ascii_case(name));
    if n == s.filter_presets.len() {
        return Err(bad(C, format!("no filter preset `{name}`")));
    }
    s.save_prefs()?;
    Ok(list(s))
}

pub fn specs() -> Vec<CommandSpec> {
    vec![
        cmd!(read "filter.presets", "Filter Presets", [], None, "{} → [{name, filter}] — a person in a filter is `person`, the name they have now, and `personId`", always, |s, _| Ok(list(s))),
        cmd!(
            "filter.savePreset",
            "Save Filter Preset",
            [],
            None,
            "{name} — the current filter (library.filter), saved with the library. It follows the people in it when they are renamed or combined",
            always,
            save
        ),
        cmd!("filter.applyPreset", "Apply Filter Preset", [], None, "{name} — replaces the current filter → {photos}", always, apply),
        cmd!("filter.deletePreset", "Delete Filter Preset", [], None, "{name}", always, delete),
    ]
}
