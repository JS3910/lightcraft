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

/// [`by_name`] for a filter: `personId` is its `person`, `personIds` its `people`.
pub(super) fn filter_by_name<'a>(cat: &Catalog, c: &str, filter: &'a Value) -> Result<Cow<'a, Value>> {
    by_name(cat, c, filter, &[("personId", "person"), ("personIds", "people")])
}

/// In rules, a person rule whose value is a number means the person with that id.
pub(super) fn rules_by_name(cat: &Catalog, c: &str, filter: &mut Filter) -> Result<()> {
    fn set_by_name(cat: &Catalog, c: &str, set: &mut RuleSet) -> Result<()> {
        for rule in &mut set.rules {
            match rule {
                Rule::Group { group } => set_by_name(cat, c, group)?,
                Rule::Field { field, value, .. } if field == "person" && value.is_number() => {
                    *value = Value::String(name_of(cat, value, "value", c)?);
                }
                Rule::Field { .. } => {}
            }
        }
        Ok(())
    }
    filter.rule_set.as_mut().map_or(Ok(()), |set| set_by_name(cat, c, set))
}
