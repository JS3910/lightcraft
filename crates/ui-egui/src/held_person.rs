//! People as the window refers to them: by id, so that what is open on somebody stays with them whatever they are called. A
//! name is only what is shown, or what somebody typed.
//!
//! [`HeldPerson`] is for what lasts longer than a frame (an open page, the way back to one). [`NamedPerson`] is somebody with the
//! name they have now, for what is drawn and what is asked of the engine in the same frame or for the same catalog revision.

use lightcraft_catalog::person_ref::same_person;
use lightcraft_catalog::{Catalog, Person, PersonId, PersonRef};
use lightcraft_engine::PersonMove;
use serde_json::{Value, json};

use crate::LightcraftApp;
use crate::state::Dialog;

/// Someone the window holds on to. [`LightcraftApp::follow_people`] keeps it on the same person: through a rename, which leaves
/// their id as it is, and through a combine with somebody else and its undo.
#[derive(Clone, Debug, PartialEq)]
pub struct HeldPerson {
    /// (a name only while nobody has it)
    who: PersonRef,
    /// Who they were before each combine they went along in, for its undo.
    was: Vec<PersonId>,
}

impl<T: Into<PersonRef>> From<T> for HeldPerson {
    fn from(who: T) -> Self {
        HeldPerson { who: who.into(), was: Vec::new() }
    }
}

impl HeldPerson {
    pub fn who(&self) -> &PersonRef {
        &self.who
    }

    /// Them, with the name they have now.
    pub fn named(&self, cat: &Catalog) -> NamedPerson {
        NamedPerson { id: self.who.id(), name: cat.name_of(&self.who) }
    }

    pub fn is(&self, cat: &Catalog, who: &PersonRef) -> bool {
        same_person(cat, &self.who, who)
    }

    fn follow(&mut self, step: PersonMove) {
        if self.who.id() != Some(step.from) {
            return;
        }
        if !step.back {
            self.was.push(step.from);
        } else if self.was.pop_if(|was| *was == step.to).is_none() {
            // (they were this person before the combine too)
            return;
        }
        self.who = step.to.into();
    }

    /// Somebody may have the name by now.
    fn link(&mut self, cat: &Catalog) {
        if self.who.id().is_none()
            && let Some(id) = cat.person_meant(&self.who)
        {
            self.who = id.into();
        }
    }
}

/// Somebody with the name they have now. Reads as the name.
#[derive(Clone, Debug, PartialEq)]
pub struct NamedPerson {
    /// (none: a name nobody has)
    pub id: Option<PersonId>,
    pub name: String,
}

impl NamedPerson {
    /// Who an answer of the engine names (`{name, personId}`).
    pub fn of_answer(v: &Value) -> Option<Self> {
        Some(NamedPerson { id: v["personId"].as_u64().map(PersonId), name: v["name"].as_str()?.to_string() })
    }

    pub fn who(&self) -> PersonRef {
        self.id.map_or_else(|| self.name.as_str().into(), PersonRef::Id)
    }
}

impl From<&str> for NamedPerson {
    fn from(name: &str) -> Self {
        NamedPerson { id: None, name: name.to_string() }
    }
}

impl From<&Person> for NamedPerson {
    fn from(p: &Person) -> Self {
        NamedPerson { id: p.id, name: p.name.clone() }
    }
}

impl std::ops::Deref for NamedPerson {
    type Target = str;

    fn deref(&self) -> &str {
        &self.name
    }
}

/// `params` of a command with the person it is about: under `id_key` by id, or under `name_key` by a name.
pub(crate) fn with_person(mut params: Value, who: &PersonRef, id_key: &str, name_key: &str) -> Value {
    match who {
        PersonRef::Id(id) => params[id_key] = json!(id),
        PersonRef::Name(name) => params[name_key] = json!(name),
    }
    params
}

/// [`with_person`] for several people: by id, or all by name when somebody among them is only a name.
pub(crate) fn with_people(cat: &Catalog, mut params: Value, people: &[PersonRef], ids_key: &str, names_key: &str) -> Value {
    match people.iter().map(PersonRef::id).collect::<Option<Vec<_>>>() {
        Some(ids) if !ids.is_empty() => params[ids_key] = json!(ids),
        _ => params[names_key] = people.iter().map(|who| cat.name_of(who)).collect(),
    }
    params
}

impl LightcraftApp {
    /// The name of the person whose page is open.
    pub fn person_page_name(&self) -> Option<String> {
        self.ui.person_page.as_ref().map(|p| p.named(&self.session.catalog).name)
    }

    /// Everyone the window holds on to stays the person they are: called around every command and at the start of a frame.
    /// Another library has other people, so nobody is held on to from the last one.
    pub(crate) fn follow_people(&mut self) {
        let library = self.session.library_generation();
        if self.people_library != library {
            self.people_library = library;
            self.forget_people();
        }
        let moves = self.session.take_person_moves();
        let (ui, cat) = (&mut self.ui, &self.session.catalog);
        let trip = ui.people_trip.as_mut().map(|t| [&mut t.person, &mut t.before, &mut t.set]);
        let held = [&mut ui.person_page, &mut ui.last_person]
            .into_iter()
            .chain(ui.person_from.as_mut().map(|(person, _)| person))
            .chain(trip.into_iter().flatten())
            .filter_map(Option::as_mut)
            .chain(ui.card_name.as_mut().map(|edit| &mut edit.person));
        for person in held {
            moves.iter().for_each(|step| person.follow(*step));
            person.link(cat);
        }
    }

    fn forget_people(&mut self) {
        let ui = &mut self.ui;
        ui.person_page = None;
        ui.last_person = None;
        ui.person_from = None;
        ui.people_trip = None;
        ui.card_name = None;
        ui.dragging_person = None;
        if matches!(ui.dialog, Some(Dialog::RenamePerson { .. } | Dialog::CombinePeople { .. } | Dialog::PersonFolder { .. })) {
            ui.dialog = None;
        }
        crate::panels::face_tile::forget_positions(self);
        self.caches.person_page = None;
        if let Some(ctx) = &self.egui_ctx {
            crate::panels::left::forget_people_rows(ctx);
        }
    }
}
