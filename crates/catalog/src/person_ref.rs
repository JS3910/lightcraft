//! Who a filter means: a person of the people table ([`crate::people`]) by their id, so that the filter follows a rename,
//! or a name nobody has, kept as text until somebody gets it.
//!
//! What means exactly one person is [`Filter::person`], [`Filter::people`] and a People rule with "is", whose value is then
//! `{"person": id}` ([`rule_person`]; a bare number in a rule was always text, and still is). Rules on a part of a name and
//! `person:` in the search text compare names and have nothing to do with this module.
//!
//! - A smart album holds ids: [`Catalog::apply`] links the rules of `Op::AddAlbum` and `Op::SetAlbumRules`, whoever made
//!   them, and a name nobody has makes a person without faces. [`Catalog::repair`] does it for what a snapshot of an
//!   older format holds.
//! - Any other filter (the view's, a preset) is linked with [`Catalog::link_filter`], which makes nobody.
//! - Outside the library only names mean anything: [`Filter::by_name`].

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::people::People;
use crate::{Catalog, Filter, PersonId, Photo, Rule, RuleSet};

/// A person in a filter.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum PersonRef {
    Id(PersonId),
    /// Whoever has this name (compared trimmed, ignoring capitalization).
    Name(String),
}

impl From<&str> for PersonRef {
    fn from(name: &str) -> Self {
        PersonRef::Name(name.to_string())
    }
}

impl From<String> for PersonRef {
    fn from(name: String) -> Self {
        PersonRef::Name(name)
    }
}

impl PersonRef {
    /// The person's name as `cat` has it; without a catalog, or for an id that is nobody's there, `#5`.
    pub fn name(&self, cat: Option<&Catalog>) -> String {
        match self {
            PersonRef::Name(name) => name.clone(),
            PersonRef::Id(id) => cat.and_then(|c| c.person_name(*id)).map_or_else(|| format!("#{}", id.0), str::to_string),
        }
    }

    pub(crate) fn id(&self) -> Option<PersonId> {
        match self {
            PersonRef::Id(id) => Some(*id),
            PersonRef::Name(_) => None,
        }
    }

    /// Whether both are the same person, as far as they say: an id and a name are not compared.
    pub(crate) fn same(&self, other: &PersonRef) -> bool {
        match (self, other) {
            (PersonRef::Id(a), PersonRef::Id(b)) => a == b,
            (PersonRef::Name(a), PersonRef::Name(b)) => key(a) == key(b),
            _ => false,
        }
    }

    /// Whether `p` has a face of this person.
    pub(crate) fn is_in(&self, p: &Photo) -> bool {
        match self {
            PersonRef::Id(id) => p.meta.regions.iter().any(|r| r.person == Some(*id)),
            PersonRef::Name(name) => {
                let name = key(name);
                p.people().iter().any(|n| n.to_lowercase() == name)
            }
        }
    }
}

fn key(name: &str) -> String {
    crate::person_folders::person_key(name)
}

/// The person a People rule (`is`) means by id.
pub fn rule_person(value: &Value) -> Option<PersonId> {
    value.get("person").and_then(Value::as_u64).map(PersonId)
}

fn rule_value(who: PersonRef) -> Value {
    match who {
        PersonRef::Id(id) => serde_json::json!({"person": id}),
        PersonRef::Name(name) => Value::String(name),
    }
}

/// Who a rule means exactly.
fn meant_by(rule: &Rule) -> Option<PersonRef> {
    match rule {
        Rule::Field { field, op, value } if field == "person" && op == "is" => match (rule_person(value), value) {
            (Some(id), _) => Some(PersonRef::Id(id)),
            (None, Value::String(name)) => Some(PersonRef::Name(name.clone())),
            (None, Value::Number(n)) => Some(PersonRef::Name(n.to_string())),
            _ => None,
        },
        _ => None,
    }
}

impl RuleSet {
    fn change_people(&mut self, change: &mut dyn FnMut(&PersonRef) -> Option<PersonRef>) {
        for rule in &mut self.rules {
            let new = meant_by(rule).and_then(|who| change(&who));
            match rule {
                Rule::Group { group } => group.change_people(change),
                Rule::Field { value, .. } => {
                    if let Some(new) = new {
                        *value = rule_value(new);
                    }
                }
            }
        }
    }

    fn people_meant(&self, out: &mut Vec<PersonRef>) {
        for rule in &self.rules {
            match rule {
                Rule::Group { group } => group.people_meant(out),
                Rule::Field { .. } => out.extend(meant_by(rule)),
            }
        }
    }
}

impl Filter {
    /// Goes through everyone the filter means exactly, in its fields and in its rules; `change` says who takes the place of
    /// each (`None`: they stay). Whoever is there twice afterwards is there once.
    pub fn change_people(&mut self, change: &mut dyn FnMut(&PersonRef) -> Option<PersonRef>) {
        for who in self.person.iter_mut().chain(&mut self.people) {
            if let Some(new) = change(who) {
                *who = new;
            }
        }
        if let Some(rules) = &mut self.rule_set {
            rules.change_people(change);
        }
        self.tidy_people();
    }

    /// The filter with the names of its people, as `cat` has them, in the place of ids: for what is read outside the library.
    pub fn by_name(&self, cat: &Catalog) -> Filter {
        let mut f = self.clone();
        f.change_people(&mut |who| match who {
            PersonRef::Id(id) => cat.person_name(*id).map(PersonRef::from),
            PersonRef::Name(_) => None,
        });
        f
    }

    /// The filter after the person `from` became the person `to`; `None` when it does not mean `from`.
    pub fn with_person_replaced(&self, from: PersonId, to: PersonId) -> Option<Filter> {
        let mut f = self.clone();
        let mut found = false;
        f.change_people(&mut |who| {
            let theirs = *who == PersonRef::Id(from);
            found |= theirs;
            theirs.then_some(PersonRef::Id(to))
        });
        found.then_some(f)
    }

    /// Everyone the filter means exactly, in its fields and in its rules.
    pub fn people_meant(&self) -> Vec<PersonRef> {
        let mut out: Vec<PersonRef> = self.person.iter().chain(&self.people).cloned().collect();
        if let Some(rules) = &self.rule_set {
            rules.people_meant(&mut out);
        }
        out
    }

    /// Whether the filter holds a person's id, which a reader of a format before 30 does not know.
    pub(crate) fn holds_person_ids(&self) -> bool {
        self.people_meant().iter().any(|who| who.id().is_some())
    }
}

impl Catalog {
    /// Puts the person who has it in the place of each name in `filter`; a name nobody has stays.
    pub fn link_filter(&self, filter: &mut Filter) {
        filter.change_people(&mut |who| match who {
            PersonRef::Name(name) => self.person_named(name).map(PersonRef::Id),
            PersonRef::Id(_) => None,
        });
    }
}

impl People {
    /// Puts a person in the place of each name in a smart album's `rules`, someone new (without faces) for a name nobody
    /// has. Whether anything changed.
    pub(crate) fn link_rules(&mut self, rules: &mut Filter) -> bool {
        let mut linked = false;
        rules.change_people(&mut |who| match who {
            PersonRef::Name(name) if !name.trim().is_empty() => {
                linked = true;
                Some(PersonRef::Id(self.find_or_make(name)))
            }
            _ => None,
        });
        linked
    }
}
