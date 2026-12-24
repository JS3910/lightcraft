//! People in commands: wherever a command takes a person's name it also takes their id, in a key of its own
//! (`personId` beside `name`), and an answer that names a person has their `personId` too. A name is text and may look like
//! a number, so the two never share a key.

use std::borrow::Cow;

use lightcraft_catalog::{Catalog, Filter, PersonId, Rule, RuleSet};
use serde_json::{Map, Value};

use super::bad;
use crate::Result;

/// The id of the person called `name`, for an answer (null for a name nobody has).
pub(super) fn id_of(cat: &Catalog, name: &str) -> Value {
    cat.person_named(name).map_or(Value::Null, |id| id.0.into())
}

/// The name of the person whose id is `v`; an error when it is nobody's.
fn name_of(cat: &Catalog, v: &Value, key: &str, c: &str) -> Result<String> {
    let id = v.as_u64().ok_or_else(|| bad(c, format!("`{key}` must be a person's id")))?;
    cat.person_name(PersonId(id)).map(str::to_string).ok_or_else(|| bad(c, format!("`{key}`: no person with id {id}")))
}

/// Puts the name under `name_key` of `map` for the id under `id_key`, which goes; a list of ids becomes a list of names.
fn put_name(cat: &Catalog, c: &str, map: &mut Map<String, Value>, id_key: &str, name_key: &str) -> Result<()> {
    let Some(given) = map.remove(id_key).filter(|v| !v.is_null()) else { return Ok(()) };
    if map.get(name_key).is_some_and(|n| !n.is_null()) {
        return Err(bad(c, format!("give `{name_key}` or `{id_key}`, not both")));
    }
    let name = match &given {
        Value::Array(ids) => Value::Array(ids.iter().map(|v| name_of(cat, v, id_key, c).map(Value::String)).collect::<Result<_>>()?),
        id => Value::String(name_of(cat, id, id_key, c)?),
    };
    map.insert(name_key.to_string(), name);
    Ok(())
}

/// The parameters `p` with names in the place of ids: for each `(id key, name key)` of `keys`, at the top level and in the
/// entries of `faces`. The command then goes on as if it had been given the names.
pub(super) fn by_name<'a>(cat: &Catalog, c: &str, p: &'a Value, keys: &[(&str, &str)]) -> Result<Cow<'a, Value>> {
    let has = |v: &Value| keys.iter().any(|(id, _)| v.get(id).is_some());
    if !has(p) && !p.get("faces").and_then(Value::as_array).is_some_and(|f| f.iter().any(has)) {
        return Ok(Cow::Borrowed(p));
    }
    let mut p = p.clone();
    if let Some(top) = p.as_object_mut() {
        for (id, name) in keys {
            put_name(cat, c, top, id, name)?;
        }
    }
    for face in p.get_mut("faces").and_then(Value::as_array_mut).into_iter().flatten().filter_map(Value::as_object_mut) {
        for (id, name) in keys {
            put_name(cat, c, face, id, name)?;
        }
    }
    Ok(Cow::Owned(p))
}

/// [`by_name`] for a filter: `personId` is its `person`, `personIds` its `people`. A filter that was answered
/// ([`filter_answer`]) has both and can be sent back as it is, so both are taken here when they say the same.
pub(super) fn filter_by_name<'a>(cat: &Catalog, c: &str, filter: &'a Value) -> Result<Cow<'a, Value>> {
    const KEYS: [(&str, &str); 2] = [("personId", "person"), ("personIds", "people")];
    let is_number = |v: &Value| v.is_number() || v.as_array().is_some_and(|a| a.iter().any(Value::is_number));
    if let Some((id, name)) = KEYS.into_iter().find(|(_, name)| filter.get(name).is_some_and(is_number)) {
        return Err(bad(c, format!("`{name}` takes names; give ids as `{id}`")));
    }
    let agrees = |id: &str, name: &str| {
        let (Some(ids), Some(names)) = (filter.get(id), filter.get(name)) else { return false };
        let one = |id: &Value, name: &Value| name.as_str().is_some_and(|n| id_of(cat, n) == *id);
        match (ids, names) {
            (Value::Array(ids), Value::Array(names)) => ids.len() == names.len() && ids.iter().zip(names).all(|(id, name)| one(id, name)),
            (id, name) => one(id, name),
        }
    };
    let mut filter = Cow::Borrowed(filter);
    for (id, name) in KEYS {
        if agrees(id, name)
            && let Some(f) = filter.to_mut().as_object_mut()
        {
            f.remove(id);
        }
    }
    Ok(match filter {
        Cow::Borrowed(f) => by_name(cat, c, f, &KEYS)?,
        Cow::Owned(f) => Cow::Owned(by_name(cat, c, &f, &KEYS)?.into_owned()),
    })
}

/// In the rules a request gives, a person rule whose value is a number means the person with that id.
pub(super) fn rules_by_name(cat: &Catalog, c: &str, set: &mut RuleSet) -> Result<()> {
    for rule in &mut set.rules {
        match rule {
            Rule::Group { group } => rules_by_name(cat, c, group)?,
            Rule::Field { field, value, .. } if field == "person" && value.is_number() => {
                *value = Value::String(name_of(cat, value, "value", c)?);
            }
            Rule::Field { .. } => {}
        }
    }
    Ok(())
}

/// A filter in an answer: people by name, with their ids beside (`personId`, `personIds`, and `personId` in a rule for
/// one person; null for a name nobody has).
pub(crate) fn filter_answer(cat: &Catalog, filter: &Filter) -> Value {
    fn rules(cat: &Catalog, set: &mut Value) {
        for rule in set.get_mut("rules").and_then(Value::as_array_mut).into_iter().flatten() {
            if let Some(group) = rule.get_mut("group") {
                rules(cat, group);
            } else if rule["field"] == "person"
                && rule["op"] == "is"
                && let Some(name) = rule["value"].as_str()
            {
                rule["personId"] = id_of(cat, name);
            }
        }
    }
    let mut v = serde_json::to_value(filter.by_name(cat)).unwrap_or_default();
    if let Some(name) = v["person"].as_str() {
        v["personId"] = id_of(cat, name);
    }
    if let Some(names) = v.get("people").and_then(Value::as_array) {
        v["personIds"] = names.iter().map(|n| n.as_str().map_or(Value::Null, |n| id_of(cat, n))).collect();
    }
    if let Some(set) = v.get_mut("ruleSet") {
        rules(cat, set);
    }
    v
}
