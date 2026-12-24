//! Recognition commands: `faces.index` (embed the faces in the library), `faces.suggest` (who might an unnamed
//! face be?), `faces.person` (one person's faces, and the unnamed faces that look like them), `faces.unnamed` (every
//! unnamed face, the likeliest suggestions first) and `faces.setName` / `faces.nameFaces` (name one face, or many at once, which is
//! what teaches the suggestions). `faces.renamePerson` renames every in-library face of one person, or merges two
//! people when asked.
//!
//! Everything here is a suggestion for the user to confirm; nothing is ever named automatically. All of it is
//! catalog-only (no sidecar is written) and naming is undoable.

use lightcraft_catalog::{Op, Photo};
use serde_json::{Value, json};

use super::filters::PeopleSwap;
use super::person_ref::{by_name, id_of};
use super::{CommandSpec, bad, cmd};
use crate::{Result, Session};

/// A command that takes a person's `name` takes their `personId` instead.
const BY_ID: &[(&str, &str)] = &[("personId", "name")];

/// The `name` parameter of the naming commands: a name, or none (`null`, empty) to clear it.
fn name_param(p: &Value, c: &str) -> Result<Option<String>> {
    name_value(p.get("name"), c)
}

/// A name value as [`name_param`] reads it (`None`: nothing given).
pub(super) fn name_value(v: Option<&Value>, c: &str) -> Result<Option<String>> {
    let name = match v {
        None | Some(Value::Null) => None,
        Some(v) => Some(v.as_str().ok_or_else(|| bad(c, "`name` must be text or null"))?.trim().to_string()).filter(|n| !n.is_empty()),
    };
    if let Some(n) = &name
        && (n.chars().count() > 200 || n.chars().any(char::is_control))
    {
        return Err(bad(c, "a name is at most 200 characters, without control characters"));
    }
    Ok(name)
}

/// Give a face region its name. Naming makes the face yours: a later "Detect Faces" run no longer replaces it. (When the face
/// had rejected that person, the catalog drops the rejection in the same edit: an explicit choice wins.)
fn apply_name(region: &mut lightcraft_meta::Region, name: &Option<String>) {
    region.name = name.clone();
    if name.is_some() && region.description.as_deref().is_some_and(|d| d.starts_with(super::face_detect::MARK)) {
        region.description = None;
    }
}

/// `faces.nameFaces {faces: [{photo, index, name?}], name?}`: name (or clear) many face regions at once, as one undo
/// step: what naming a group of look-alikes does. An entry's own `name` wins; an entry without one takes the top-level
/// `name` (none: clears it). Every name is checked before anything changes. However many faces: the cost grows with their number only.
fn name_faces(s: &mut Session, p: &Value) -> Result<Value> {
    const C: &str = "faces.nameFaces";
    let p = &*by_name(&s.catalog, C, p, BY_ID)?;
    let default = name_param(p, C)?;
    let list = p.get("faces").and_then(Value::as_array).ok_or_else(|| bad(C, "missing `faces`"))?;
    let mut by_photo: std::collections::BTreeMap<u64, Vec<(usize, Option<String>)>> = std::collections::BTreeMap::new();
    for f in list {
        let (Some(photo), Some(index)) =
            (f.get("photo").and_then(Value::as_u64), f.get("index").and_then(Value::as_u64).and_then(|i| usize::try_from(i).ok()))
        else {
            return Err(bad(C, "each face needs a `photo` and an `index`"));
        };
        let name = match f.get("name") {
            Some(own) => name_value(Some(own), C)?,
            None => default.clone(),
        };
        by_photo.entry(photo).or_default().push((index, name));
    }
    let (mut ops, mut named, mut cleared) = (Vec::new(), 0usize, 0usize);
    for (photo, faces) in by_photo {
        let id = lightcraft_catalog::PhotoId(photo);
        let Some(photo) = s.catalog.photo(id) else { continue };
        let mut meta = photo.meta.clone();
        let before = named;
        for (i, name) in faces {
            if let Some(region) = meta.regions.get_mut(i).filter(|r| r.kind == lightcraft_meta::RegionKind::Face) {
                apply_name(region, &name);
                named += 1;
                cleared += usize::from(name.is_none());
            }
        }
        if named > before {
            ops.push(Op::SetMeta { id, meta: Box::new(meta) });
        }
    }
    if ops.is_empty() {
        return Err(bad(C, "none of those faces exist"));
    }
    let photos = ops.len();
    s.commit(if cleared == named { "Clear Face Names" } else { "Name Faces" }, Op::Batch { ops })?;
    s.skip_auto_write = true;
    let (name, person) = named_now(s, default);
    Ok(json!({"named": named, "photos": photos, "name": name, "personId": person}))
}

/// The name a naming command gave as the library spells it, and whose it is.
fn named_now(s: &Session, name: Option<String>) -> (Option<String>, Option<lightcraft_catalog::PersonId>) {
    let person = name.as_deref().and_then(|n| s.catalog.person_named(n));
    (person.and_then(|id| s.catalog.person_name(id)).map(str::to_string).or(name), person)
}

/// `faces.setName {id?, index, name}`: name (or, with `null` or an empty name, un-name) one face region. Naming
/// makes the face yours: a later "Detect Faces" run no longer replaces it.
fn set_name(s: &mut Session, p: &Value) -> Result<Value> {
    const C: &str = "faces.setName";
    let p = &*by_name(&s.catalog, C, p, BY_ID)?;
    let id = super::photo_id(p, C)?.or_else(|| s.active()).ok_or_else(|| bad(C, "no photo"))?;
    let index = p.get("index").and_then(Value::as_u64).and_then(|i| usize::try_from(i).ok()).ok_or_else(|| bad(C, "missing or invalid `index`"))?;
    let name = name_param(p, C)?;
    let mut meta = s.catalog.photo(id).ok_or_else(|| bad(C, "no such photo"))?.meta.clone();
    let region = meta.regions.get_mut(index).ok_or_else(|| bad(C, "no such region"))?;
    apply_name(region, &name);
    s.commit(if name.is_some() { "Name Face" } else { "Clear Face Name" }, Op::SetMeta { id, meta: Box::new(meta) })?;
    s.skip_auto_write = true;
    let (name, person) = named_now(s, name);
    Ok(json!({"id": id.0, "index": index, "name": name, "personId": person}))
}

/// `faces.renamePerson {from, to, merge?}`: give the person `from` the exact name `to`, as one undo step. Names match the
/// People view (trimmed, case-insensitive), and `fromId` / `toId` say the person by id. A `to` that is already someone
/// else is refused unless `merge` is set, and then the two people become one. The sidecar is not touched, and a refusal
/// changes nothing.
///
/// A name nobody has is written in one place and the person keeps their id ([`Op::RenamePerson`]). Otherwise the faces go
/// over to the person who has the name, also when that person has no faces at the moment, with the rejections and the folder.
/// Either way the faces in deleted photos follow, so nothing brings the old name back; the counts are of the library's photos,
/// `photos` also of those where a face rejected the person.
///
/// Filters, smart albums and filter presets that ask for the person ask for the one the faces went to from then on, in the
/// same undo step ([`PeopleSwap`] for what lies outside the catalog).
fn rename_person(s: &mut Session, p: &Value) -> Result<Value> {
    const C: &str = "faces.renamePerson";
    let p = &*by_name(&s.catalog, C, p, &[("fromId", "from"), ("toId", "to")])?;
    let from = match p.get("from") {
        Some(Value::String(v)) => {
            let t = v.trim();
            if t.is_empty() {
                return Err(bad(C, "missing `from`"));
            }
            t.to_string()
        }
        Some(_) => return Err(bad(C, "`from` must be text")),
        None => return Err(bad(C, "missing `from`")),
    };
    let to = match p.get("to") {
        Some(Value::String(v)) => {
            let t = v.trim();
            if t.is_empty() {
                return Err(bad(C, "`to` must be a name"));
            }
            if t.chars().count() > 200 || t.chars().any(char::is_control) {
                return Err(bad(C, "a name is at most 200 characters, without control characters"));
            }
            t.to_string()
        }
        Some(_) => return Err(bad(C, "`to` must be text")),
        None => return Err(bad(C, "missing `to`")),
    };
    let merge = super::bool_or(p, "merge", false);
    let nobody = || bad(C, format!("no person named {from}"));
    let person = s.catalog.person_named(&from).ok_or_else(nobody)?;
    let goes_to = s.catalog.person_named(&to).filter(|id| *id != person);
    let has_faces = |id| s.catalog.photos().any(|ph| ph.in_library() && ph.meta.regions.iter().any(|r| r.person == Some(id)));
    let other = goes_to.is_some_and(has_faces);
    // (someone who has faces keeps the spelling of their name)
    let to = goes_to.filter(|_| other).and_then(|id| s.catalog.person_name(id)).map_or(to, str::to_string);
    let (mut faces, mut photos) = (0usize, 0usize);
    let mut ops = Vec::new();
    for ph in s.catalog.photos().filter(|ph| !ph.local) {
        let theirs = ph.meta.regions.iter().filter(|r| r.person == Some(person)).count();
        let rejects = ph.meta.regions.iter().any(|r| r.kind == lightcraft_meta::RegionKind::Face && r.rejects(person));
        if ph.in_library() {
            faces += theirs;
            photos += usize::from(theirs > 0 || rejects);
        }
        let Some(goes_to) = goes_to.filter(|_| theirs > 0 || rejects) else { continue };
        let mut meta = ph.meta.clone();
        for region in &mut meta.regions {
            if region.person == Some(person) {
                region.name = Some(to.clone());
            }
            // (the catalog keeps each once, and drops a rejection of who the face is now)
            region.rejected.iter_mut().filter(|r| r.id() == Some(person)).for_each(|r| *r = goes_to.into());
        }
        ops.push(Op::SetMeta { id: ph.id, meta: Box::new(meta) });
    }
    if faces == 0 {
        return Err(nobody());
    }
    if s.catalog.person_name(person) == Some(to.as_str()) {
        return Err(bad(C, format!("{to} is already their name")));
    }
    if other && !merge {
        return Err(bad(C, format!("{to} is already another person; pass merge: true to combine them")));
    }
    match goes_to {
        None => ops.push(Op::RenamePerson { id: person, name: to.clone() }),
        Some(goes_to) => ops.extend(super::person_folders::combine_ops(&s.catalog, person, goes_to, other)),
    }
    super::filters::link_people(s);
    let mut swap = None;
    if let Some(goes_to) = goes_to {
        let changed = |a: &lightcraft_catalog::Album| {
            let rules = Box::new(a.smart.as_ref()?.with_person_replaced(person, goes_to)?);
            Some(Op::SetAlbumRules { id: a.id, rules })
        };
        ops.extend(s.catalog.albums().filter_map(changed));
        swap = PeopleSwap::new(s, person, goes_to);
    }
    s.prepare_people_save(&ops)?;
    s.commit(if other { "Merge People" } else { "Rename Person" }, Op::Batch { ops })?;
    s.skip_auto_write = true;
    if let Some(swap) = swap {
        let back = swap.apply(s);
        if let Some(step) = s.undo.last_mut() {
            step.people = Some(back);
        }
    }
    Ok(json!({"faces": faces, "photos": photos, "from": from, "to": to, "personId": id_of(&s.catalog, &to), "merged": other}))
}

/// Most faces `faces.unnamed` lists.
const MAX_UNNAMED: usize = 3000;

/// Whether `scope: "view"` was asked for: the faces of the People view's photos only ([`Session::people_view_photos`]).
/// Without one it is the whole library.
fn wants_view(p: &Value, cmd: &str) -> Result<bool> {
    match p.get("scope") {
        None | Some(Value::Null) => Ok(false),
        Some(v) if v.as_str() == Some("view") => Ok(true),
        Some(v) => Err(bad(cmd, format!("unknown scope {v}: leave it out for the whole library, or \"view\""))),
    }
}

/// How the unnamed faces were laid out.
struct Arranged {
    /// Some faces were put first because the named faces suggest a name for them.
    suggested: bool,
    /// At least two faces without a suggestion were put next to the ones they look like.
    look_alike: bool,
    /// Recognition is on and a model is loaded.
    ready: bool,
    /// The order is still being worked out on a thread of its own: what is listed is the best order there is now.
    ordering: bool,
    /// What is listed is the final order: the last run was for these very faces and named faces (or there is nothing to score).
    complete: bool,
    /// No run is going and the order is not complete: the run was cancelled, died or could not be started. It is not started
    /// again by itself (until a face or a name changes); `restart: true` asks for it.
    stopped: bool,
    /// A name for some faces, when the faces already named say so with confidence: `(photo, index)` to `(name, score)`.
    suggestions: std::collections::HashMap<(u64, usize), (String, f32)>,
    /// What to list, in order: a face or a stack. None: every face as it is.
    entries: Option<Vec<Entry>>,
    /// How many stacks `entries` holds.
    stacks: usize,
    /// The bar two faces had to reach to be stacked, in the last finished run (none before the first).
    bar: Option<f32>,
    /// How many of `entries` come before the boxes without a clear face, which are last (none: all of them), and how many faces
    /// those hold.
    clear: Option<usize>,
    unclear_faces: usize,
    people: SuggestedPeople,
}

/// The suggested people among the unnamed faces ([`suggested_people`]).
struct SuggestedPeople {
    /// The faces of each, the most typical first; the biggest group first. They are not among [`Arranged::entries`].
    groups: Vec<Vec<UnnamedBox>>,
    /// The joining bar, in the last finished run.
    bar: Option<f32>,
    /// Why there is no bar, and so nobody.
    why: Option<&'static str>,
    /// They are still being worked out, or the order is, which comes first.
    gathering: bool,
    /// They are for these very faces and names.
    complete: bool,
    /// Neither: the run was cancelled or died. `restart: true` starts it again.
    stopped: bool,
}

impl SuggestedPeople {
    /// Nobody, for a reason that waiting does not change.
    fn nobody(why: &'static str) -> SuggestedPeople {
        SuggestedPeople { groups: Vec::new(), bar: None, why: Some(why), gathering: false, complete: true, stopped: false }
    }
}

/// An unnamed face as `faces.unnamed` lists it.
#[derive(Clone, Copy)]
struct UnnamedBox {
    photo: u64,
    /// Its region.
    index: usize,
    /// Its own box.
    rect: lightcraft_geom::Rect,
}

/// One entry of the list `faces.unnamed` answers with.
enum Entry {
    Face(UnnamedBox),
    /// Faces that are virtually certain to be the same person (at least two), the most typical first.
    Stack(Vec<UnnamedBox>),
}

/// The unnamed faces of the library, or of the People view's photos, in photo and region order.
fn unnamed_boxes(s: &mut Session, scoped: bool) -> Vec<UnnamedBox> {
    let mut all: Vec<UnnamedBox> = Vec::new();
    let scope: Option<std::collections::HashSet<lightcraft_catalog::PhotoId>> = scoped.then(|| s.people_view_photos().into_iter().collect());
    for ph in s.catalog.photos().filter(|ph| ph.in_library() && scope.as_ref().is_none_or(|v| v.contains(&ph.id))) {
        for (index, r) in ph.meta.regions.iter().enumerate() {
            if r.kind == lightcraft_meta::RegionKind::Face && r.name.is_none() {
                all.push(UnnamedBox { photo: ph.id.0, index, rect: r.rect });
            }
        }
    }
    all.sort_by_key(|f| (f.photo, f.index));
    all
}

/// Whether the call waits until everything is worked out, which a caller that does not say otherwise does.
fn waits(p: &Value, cmd: &str) -> Result<bool> {
    match p.get("wait") {
        None | Some(Value::Null) => Ok(true),
        Some(Value::Bool(b)) => Ok(*b),
        Some(_) => Err(bad(cmd, "`wait` must be true or false")),
    }
}

/// Faces that go together, listed compactly: `[photo, index, x0, y0, x1, y1, view x0, y0, x1, y1]` each (its box, then the box to
/// show it by, as a single face has: a face looks the same in a stack and out of it), not as objects: with 30,000 faces in the
/// stacks listed, the objects were most of what the window's thread waited for.
fn compact(s: &Session, faces: &[UnnamedBox]) -> Vec<Value> {
    let one = |UnnamedBox { photo, index, rect }: &UnnamedBox| {
        let view = s.face_view(lightcraft_catalog::PhotoId(*photo), *rect);
        json!([photo, index, rect.x0, rect.y0, rect.x1, rect.y1, view.x0, view.y0, view.x1, view.y1])
    };
    faces.iter().map(one).collect()
}

/// `faces.suggestedPeople {scope?, wait?: true, restart?: false}`: the groups of at least 20 unnamed faces that seem to be one person
/// nobody has named ([`crate::faces_suggested`]), the biggest first. Those faces are not in `faces.unnamed`. Like the order there
/// they are worked out on a thread of their own, after it.
fn suggested_people(s: &mut Session, p: &Value) -> Result<Value> {
    const C: &str = "faces.suggestedPeople";
    let scoped = wants_view(p, C)?;
    let wait = waits(p, C)?;
    let restart = p.get("restart").and_then(Value::as_bool).unwrap_or(false);
    let mut all = unnamed_boxes(s, scoped);
    let people = imp::arrange_unnamed(s, &mut all, scoped, wait, restart, 1, false)?.people;
    if wait && !people.complete {
        return Err(bad(C, "looking for people to suggest was cancelled or stopped before it finished"));
    }
    Ok(people_json(s, &people))
}

fn people_json(s: &Session, people: &SuggestedPeople) -> Value {
    let person = |faces: &Vec<UnnamedBox>| {
        let first = faces.first()?;
        let view = s.face_view(lightcraft_catalog::PhotoId(first.photo), first.rect);
        Some(json!({
            "count": faces.len(),
            "photo": first.photo,
            "index": first.index,
            "rect": rect_json(&first.rect),
            "view": rect_json(&view),
            "faces": compact(s, faces),
        }))
    };
    json!({
        "people": people.groups.iter().filter_map(person).collect::<Vec<_>>(),
        "joiningBar": people.bar,
        "why": people.why,
        "needs": imp::needs(),
        "gathering": people.gathering,
        "complete": people.complete,
        "stopped": people.stopped,
    })
}

/// `faces.unnamed {limit?: 3000, scope?, wait?: true, restart?: false, stacksFirst?: false, suggestedPeople?: false}`: the faces nobody has named, to be named a group at a time. With recognition
/// running, the faces the named faces recognise come first, the most confident first, each carrying the name they suggest;
/// then the faces that suggest nothing, look-alikes next to each other; then the faces not embedded yet, in photo order. The
/// faces of suggested people ([`suggested_people`]) are not listed; with `suggestedPeople` the answer has those too, as they are
/// at the same moment. With `stacksFirst` every stack comes
/// before any single face, the biggest first, then by the score of its suggestion (those without one after those with one).
/// With `scope: "view"` only the faces in the People view's photos are listed (and counted); what they are suggested
/// still compares against every named face in the library. Scoring runs on a thread of its own; by default the call waits
/// for the complete order, with `wait: false` it answers at once with the best order there is (`ordering` says more is coming;
/// `complete` says the order is final; neither: the run was stopped, `stopped`, and `restart: true` starts it again).
///
/// The boxes without a clear face ([`crate::faces_quality`]) come after all of these, also with a suggestion and with
/// `stacksFirst`, the clearest first; their entries say `last`.
fn unnamed(s: &mut Session, p: &Value) -> Result<Value> {
    let limit = p.get("limit").and_then(Value::as_u64).map_or(MAX_UNNAMED, |n| usize::try_from(n).unwrap_or(MAX_UNNAMED)).clamp(1, MAX_UNNAMED);
    let scoped = wants_view(p, "faces.unnamed")?;
    let mut all = unnamed_boxes(s, scoped);
    let total = all.len();
    let wait = waits(p, "faces.unnamed")?;
    let with_people = p.get("suggestedPeople").and_then(Value::as_bool).unwrap_or(false);
    let restart = p.get("restart").and_then(Value::as_bool).unwrap_or(false);
    let stacks_first = match p.get("stacksFirst") {
        None | Some(Value::Null) => false,
        Some(Value::Bool(b)) => *b,
        Some(_) => return Err(bad("faces.unnamed", "`stacksFirst` must be true or false")),
    };
    let arranged = imp::arrange_unnamed(s, &mut all, scoped, wait, restart, limit, stacks_first)?;
    let mut entries = arranged.entries.unwrap_or_else(|| std::mem::take(&mut all).into_iter().map(Entry::Face).collect());
    entries.truncate(limit);
    let face = |UnnamedBox { photo, index, rect }: &UnnamedBox| {
        let view = s.face_view(lightcraft_catalog::PhotoId(*photo), *rect);
        let suggestion = arranged
            .suggestions
            .get(&(*photo, *index))
            .map(|(name, score)| json!({"name": name, "personId": id_of(&s.catalog, name), "score": score}));
        json!({"photo": photo, "index": index, "rect": rect_json(rect), "view": rect_json(&view), "suggestion": suggestion})
    };
    let mut faces: Vec<Value> = entries
        .iter()
        .map(|e| match e {
            Entry::Face(f) => face(f),
            // a stack is shown by its first face (the most typical); the others are only in `stack.faces`
            Entry::Stack(members) => {
                let mut head = members.first().map_or(Value::Null, face);
                head["stack"] = json!({"count": members.len(), "faces": compact(s, members)});
                head
            }
        })
        .collect();
    for (place, entry) in faces.iter_mut().enumerate() {
        entry["last"] = json!(arranged.clear.is_some_and(|clear| place >= clear));
    }
    let in_people: usize = arranged.people.groups.iter().map(Vec::len).sum();
    let mut out = json!({
        "total": total - in_people,
        "inSuggestedPeople": in_people,
        "last": arranged.unclear_faces,
        "stacks": arranged.stacks,
        "stackBar": arranged.bar,
        "faces": faces,
        "stacksFirst": stacks_first,
        "ordered": arranged.suggested || arranged.look_alike,
        "lookAlike": arranged.look_alike,
        "ready": arranged.ready,
        "ordering": arranged.ordering,
        "complete": arranged.complete,
        "stopped": arranged.stopped,
    });
    if with_people {
        out["suggestedPeople"] = people_json(s, &arranged.people);
    }
    Ok(out)
}

/// What looking for faces that resemble a person found.
struct Similar {
    /// `{photo, index, rect, score}` of unnamed faces, the most alike first.
    items: Vec<serde_json::Value>,
    /// Recognition is on and a model is loaded, so an empty list means "none yet" rather than "not looking".
    ready: bool,
    /// Photos the background scan has still to do.
    pending: usize,
    complete: bool,
    matching: (usize, usize),
    /// While `complete` is false: the faces listed before the last change to the person's faces that are still unnamed look-alikes
    /// and not scored again yet, with the score they had (same shape as `items`, never in it). They have not gone.
    rescoring: Vec<serde_json::Value>,
}

pub(super) fn rect_json(r: &lightcraft_geom::Rect) -> Value {
    json!({"x0": r.x0, "y0": r.y0, "x1": r.x1, "y1": r.y1})
}

/// The Named People cards, most photos first then by name, and how many faces (named or unnamed) are in library
/// photos that `view` leaves out. With `view` the cards cover [`Session::people_view_photos`], else the whole
/// library (and nothing is left out).
fn people_cards(s: &mut Session, view: bool) -> (Vec<lightcraft_catalog::Person>, usize) {
    if !view {
        return (s.catalog.people(), 0);
    }
    let ids = s.people_view_photos();
    let cards = s.catalog.people_among(&ids);
    let inside: std::collections::HashSet<lightcraft_catalog::PhotoId> = ids.into_iter().collect();
    let faces = |ph: &std::sync::Arc<Photo>| ph.meta.regions.iter().filter(|r| r.kind == lightcraft_meta::RegionKind::Face).count();
    let hidden = s.catalog.photos().filter(|ph| ph.in_library() && !inside.contains(&ph.id)).map(faces).sum();
    (cards, hidden)
}

/// `faces.people {scope?, sort?: "photos"}`: the Named People cards as data. `sort: "photos"` puts the people in the most
/// photos first (then by name); `sort: "name"` puts them A to Z, ignoring capitals, as the sidebar's People lists them.
fn people(s: &mut Session, p: &Value) -> Result<Value> {
    let by_name = match p.get("sort") {
        None | Some(Value::Null) => false,
        Some(v) if v == "photos" => false,
        Some(v) if v == "name" => true,
        Some(_) => return Err(bad("faces.people", "`sort` must be \"photos\" or \"name\"")),
    };
    let (mut cards, hidden) = people_cards(s, wants_view(p, "faces.people")?);
    if by_name {
        cards.sort_by_cached_key(|c| (c.name.to_lowercase(), c.name.clone()));
    }
    let people: Vec<Value> =
        cards.iter().map(|c| json!({"personId": c.id, "name": c.name, "photos": c.count, "photo": c.photo.0, "face": rect_json(&c.face)})).collect();
    Ok(json!({"people": people, "hidden": hidden}))
}

/// Most confirmed faces `faces.person` lists.
const MAX_CONFIRMED: usize = 5000;

/// `faces.person {name, more?, scope?, varied?}`: the faces named `name` (case-insensitively) across the library, and, when
/// recognition is running, the unnamed faces that look most like them, to be confirmed one by one. `total` and `inLibrary`
/// count photos, as the person's card does, not faces. With
/// `scope: "view"` the confirmed faces (and `total`) are those in the People view's photos, and More looks in those
/// photos too, except that a person filter naming this same person is ignored for More. More's scores always compare
/// against all of the person's named faces in the library, in scope or not.
fn person(s: &mut Session, p: &Value) -> Result<Value> {
    const C: &str = "faces.person";
    let p = &*by_name(&s.catalog, C, p, BY_ID)?;
    let name = p.get("name").and_then(Value::as_str).map(str::trim).filter(|n| !n.is_empty()).ok_or_else(|| bad(C, "missing `name`"))?;
    let key = name.to_lowercase();
    let limit = p.get("more").and_then(Value::as_u64).map_or(120, |n| usize::try_from(n).unwrap_or(120)).min(1000);
    let view = wants_view(p, C)?;
    let budget = p.get("budgetMs").and_then(Value::as_u64).map(|ms| std::time::Duration::from_millis(ms.clamp(1, 20)));
    // the photos More looks in (none given: the whole library)
    let more_in: Option<Vec<lightcraft_catalog::PhotoId>> = view.then(|| s.people_view_photos_for_more(&key));
    // The UI already holds the confirmed list. Polling the matcher must not rebuild thousands
    // of JSON objects and parse them again on every animation frame.
    if p["moreOnly"] == true {
        let similar = imp::similar(s, &key, name, limit, budget, more_in.as_deref());
        return Ok(
            json!({"more": similar.items, "ready": similar.ready, "pendingPhotos": similar.pending, "complete": similar.complete, "matching": {"done": similar.matching.0, "total": similar.matching.1}, "rescoring": similar.rescoring}),
        );
    }
    let scope: Option<std::collections::HashSet<lightcraft_catalog::PhotoId>> = view.then(|| s.people_view_photos().into_iter().collect());
    let varied = p.get("varied").and_then(Value::as_u64).map_or(0, |n| usize::try_from(n).unwrap_or(MAX_CONFIRMED)).min(MAX_CONFIRMED);
    let (mut shown, mut total, mut confirmed, mut in_library) = (name.to_string(), 0usize, Vec::new(), 0usize);
    // (the counts are of photos, as on the person's card: a photo with two faces of this name counts once)
    for ph in s.catalog.photos().filter(|ph| ph.in_library()) {
        let in_scope = scope.as_ref().is_none_or(|v| v.contains(&ph.id));
        let mut named_here = false;
        for (index, r) in ph.meta.regions.iter().enumerate() {
            let Some(n) = r.name.as_deref().filter(|n| r.kind == lightcraft_meta::RegionKind::Face && n.trim().to_lowercase() == key) else {
                continue;
            };
            named_here = true;
            if !in_scope {
                continue;
            }
            if confirmed.is_empty() {
                shown = n.trim().to_string();
            }
            if confirmed.len() < MAX_CONFIRMED {
                confirmed.push((ph.id, index, r.rect));
            }
        }
        if named_here {
            in_library += 1;
            total += usize::from(in_scope);
        }
    }
    let confirmed: Vec<Value> = imp::varied_first(s, confirmed, varied)
        .into_iter()
        .map(|(photo, index, rect)| json!({"photo": photo.0, "index": index, "rect": rect_json(&rect), "view": rect_json(&s.face_view(photo, rect))}))
        .collect();
    let similar = if in_library > 0 {
        imp::similar(s, &key, name, limit, budget, more_in.as_deref())
    } else {
        Similar { items: Vec::new(), ready: false, pending: 0, complete: true, matching: (0, 0), rescoring: Vec::new() }
    };
    Ok(
        json!({"name": shown, "personId": id_of(&s.catalog, &shown), "total": total, "inLibrary": in_library, "confirmed": confirmed, "more": similar.items, "ready": similar.ready, "pendingPhotos": similar.pending, "complete": similar.complete, "matching": {"done": similar.matching.0, "total": similar.matching.1}, "rescoring": similar.rescoring}),
    )
}

/// `faces.rank {id?, index}`: every named person ranked by how much they look like this one face (best first, `score`
/// is the same similarity `faces.suggest` reports as a candidate's), for the name box. Read-only: it uses what the
/// background scan has embedded and never embeds anything, so a face the scan has not looked at, or recognition being
/// off, gives an empty ranking. The face's own embedding is left out of the gallery.
fn rank_face(s: &mut Session, p: &Value) -> Result<Value> {
    const C: &str = "faces.rank";
    let id = super::photo_id(p, C)?.or_else(|| s.active()).ok_or_else(|| bad(C, "no photo"))?;
    let index = p.get("index").and_then(Value::as_u64).and_then(|i| usize::try_from(i).ok()).ok_or_else(|| bad(C, "missing or invalid `index`"))?;
    let photo = s.catalog.photo(id).ok_or_else(|| bad(C, "no such photo"))?;
    let region = photo.meta.regions.get(index).filter(|r| r.kind == lightcraft_meta::RegionKind::Face).ok_or_else(|| bad(C, "no such face"))?;
    let rect = region.rect;
    let rejected = s.catalog.rejected_names(region);
    let ranking: Vec<Value> = imp::ranking(s, id, index, &rect)
        .into_iter()
        .map(|(name, score, faces)| {
            let no = rejected.iter().any(|r| r.trim().to_lowercase() == name.trim().to_lowercase());
            json!({"name": name, "personId": id_of(&s.catalog, &name), "score": score, "faces": faces, "rejected": no})
        })
        .collect();
    Ok(json!({"photo": id.0, "index": index, "ranking": ranking}))
}

/// What `faces.suspects` shares with the commands here.
#[cfg(not(target_arch = "wasm32"))]
pub(super) use imp::{collect, counting_setting, current_with, enabled_cached, have_run, last_run, pending};

#[cfg(not(target_arch = "wasm32"))]
mod imp {
    use std::sync::Arc;
    use std::time::{Duration, Instant};

    use lightcraft_catalog::{Op, Photo, PhotoId};
    use lightcraft_develop::DevelopSettings;
    use lightcraft_faces::matching;
    use lightcraft_faces::runtime::Embedder;
    use lightcraft_geom::Rect;
    use lightcraft_meta::{Region, RegionKind};
    use serde_json::{Value, json};

    use super::super::bad;
    use super::super::face_detect::{LABEL, MARK};
    use super::super::face_models::{finish_downloads, installed_models, read_settings};
    use super::super::person_ref::id_of;
    use super::Similar;
    use crate::faces_arrange::{Ask, Item, Listed, Settings, fingerprint, rect_bits};
    use crate::faces_library::{LibraryFaces, PhotoFaces, named_key};
    use crate::faces_magnets::{Found, no_handover};
    use crate::faces_setting::{MIN_FACES, MIN_PEOPLE, MIN_UNNAMED, Sample, Why};
    use crate::faces_suggested::WhyNone;
    use crate::faces_worker::{Done, EDGE, Help, Pace, Prepared, Worker, max_workers, process, queued_behind, target_workers};
    use crate::{Result, Session};

    /// Defaults for suggestions, until a model's own threshold is known.
    const DEFAULT_THRESHOLD: f32 = 0.45;
    const DEFAULT_MARGIN: f32 = 0.06;
    /// How long a look at the models folder is trusted by the per-frame `faces.pump`.
    const RECHECK: Duration = Duration::from_secs(1);
    /// How often the background pump writes new embeddings to the cache file (appending is cheap; this keeps it to a few
    /// writes a minute, and a session that ends writes the rest).
    const SAVE_EVERY: Duration = Duration::from_secs(3);

    /// The chosen recognition model, loaded, with the index reset to it when it changed. `fresh` looks at the models
    /// folder again; otherwise a look made in the last second is trusted (the UI asks every frame).
    pub(in crate::cmd) fn current_with(s: &mut Session, cmd: &str, fresh: bool) -> Result<Arc<Embedder>> {
        if !fresh
            && let Some((_, e)) = &s.faces.embedder
            && s.faces.checked.is_some_and(|t| t.elapsed() < RECHECK)
        {
            return Ok(e.clone());
        }
        let dir = s.face_models_dir.clone().ok_or_else(|| bad(cmd, "this build has nowhere to keep face models"))?;
        let id = read_settings(&dir).embedder.ok_or_else(|| bad(cmd, "no recognition model is chosen: add one in Settings > Faces and press Use"))?;
        let installed = installed_models(&dir)
            .into_iter()
            .find(|i| i.manifest.id == id)
            .ok_or_else(|| bad(cmd, "the chosen recognition model is not installed"))?;
        let tag = format!("{id}@{}", installed.manifest.sha256.as_deref().unwrap_or("unknown"));
        s.faces.checked = Some(Instant::now());
        // which photos the detector has searched is kept beside the library (or in memory when it is not on disk)
        let scan_path = s.library.as_ref().filter(|l| l.on_disk).map(|l| l.dir.join("face-scanned.bin"));
        if s.faces.scanned.path() != scan_path.as_deref() {
            s.faces.scanned.reset(scan_path);
        }
        if let Some((have, e)) = &s.faces.embedder
            && *have == tag
        {
            return Ok(e.clone());
        }
        let embedder = Arc::new(Embedder::load(&dir.join(&id).join("model.onnx"), &installed.manifest).map_err(|e| bad(cmd, e.to_string()))?);
        let net = embedder.clone();
        super::super::face_detect::offer_gpu(s, "recognition", move |gpu| net.accelerate(gpu, true).map_err(|e| e.to_string()));
        let dim = match installed.manifest.output {
            lightcraft_faces::OutputSpec::Embedding { dim } => dim as usize,
            _ => return Err(bad(cmd, "the chosen model is not a recognition model")),
        };
        // Clearing the choice unloads the model. Choosing it again can reuse its index,
        // including a session's in-memory entries that have no file to reload them from.
        if s.faces.index.tag != tag || s.faces.index.dim != dim {
            let cache = s.library.as_ref().filter(|l| l.on_disk).map(|l| l.dir.join(format!("face-embeddings-{id}.bin")));
            s.faces.index.reset(&tag, dim, cache);
            let kept = s.library.as_ref().filter(|l| l.on_disk).map(|l| l.dir.join(format!("face-quality-{id}.bin")));
            s.faces.quality.reset(&tag, kept);
            // an error from saving the previous model's index says nothing about this one
            s.faces.last_save_error = None;
        }
        s.faces.reset_scan();
        s.faces.embedder = Some((tag, embedder.clone()));
        Ok(embedder)
    }

    fn current(s: &mut Session, cmd: &str) -> Result<Arc<Embedder>> {
        current_with(s, cmd, true)
    }

    /// Whether the background scan should look for faces in this photo: it is in the library, is not a video (the image
    /// decoders can't read one, [`Photo::is_video`]), has no face regions at all (nothing from XMP, nothing drawn or
    /// named, no earlier detection) and has not been searched yet.
    fn needs_search(s: &Session, photo: &Photo) -> bool {
        photo.in_library()
            && !photo.is_video()
            && !photo.meta.regions.iter().any(|r| r.kind == RegionKind::Face)
            && !s.faces.scanned.contains(photo.id.0)
            && !s.faces.scan_failed.contains(&photo.id.0)
    }

    /// The photo's faces that still need embedding (and, with `search`, the faces to find in it first), with the render job
    /// for its picture. `None` when there is nothing to do.
    fn prepare(s: &mut Session, id: PhotoId, search: bool) -> Option<Prepared> {
        let tag = s.faces.index.tag.clone();
        let photo = s.catalog.photo(id)?.clone();
        if search && !photo.in_library() {
            return None;
        }
        let todo: Vec<Rect> =
            photo.meta.regions.iter().filter(|r| r.kind == RegionKind::Face && s.faces.index.needs(id.0, &r.rect)).map(|r| r.rect).collect();
        // finding faces needs the detector the user may not have downloaded: such a photo is left unsearched, not marked as searched
        let detector = crate::cmd::face_detect::detector(s).ok();
        let detect = search && detector.is_some() && needs_search(s, &photo);
        if todo.is_empty() && !detect {
            return None;
        }
        let job = s.preview_job(id, EDGE, EDGE, false, &DevelopSettings::default())?;
        let preview = s.scan_preview_of(&photo);
        Some(Prepared {
            tag,
            epoch: s.faces.epoch,
            id,
            content: crate::media::content_key(&photo),
            job,
            preview,
            todo,
            measure: Vec::new(),
            detect,
            detector,
        })
    }

    /// The faces the detector found in a photo that had none become its face regions: unnamed, marked as detected (so a
    /// manual Detect Faces replaces them), and not an undo step, since the user did not do this.
    fn add_found(s: &mut Session, id: PhotoId, found: &[Rect]) {
        if found.is_empty() {
            return;
        }
        let Some(photo) = s.catalog.photo(id) else { return };
        // the user (or an import) got there first: leave their faces alone
        if photo.meta.regions.iter().any(|r| r.kind == RegionKind::Face) {
            return;
        }
        let mut meta = photo.meta.clone();
        for rect in found {
            meta.regions.push(Region {
                rect: *rect,
                kind: RegionKind::Face,
                name: None,
                description: Some(format!("{MARK}{LABEL}")),
                ..Default::default()
            });
        }
        let before = s.catalog.revision;
        if s.apply_system(Op::SetMeta { id, meta: Box::new(meta) }).is_ok() {
            s.faces.scan_revisions = s.faces.scan_revisions.wrapping_add(s.catalog.revision.wrapping_sub(before));
            // Only unnamed regions were appended. Preserve any intervening user edit as a stale stamp.
            if let Some((revision, _)) = s.faces.more.lock().job.as_mut().and_then(|job| job.stamp.as_mut())
                && *revision == before
            {
                *revision = s.catalog.revision;
            }
            // regions are not written to XMP, so no sidecar may be rewritten for this
            s.skip_auto_write = true;
        }
    }

    /// Take a finished photo into the index (ignored when it was made for another model or another library, or from
    /// a file the photo no longer has: issue #1524). Returns (embedded, failed).
    fn ingest(s: &mut Session, d: Done) -> (usize, usize) {
        if d.epoch != s.faces.epoch || d.tag != s.faces.index.tag {
            return (0, 0);
        }
        if s.catalog.photo(d.id).is_none_or(|p| !p.in_library() || crate::media::content_key(p) != d.content) {
            return (0, 0);
        }
        if d.detect_wanted {
            match &d.found {
                Some(found) => {
                    s.faces.scanned.insert(d.id.0);
                    add_found(s, d.id, found);
                }
                None => {
                    s.faces.scan_failed.insert(d.id.0);
                }
            }
        }
        let (mut embedded, mut failed) = (0, 0);
        for (rect, v, view) in d.results {
            match v {
                Some(v) if v.len() == s.faces.index.dim => {
                    s.faces.index.insert_with_view(d.id.0, &rect, v, &view);
                    embedded += 1;
                }
                _ => {
                    s.faces.index.skip(d.id.0, &rect);
                    failed += 1;
                }
            }
        }
        for (rect, measured) in d.qualities {
            s.faces.quality.insert(d.id.0, &rect, measured);
        }
        (embedded, failed)
    }

    /// Take in whatever the worker has finished.
    pub(in crate::cmd) fn collect(s: &mut Session) -> (usize, usize) {
        let finished = s.faces.worker.as_ref().map(Worker::finished).unwrap_or_default();
        finished.into_iter().fold((0, 0), |(e, f), d| {
            // A synchronous faces.index may have worked on this photo too. Only the
            // worker that took a slot in this reserve can give it back.
            if d.epoch == s.faces.epoch {
                let busy = if d.only_measured { &mut s.faces.backfill.in_flight } else { &mut s.faces.in_flight };
                busy.remove(&d.id);
            }
            let (de, df) = ingest(s, d);
            (e + de, f + df)
        })
    }

    /// Embed every face region of `id` the index does not have yet, here and now. Returns (embedded, failed).
    fn embed_photo(s: &mut Session, id: PhotoId, e: &Arc<Embedder>) -> Result<(usize, usize)> {
        let Some(job) = prepare(s, id, false) else { return Ok((0, 0)) };
        Ok(ingest(s, process(job, e, Help::default())))
    }

    /// Photos with a face that needs embedding (and, with `search`, photos to look for faces in): those the caller asked
    /// for first; then those of the People view (`view`, see [`Session::people_view_photos`]), the work the user is
    /// looking at; then everything else. Within the view and within the rest the order is the same: those with named faces
    /// (they are the gallery everything else is compared with), then the rest, and last the photos that only need
    /// searching. With an empty `view` that is the order for the whole library.
    pub(in crate::cmd) fn pending(s: &Session, first: &[PhotoId], view: &std::collections::HashSet<PhotoId>, search: bool) -> Vec<PhotoId> {
        let mut out: Vec<(u8, PhotoId)> = Vec::new();
        for p in s.catalog.photos().filter(|p| p.in_library()) {
            let faces: Vec<_> = p.meta.regions.iter().filter(|r| r.kind == RegionKind::Face).collect();
            let embed = faces.iter().any(|r| s.faces.index.needs(p.id.0, &r.rect));
            if embed || (search && needs_search(s, p)) {
                let by_work = if faces.iter().any(|r| r.name.is_some()) {
                    1
                } else if embed {
                    2
                } else {
                    3
                };
                let rank = if first.contains(&p.id) {
                    0
                } else if view.contains(&p.id) {
                    by_work
                } else {
                    by_work + 3
                };
                out.push((rank, p.id));
            }
        }
        out.sort_by_key(|(rank, id)| (*rank, id.0));
        out.into_iter().map(|(_, id)| id).collect()
    }

    pub fn index(s: &mut Session, p: &Value) -> Result<Value> {
        const C: &str = "faces.index";
        let embedder = current(s, C)?;
        collect(s);
        let budget = Duration::from_millis(p.get("budgetMs").and_then(Value::as_u64).unwrap_or(200).min(600_000));
        let first: Vec<PhotoId> = super::super::photo_ids(p, C)?.unwrap_or_default();
        // the photos the grid shows are done before the others, as the background scan does them
        let view: std::collections::HashSet<PhotoId> = s.people_view_photos().into_iter().collect();
        let todo = pending(s, &first, &view, false);
        let started = Instant::now();
        let (mut embedded, mut failed, mut done) = (0, 0, 0);
        for id in &todo {
            // at least one photo per call, so a slow model still makes progress; none when only the status is asked for
            if budget.is_zero() || (done > 0 && started.elapsed() >= budget) {
                break;
            }
            let (e, f) = embed_photo(s, *id, &embedder)?;
            (embedded, failed, done) = (embedded + e, failed + f, done + 1);
        }
        match s.faces.index.save() {
            Ok(()) => s.faces.last_save_error = None,
            Err(e) => {
                let msg = e.to_string();
                log::warn!("could not save the face embeddings: {msg}");
                s.faces.last_save_error = Some(msg);
            }
        }
        save_quality(s);
        Ok(json!({
            "model": s.faces.index.tag,
            "embedded": embedded,
            "failed": failed,
            "photosDone": done,
            "pendingPhotos": todo.len().saturating_sub(done),
            "indexedFaces": s.faces.index.len(),
            "ms": started.elapsed().as_secs_f64() * 1000.0,
            "saveError": s.faces.save_error(),
        }))
    }

    /// Write how clear the faces are to its file. (It is measured again when it is lost, so a failure is only logged.)
    fn save_quality(s: &mut Session) {
        if let Err(e) = s.faces.quality.save() {
            log::warn!("could not save how clear the faces are: {e}");
        }
    }

    /// Seconds since 1970 of an ISO capture time (`2024-09-20T10:48:45…`, any zone suffix ignored): only for telling
    /// shots taken close together, so the zone does not matter.
    fn capture_secs(iso: &str) -> Option<i64> {
        let n = |a: usize, b: usize| iso.get(a..b)?.parse::<i64>().ok();
        let (y, m, d, hh, mm, ss) = (n(0, 4)?, n(5, 7)?, n(8, 10)?, n(11, 13)?, n(14, 16)?, n(17, 19)?);
        if !(1..=12).contains(&m) || !(1..=31).contains(&d) {
            return None;
        }
        // Days since 1970-01-01 (proleptic Gregorian); a day past the month's length rolls over as
        // the old Hinnant arithmetic did.
        let first = chrono::NaiveDate::from_ymd_opt(i32::try_from(y).ok()?, u32::try_from(m).ok()?, 1)?;
        let date = first.checked_add_days(chrono::Days::new(u64::try_from(d - 1).ok()?))?;
        let days = (date - chrono::NaiveDate::from_ymd_opt(1970, 1, 1)?).num_days();
        Some(days * 86_400 + hh * 3600 + mm * 60 + ss)
    }

    /// `faces.evaluate`: leave-one-out over the library's named faces, to see how well recognition works on *your*
    /// photos and which threshold to trust. Each named face in turn is treated as unknown and ranked against the
    /// other named faces, ignoring those from shots taken within `burstSecs` of it (near-duplicates would make
    /// everything look easy). Reports counts only.
    pub fn evaluate(s: &mut Session, p: &Value) -> Result<Value> {
        const C: &str = "faces.evaluate";
        let embedder = current(s, C)?;
        collect(s);
        let burst = p.get("burstSecs").and_then(Value::as_i64).unwrap_or(5).clamp(0, 86_400 * 7);
        let margin = p.get("margin").and_then(Value::as_f64).filter(|v| v.is_finite()).map_or(DEFAULT_MARGIN, |v| v as f32);
        let thresholds: Vec<f32> = p
            .get("thresholds")
            .and_then(Value::as_array)
            .map(|a| a.iter().filter_map(Value::as_f64).filter(|v| v.is_finite()).map(|v| v as f32).take(64).collect())
            .filter(|v: &Vec<f32>| !v.is_empty())
            .unwrap_or_else(|| (4..=16).map(|i| i as f32 * 0.05).collect());
        let budget = Duration::from_millis(p.get("budgetMs").and_then(Value::as_u64).unwrap_or(0).min(3_600_000));
        let started = Instant::now();
        // `scope: "view"` looks only at the People view's photos (see `Session::people_view_photos`)
        let scope: Option<std::collections::HashSet<PhotoId>> = super::wants_view(p, C)?.then(|| s.people_view_photos().into_iter().collect());
        let in_scope = |id: PhotoId| scope.as_ref().is_none_or(|v| v.contains(&id));
        let todo: Vec<PhotoId> = pending(s, &[], &Default::default(), false).into_iter().filter(|id| in_scope(*id)).collect();
        let mut done = 0;
        for id in &todo {
            if started.elapsed() >= budget {
                break;
            }
            embed_photo(s, *id, &embedder)?;
            done += 1;
        }
        // every named face with its embedding, the photo it is in, and when that was taken
        struct Named {
            name: String,
            emb: Arc<[f32]>,
            photo: PhotoId,
            when: Option<i64>,
        }
        let named: Vec<Named> = s
            .catalog
            .photos()
            .filter(|ph| ph.in_library() && in_scope(ph.id))
            .flat_map(|ph| {
                let when = ph.captured.as_deref().and_then(capture_secs);
                ph.meta
                    .regions
                    .iter()
                    .filter(|r| r.kind == RegionKind::Face)
                    .filter_map(|r| Some(Named { name: r.name.clone()?, emb: s.faces.index.get(ph.id.0, &r.rect)?.clone(), photo: ph.id, when }))
                    .collect::<Vec<_>>()
            })
            .collect();
        let near = |a: &Named, b: &Named| a.photo == b.photo || matches!((a.when, b.when), (Some(x), Some(y)) if (x - y).abs() <= burst);
        let mut sweep: Vec<(f32, usize, usize)> = thresholds.iter().map(|t| (*t, 0, 0)).collect();
        let (mut queries, mut top1, mut unmatchable) = (0usize, 0usize, 0usize);
        for q in &named {
            let others: Vec<&Named> = named.iter().filter(|g| !near(q, g)).collect();
            if !others.iter().any(|g| g.name.eq_ignore_ascii_case(&q.name)) {
                unmatchable += 1;
                continue;
            }
            let refs: Vec<(&str, &[f32])> = others.iter().map(|g| (g.name.as_str(), &g.emb[..])).collect();
            let ranked = matching::rank(&q.emb, &refs);
            queries += 1;
            if ranked.first().is_some_and(|r| r.name.eq_ignore_ascii_case(&q.name)) {
                top1 += 1;
            }
            for (t, suggested, correct) in sweep.iter_mut() {
                if let Some(sg) = matching::suggest(&ranked, *t, margin) {
                    *suggested += 1;
                    if sg.name.eq_ignore_ascii_case(&q.name) {
                        *correct += 1;
                    }
                }
            }
        }
        let pct = |n: usize, d: usize| if d == 0 { Value::Null } else { json!((n as f64 / d as f64 * 1000.0).round() / 1000.0) };
        Ok(json!({
            "model": s.faces.index.tag,
            "namedFaces": named.len(),
            "queries": queries,
            "unmatchable": unmatchable,
            "pendingPhotos": todo.len().saturating_sub(done),
            "top1": pct(top1, queries),
            "margin": margin,
            "burstSecs": burst,
            "sweep": sweep.iter().map(|(t, sg, ok)| json!({"threshold": t, "suggested": sg, "correct": ok, "precision": pct(*ok, *sg), "recall": pct(*ok, queries)})).collect::<Vec<_>>(),
        }))
    }

    /// The scan's row in the activity stack: there while `pending` photos are left, its whole the most that were left at
    /// once since the scan last finished (which it returns; 0 when none are left). It can't be stopped from there: the
    /// scan is switched off in Settings.
    fn track(s: &mut Session, pending: u64) -> u64 {
        if pending == 0 {
            s.faces.task = None;
            s.faces.peak = 0;
            return 0;
        }
        s.faces.peak = s.faces.peak.max(pending);
        let task = s.faces.task.get_or_insert_with(|| s.activity.start("faces", "Finding faces", crate::activity::Cancel::No));
        task.progress(s.faces.peak.saturating_sub(pending), s.faces.peak);
        s.faces.peak
    }

    /// What the grid asks for (its source and filters), which the scan's queue is made for.
    fn view_key(s: &Session) -> String {
        s.view_question()
    }

    /// Make the scan's queue again when it ran dry with the catalog changed since, or at once when the grid's source or
    /// filters changed since it was made: the People view's photos that need work come first (named faces first among
    /// them), then the rest as [`pending`] orders them. The photos a worker is busy with are not queued twice.
    fn fill_queue(s: &mut Session) {
        let key = view_key(s);
        let view_changed = s.faces.queue_view.as_ref() != Some(&key);
        let ran_dry = s.faces.in_flight.is_empty() && s.faces.queue.is_empty() && s.faces.queue_stamp != Some(s.catalog.revision);
        if !view_changed && !ran_dry {
            return;
        }
        let view: std::collections::HashSet<PhotoId> = s.people_view_photos().into_iter().collect();
        let mut queue = pending(s, &[], &view, true);
        queue.retain(|id| !s.faces.in_flight.contains(id));
        // the queue is taken from the end, so it is made last first
        queue.reverse();
        s.faces.queue = queue;
        s.faces.queue_stamp = Some(s.catalog.revision);
        s.faces.queue_view = Some(key);
    }

    /// What `faces.pump` answers while the scan is not running. An order of the unnamed faces that was started before
    /// that still finishes, so the answer goes on saying how many have.
    fn inactive(s: &mut Session) -> Value {
        super::super::face_suspects::recognition_off(s);
        json!({"active": false, "ordersDone": s.faces.arrange.ended, "ordering": ordering(s), "saveError": s.faces.save_error()})
    }

    /// Whether a run of the unnamed faces is going, that puts them in order or gathers suggested people from them.
    fn ordering(s: &Session) -> bool {
        s.faces.arrange.is_running() || s.faces.arrange.gathering.is_running()
    }

    /// `faces.pump`: cheap to call every frame. Takes in what the background worker has finished and, when it is idle,
    /// hands it the next photo with faces to embed. Does nothing (and says so) until recognition is switched on in
    /// Settings with a model chosen.
    pub fn pump(s: &mut Session, p: &Value) -> Result<Value> {
        const C: &str = "faces.pump";
        // how hard the scan may work now, from what the user is doing (the app says); nothing new is started while paused,
        // and what is already running finishes
        let pace = Pace::parse(p.get("pace").and_then(Value::as_str));
        let target = target_workers(pace);
        // A host that wakes less often needs more work in reserve between refills. Keep the
        // old 50 ms default for other callers, and bound even an untrusted interval.
        let refill = match p.get("refillMs") {
            None | Some(Value::Null) => 50,
            Some(ms) => ms.as_u64().ok_or_else(|| bad(C, "refillMs must be a non-negative integer"))?.clamp(50, 250),
        };
        let reserve = (target + queued_behind(target)) * refill.div_ceil(50) as usize;
        // a model that has finished downloading is installed and switched on here, whether or not recognition was on
        finish_downloads(s);
        s.faces.arrange.take_in(false);
        s.faces.arrange.gather(&s.activity, false, false);
        let enabled = s.face_models_dir.clone().is_some_and(|d| enabled_cached(s, &d));
        if !enabled {
            if s.faces.task.is_some() || s.faces.backfill.task.is_some() {
                s.faces.reset_scan();
            }
            return Ok(inactive(s));
        }
        if s.faces.retry_at.is_some_and(|t| Instant::now() < t) {
            track(s, 0);
            return Ok(inactive(s));
        }
        let Ok(embedder) = current_with(s, C, false) else {
            // the chosen model is gone or broken: look again in a few seconds, not every frame
            if s.faces.embedder.is_some() || s.faces.task.is_some() {
                s.faces.model_changed();
            }
            s.faces.retry_at = Some(Instant::now() + Duration::from_secs(3));
            return Ok(inactive(s));
        };
        s.faces.retry_at = None;
        let (embedded, _) = collect(s);
        if (s.faces.index.has_unsaved() || s.faces.scanned.has_unsaved() || s.faces.quality.has_unsaved())
            && s.faces.saved_at.is_none_or(|t| t.elapsed() >= SAVE_EVERY)
        {
            match s.faces.index.save() {
                Ok(()) => s.faces.last_save_error = None,
                Err(e) => {
                    let msg = e.to_string();
                    log::warn!("could not save the face embeddings: {msg}");
                    s.faces.last_save_error = Some(msg);
                }
            }
            if let Err(e) = s.faces.scanned.save() {
                log::warn!("could not save the list of searched photos: {e}");
            }
            save_quality(s);
            s.faces.saved_at = Some(Instant::now());
        }
        fill_queue(s);
        super::super::face_quality::list_backfill(s);
        if target > 0 && s.faces.worker.is_none() && !(s.faces.queue.is_empty() && s.faces.backfill.queue.is_empty()) {
            s.faces.worker = Worker::start(max_workers(), s.faces.epoch);
        }
        // A prepared job can share the preview already in memory. The same worker and
        // memory limits govern new decodes, even with a longer refill interval.
        if let Some(w) = &s.faces.worker {
            w.allow(target, pace);
        }
        // the GPU is held back the same way: a light pace leaves it mostly free for the window's own renders
        let (runs, share) = crate::faces_worker::gpu_pace(pace);
        lightcraft_gpu::faces::set_pace(runs, share);
        // File checks for these jobs can wait for the next progress wake. A visible
        // request for the same path will still wake the window as soon as it is ready.
        let prefetch = s.media.availability.for_prefetch();
        let visible = std::mem::replace(&mut s.media.availability, prefetch);
        while target > 0 && s.faces.in_flight.len() < reserve {
            let Some(id) = s.faces.queue.pop() else { break };
            let Some(job) = prepare(s, id, true) else { continue };
            if s.faces.worker.as_ref().is_some_and(|w| w.submit(embedder.clone(), job)) {
                s.faces.in_flight.insert(id);
            } else {
                break;
            }
        }
        // faces that only have to be measured take what the scan leaves of the machine
        super::super::face_quality::feed_backfill(s, &embedder, target);
        s.media.availability = visible;
        let pending = s.faces.queue.len() + s.faces.in_flight.len();
        let peak = track(s, pending as u64);
        if pending + s.faces.backfill.pending() > 0
            && s.faces.queue.is_empty()
            && s.faces.backfill.queue.is_empty()
            && let Some(worker) = &s.faces.worker
        {
            worker.wake_when_done(&s.activity);
        }
        super::super::face_suspects::pump(s);
        let counting = counting_setting(s, &embedder);
        let shown = shown_setting(s, counting);
        let magnets = s.faces.arrange.magnets(counting.model).map_or_else(|| Found::default().print(), Found::print);
        Ok(json!({
            "active": true,
            "inFlight": s.faces.in_flight.len(),
            "pendingPhotos": pending,
            "peak": peak,
            "indexedFaces": s.faces.index.len(),
            "searchedPhotos": s.faces.scanned.len(),
            "measuringPhotos": s.faces.backfill.pending(),
            "qualityRevision": s.faces.quality.generation,
            "workers": target,
            "embedded": embedded,
            "scanRevisions": s.faces.scan_revisions,
            "ordersDone": s.faces.arrange.ended,
            "ordering": ordering(s),
            "suggesting": {"threshold": shown.threshold, "margin": shown.margin, "magnets": format!("{magnets:016x}")},
            "saveError": s.faces.save_error(),
        }))
    }

    /// `faces` ranked against `query` without the people the face rejected (compared like people are).
    fn rank_without(query: &[f32], gallery: &[(&str, &[f32])], rejected: &[String]) -> Vec<matching::Ranked> {
        if rejected.is_empty() {
            return matching::rank(query, gallery);
        }
        let keys: Vec<String> = rejected.iter().map(|r| r.trim().to_lowercase()).collect();
        let kept: Vec<(&str, &[f32])> = gallery.iter().filter(|(n, _)| !keys.contains(&n.trim().to_lowercase())).copied().collect();
        matching::rank(query, &kept)
    }

    /// Everyone named in the library, ranked against the face `index` of photo `id` (`rect`): (name, similarity, faces
    /// compared), best first. Empty while recognition is off or the face is not embedded; nothing is embedded here.
    pub fn ranking(s: &mut Session, id: PhotoId, index: usize, rect: &Rect) -> Vec<(String, f32, usize)> {
        let Some(dir) = s.face_models_dir.clone() else { return Vec::new() };
        if !enabled_cached(s, &dir) {
            return Vec::new();
        }
        let Some(query) = s.faces.index.get(id.0, rect).cloned() else { return Vec::new() };
        let mut gallery: Vec<(String, Arc<[f32]>)> = Vec::new();
        for ph in s.catalog.photos().filter(|ph| ph.in_library()) {
            for (i, r) in ph.meta.regions.iter().enumerate().filter(|(_, r)| r.kind == RegionKind::Face) {
                let Some(name) = r.name.clone() else { continue };
                if (ph.id, i) == (id, index) {
                    continue;
                }
                if let Some(e) = s.faces.index.get(ph.id.0, &r.rect) {
                    gallery.push((name, e.clone()));
                }
            }
        }
        let refs: Vec<(&str, &[f32])> = gallery.iter().map(|(n, e)| (n.as_str(), &e[..])).collect();
        matching::rank(&query, &refs).into_iter().map(|r| (r.name, r.score, r.faces)).collect()
    }

    /// The unnamed faces that look most like the person whose lower-cased name is `key`, best first, at most `limit`: each
    /// is scored like a suggestion (the mean of its two closest faces of theirs) and kept above four fifths of the
    /// model's suggestion bar, since a person looks at these before anything is named. Only faces already embedded can be
    /// found; `ready` says whether recognition is running at all.
    ///
    /// With `scope`, only faces in those photos are candidates; the person's gallery is always all their faces in the library.
    ///
    /// With a `budget` the comparing is left to More's own thread ([`crate::more_worker`]), which goes on after the answer
    /// until the pass is complete; the answer waits for it at most the budget. Without one it is all done before the answer.
    /// `shown` is the name as the page shows it (for the activity row).
    pub fn similar(s: &mut Session, key: &str, shown: &str, limit: usize, budget: Option<Duration>, scope: Option<&[PhotoId]>) -> Similar {
        let none = Similar { items: Vec::new(), ready: false, pending: 0, complete: true, matching: (0, 0), rescoring: Vec::new() };
        let Some(dir) = s.face_models_dir.clone() else { return none };
        if !enabled_cached(s, &dir) {
            return none;
        }
        let Ok(embedder) = current_with(s, "faces.person", false) else { return none };
        let pending = s.faces.queue.len() + s.faces.in_flight.len();
        let stamp = (s.catalog.revision, s.faces.index.generation);
        let more = &s.faces.more;
        let mut slot = more.lock();
        if slot.job.as_ref().is_none_or(|job| job.name != key || job.tag != s.faces.index.tag) {
            // the person before is written to their file (another page, or the same page of another model), beside the window
            crate::more_worker::retire(&mut slot);
            let model = s.faces.index.tag.split('@').next().unwrap_or_default();
            let kept = s.faces.index.path.as_ref().and_then(|p| p.parent()).map(|library| library.join(format!("face-more-{model}")));
            *slot =
                crate::more_worker::Slot::new(crate::person_suggestions::Suggestions::new(key.to_string(), s.faces.index.tag.clone()), kept, shown);
        }
        // other photos to look in are taken up at once, not after the running pass; the faces of the photos left are kept aside
        // with what was compared for them, for a later view
        use std::hash::{Hash, Hasher};
        let scope_sig = scope.map(|ids| {
            let mut h = std::collections::hash_map::DefaultHasher::new();
            ids.hash(&mut h);
            h.finish()
        });
        let in_scope = || scope.map(|ids| ids.iter().map(|id| id.0).collect::<std::collections::HashSet<u64>>());
        if let Some(job) = slot.job.as_mut().filter(|job| job.scope != scope_sig) {
            job.scope = scope_sig;
            job.in_scope = in_scope();
            job.stamp = None;
        }
        let refresh =
            slot.job.as_mut().is_some_and(|job| job.index_edits != s.faces.index.edit_generation || job.refresh_needed(stamp, budget.is_none()));
        if refresh {
            let (gallery, candidates) = more_faces(s, key);
            if std::mem::take(&mut slot.restore)
                && let Some(bytes) = slot.dir.as_deref().and_then(|dir| crate::more_worker::read_file(dir, key))
                && let Some(mut kept) = crate::person_suggestions::Suggestions::decode(&bytes, key, &s.faces.index.tag, &gallery, &candidates)
            {
                kept.scope = scope_sig;
                kept.in_scope = in_scope();
                slot.job = Some(kept);
            }
            if let Some(job) = &mut slot.job {
                job.index_edits = s.faces.index.edit_generation;
                if budget.is_some() {
                    job.refresh_incremental(gallery, candidates, stamp);
                } else {
                    job.refresh(gallery, candidates, stamp);
                }
            }
        }
        match budget {
            None => {
                if let Some(job) = &mut slot.job {
                    job.step(None);
                }
            }
            Some(budget) => {
                if more.kick(&mut slot, &s.activity) {
                    // new work (a confirmation compares one face of theirs with each unnamed face) is waited for, so it is
                    // usually in this answer; a pass already running is only looked at
                    if refresh {
                        drop(slot);
                        more.wait(budget);
                        slot = more.lock();
                    }
                } else if let Some(job) = &mut slot.job {
                    // (no thread: slices on the calling thread; tests can hold them, as a large library leaves a pass)
                    job.step(Some(if more.held() { Duration::ZERO } else { budget }));
                }
            }
        }
        let Some(job) = &slot.job else { return none };
        let bar = embedder.manifest().thresholds.match_cosine.unwrap_or(DEFAULT_THRESHOLD) * 0.8;
        let item = |(face, score): (&crate::person_suggestions::Face, f32)| json!({"photo": face.key.0, "index": face.key.1, "rect": super::rect_json(&face.rect), "view": super::rect_json(&face.view), "score": score});
        let items = job.results(bar, limit).into_iter().map(item).collect();
        let rescoring = job.rescoring(bar, limit).into_iter().map(item).collect();
        Similar { items, ready: true, pending, complete: job.current_complete(), matching: job.progress(), rescoring }
    }

    /// The embedded faces named as the person whose lower-cased name is `key` (their gallery) and the unnamed embedded faces they
    /// may be (not those that rejected them), all of the library's: the job keeps aside those out of its scope.
    fn more_faces(s: &Session, key: &str) -> (Vec<crate::person_suggestions::Face>, Vec<crate::person_suggestions::Face>) {
        let (mut gallery, mut candidates) = (Vec::new(), Vec::new());
        let person = s.catalog.person_named(key);
        for ph in s.catalog.photos().filter(|ph| ph.in_library()) {
            for (index, r) in ph.meta.regions.iter().enumerate().filter(|(_, r)| r.kind == RegionKind::Face) {
                let Some(e) = s.faces.index.get(ph.id.0, &r.rect) else { continue };
                let is_person = r.name.as_deref().is_some_and(|n| n.trim().to_lowercase() == key);
                if r.name.is_some() && !is_person {
                    continue;
                }
                // a face that rejected this person is not offered to them again
                if !is_person && person.is_some_and(|id| r.rejects(id)) {
                    continue;
                }
                let face = crate::person_suggestions::Face {
                    key: (ph.id.0, index),
                    rect: r.rect,
                    view: s.faces.index.view(ph.id.0, &r.rect).unwrap_or(r.rect),
                    embedding: e.clone(),
                };
                if is_person {
                    gallery.push(face);
                } else {
                    candidates.push(face);
                }
            }
        }
        (gallery, candidates)
    }

    /// `faces` (a person's confirmed faces, in the order the catalog lists them) with up to `count` faces that look as different
    /// from each other as possible first (the most typical one first, see [`crate::faces_varied`]), then all the others in the order
    /// they came. With a `count` of 0, or no embeddings, the faces are as they were.
    pub fn varied_first(s: &Session, faces: Vec<(PhotoId, usize, Rect)>, count: usize) -> Vec<(PhotoId, usize, Rect)> {
        if count == 0 {
            return faces;
        }
        let embeddings: Vec<Option<&[f32]>> = faces.iter().map(|(photo, _, rect)| s.faces.index.get(photo.0, rect).map(|e| &e[..])).collect();
        let picks = crate::faces_varied::pick(&embeddings, s.faces.index.dim, count);
        let mut taken = vec![false; faces.len()];
        for i in &picks {
            if let Some(t) = taken.get_mut(*i) {
                *t = true;
            }
        }
        let mut out: Vec<(PhotoId, usize, Rect)> = picks.iter().filter_map(|i| faces.get(*i).copied()).collect();
        out.extend(faces.iter().zip(&taken).filter(|(_, t)| !**t).map(|(f, _)| *f));
        out
    }

    /// The loaded model's own bar and margin: the *counting* setting, and the one suggestions are shown at until another is
    /// worked out from the library ([`shown_setting`]).
    pub(in crate::cmd) fn counting_setting(s: &Session, embedder: &Embedder) -> Settings {
        let threshold = embedder.manifest().thresholds.match_cosine.unwrap_or(DEFAULT_THRESHOLD);
        Settings { model: fingerprint(&s.faces.index.tag), threshold, margin: DEFAULT_MARGIN }
    }

    /// The setting every suggestion is shown at: what the last run worked out, else the model's own. Nothing is started here.
    fn shown_setting(s: &Session, counting: Settings) -> Settings {
        s.faces.arrange.shown(counting.model).map_or(counting, |(shown, _)| shown.settings)
    }

    /// Have the run that `ask` asks for. With `wait` it is started unless its result is there, and waited for. Without, it is
    /// started when no run is going and it was not stopped, and [`crate::faces_arrange::Jobs::take_in`] takes its result in.
    pub(in crate::cmd) fn have_run(s: &mut Session, ask: Ask, wait: bool, cmd: &str) -> Result<()> {
        let sig = ask.sig();
        if !wait {
            let jobs = &mut s.faces.arrange;
            if !jobs.is_running() && !jobs.is_current(sig) && !jobs.was_stopped(sig) {
                jobs.start(&s.activity, ask, false);
            }
            return Ok(());
        }
        let (mut ask, mut started) = (Some(ask), false);
        while !s.faces.arrange.is_current(sig) {
            if s.faces.arrange.is_running() {
                s.faces.arrange.take_in(true);
                // the run this call started ended without a result: its row was cancelled, or its thread died
                if started && !s.faces.arrange.is_current(sig) {
                    return Err(bad(cmd, "comparing the faces was cancelled or stopped before it finished"));
                }
                continue;
            }
            let Some(ask) = ask.take() else {
                return Err(bad(cmd, "comparing the faces did not finish"));
            };
            s.faces.arrange.forget_stop(sig);
            if !s.faces.arrange.start(&s.activity, ask, true) {
                return Err(bad(cmd, "could not start the thread that compares the faces"));
            }
            started = true;
        }
        Ok(())
    }

    /// Have the suggested people of the run `sig` of the unnamed faces, which has finished. With `wait` they are waited for (they are not
    /// there after it only when that was cancelled or failed); without, [`pump`] takes them in.
    fn have_people(s: &mut Session, sig: u64, wait: bool) {
        let jobs = &mut s.faces.arrange;
        if wait {
            jobs.gathering.restart();
        }
        jobs.gather(&s.activity, false, wait);
        while wait && !jobs.gathering.is_current(sig) && jobs.gathering.is_running() {
            jobs.gather(&s.activity, true, true);
        }
    }

    /// Why nobody is suggested, as the commands say it.
    fn why_nobody(why: WhyNone) -> &'static str {
        match why {
            WhyNone::Few(Why::FewUnnamed) => "fewUnnamed",
            WhyNone::Few(_) => "fewNamed",
            WhyNone::NoBar => "noBar",
        }
    }

    /// What a command that reports on the last run goes by.
    pub(in crate::cmd) struct LastRun {
        counting: Settings,
        library: Arc<LibraryFaces>,
        /// There is no unnamed face, so nothing to suggest and no run.
        nothing: bool,
        /// The last run was for the library as it is (or there is nothing).
        complete: bool,
    }

    /// The last run for `cmd`, which has one made when it is needed, unless its `wait` is false. `None` while recognition is off.
    pub(in crate::cmd) fn last_run(s: &mut Session, p: &Value, cmd: &str) -> Result<Option<LastRun>> {
        let wait = match p.get("wait") {
            None | Some(Value::Null) => true,
            Some(Value::Bool(b)) => *b,
            Some(_) => return Err(bad(cmd, "`wait` must be true or false")),
        };
        let on = s.face_models_dir.clone().is_some_and(|dir| enabled_cached(s, &dir));
        let embedder = if on { current_with(s, cmd, false).ok() } else { None };
        let Some(embedder) = embedder else { return Ok(None) };
        collect(s);
        let counting = counting_setting(s, &embedder);
        let library = s.faces.arrange.list(&s.catalog, &s.faces.index);
        s.faces.arrange.take_in(false);
        let nothing = !library.has_unnamed();
        if wait && !nothing && !s.faces.arrange.is_setting_current(counting, &library) {
            let ask = Ask::new(counting, library.clone(), s.faces.arrange.view());
            have_run(s, ask, true, cmd)?;
        }
        let complete = nothing || s.faces.arrange.is_setting_current(counting, &library);
        Ok(Some(LastRun { counting, library, nothing, complete }))
    }

    /// `faces.magnets`: the named faces that are left out of suggesting, each with its person and why.
    pub fn magnets(s: &mut Session, p: &Value) -> Result<Value> {
        let Some(LastRun { counting, nothing, complete, .. }) = last_run(s, p, "faces.magnets")? else {
            return Ok(json!({"ready": false, "complete": false, "likenessLimit": null, "faces": []}));
        };
        let found = s.faces.arrange.magnets(counting.model).filter(|_| !nothing).cloned().unwrap_or_default();
        let faces: Vec<Value> = found
            .magnets
            .iter()
            .filter_map(|m| {
                // (a face that lost its name or its box since the run is none any more)
                let photo = s.catalog.photo(PhotoId(m.at.0)).filter(|p| p.in_library())?;
                let (index, r) = photo.meta.regions.iter().enumerate().find(|(i, _)| named_key(photo, *i) == Some(m.at))?;
                Some(json!({
                    "person": r.name,
                    "personId": r.name.as_deref().map(|n| id_of(&s.catalog, n)),
                    "photo": photo.id.0,
                    "index": index,
                    "rect": super::rect_json(&r.rect),
                    "view": super::rect_json(&s.face_view(photo.id, r.rect)),
                    "suggestions": m.suggestions,
                    "used": m.used,
                    "namedFaces": m.named,
                    "likeness": m.likeness,
                }))
            })
            .collect();
        Ok(json!({"ready": true, "complete": complete, "likenessLimit": found.limit, "faces": faces}))
    }

    /// How much it takes to work out the setting, and the joining bar.
    pub fn needs() -> Value {
        json!({"namedFaces": MIN_FACES, "people": MIN_PEOPLE, "unnamedFaces": MIN_UNNAMED})
    }

    /// `faces.suggestionSetting`: how strict the suggestions are in this library and what that is expected to give.
    pub fn suggestion_setting(s: &mut Session, p: &Value) -> Result<Value> {
        let needs = needs();
        let Some(LastRun { counting, library, nothing, complete }) = last_run(s, p, "faces.suggestionSetting")? else {
            return Ok(json!({"ready": false, "workedOut": false, "why": "recognitionOff", "complete": false, "needs": needs}));
        };
        let found = if nothing {
            let sample = Sample::of(&library.people(), 0);
            let why = sample.enough().err().unwrap_or(Why::FewUnnamed);
            Some((crate::faces_setting::Shown { settings: counting, measured: Err(why) }, sample))
        } else {
            s.faces.arrange.shown(counting.model)
        };
        let settings = found.map_or(counting, |(shown, _)| shown.settings);
        let measured = found.and_then(|(shown, _)| shown.measured.ok());
        let why = match found.map(|(shown, _)| shown.measured) {
            None => Some("notYet"),
            Some(Ok(_)) => None,
            Some(Err(Why::FewNamed)) => Some("fewNamed"),
            Some(Err(Why::FewUnnamed)) => Some("fewUnnamed"),
            Some(Err(Why::NoDifference)) => Some("noDifference"),
        };
        let sample = found.map(|(_, sample)| sample);
        Ok(json!({
            "ready": true,
            "model": s.faces.index.tag,
            "workedOut": measured.is_some(),
            "why": why,
            "complete": complete,
            "threshold": settings.threshold,
            "margin": settings.margin,
            "counting": {"threshold": counting.threshold, "margin": counting.margin},
            "knownShare": measured.map(|m| m.known_share),
            "expectedRight": measured.map(|m| m.right),
            "expectedWrong": measured.map(|m| m.wrong),
            "knownNamedRight": measured.map(|m| m.known_right),
            "knownNamedWrong": measured.map(|m| m.known_wrong),
            "strangersNamed": measured.map(|m| m.strangers_named),
            "atFloor": measured.map(|m| m.at_floor),
            "namedFaces": sample.map(|x| x.faces),
            "people": sample.map(|x| x.people),
            "unnamedFaces": sample.map(|x| x.unnamed),
            "needs": needs,
        }))
    }

    /// Put the unnamed faces `all` in order of confidence: the faces the named faces suggest a name for, most confident first;
    /// then the other embedded faces in look-alike order; then the faces not embedded yet, in photo order.
    ///
    /// Scoring every embedded face against every named person is the expensive part (faces x named faces comparisons), and so
    /// is the look-alike pass over the faces without a suggestion, so neither is done here: they are a run on a thread of
    /// its own ([`crate::faces_arrange::Jobs`]) that scores only what changed since the last one. Here the faces are listed
    /// as the last finished run put them: each keeps the suggestion it was scored at (unless its box or rejections changed
    /// since), the faces not scored yet go with those that have none. With `wait` the run for these very faces is started
    /// if there is none and waited for, so the answer is complete; without it the run is started and the answer says
    /// (`ordering`) that it is not done, and `faces.pump` takes the result in.
    ///
    /// `scoped`: `all` are the faces of some photos only. The setting the suggestions are shown at is worked out from the whole
    /// library all the same. `stacks_first`: every stack before any single face ([`crate::faces_arrange::Jobs::arrange`]).
    pub fn arrange_unnamed(
        s: &mut Session,
        all: &mut Vec<super::UnnamedBox>,
        scoped: bool,
        wait: bool,
        restart: bool,
        limit: usize,
        stacks_first: bool,
    ) -> Result<super::Arranged> {
        let none = |why| super::Arranged {
            suggested: false,
            look_alike: false,
            ready: false,
            ordering: false,
            complete: true,
            stopped: false,
            suggestions: Default::default(),
            entries: None,
            stacks: 0,
            bar: None,
            clear: None,
            unclear_faces: 0,
            people: super::SuggestedPeople::nobody(why),
        };
        let Some(dir) = s.face_models_dir.clone() else { return Ok(none("recognitionOff")) };
        if !enabled_cached(s, &dir) {
            return Ok(none("recognitionOff"));
        }
        let Ok(embedder) = current_with(s, "faces.unnamed", false) else { return Ok(none("recognitionOff")) };
        let settings = counting_setting(s, &embedder);
        let library = s.faces.arrange.list(&s.catalog, &s.faces.index);
        let mut listed: Vec<Listed> = Vec::with_capacity(all.len());
        let mut photos: Vec<u64> = Vec::new();
        let mut here: Option<&PhotoFaces> = None;
        for super::UnnamedBox { photo, index, rect } in all.iter() {
            if photos.last() != Some(photo) {
                photos.push(*photo);
                here = library.photo(*photo);
            }
            let face = here.and_then(|p| p.unnamed.binary_search_by_key(index, |(i, _)| *i).ok().and_then(|i| p.unnamed.get(i)));
            let (ord, stamp) = face.map_or((0, None), |(_, f)| (f.ord, Some(f.stamp)));
            let quality = s.faces.quality.get(*photo, rect);
            listed.push(Listed { photo: *photo, index: *index, rect: rect_bits(rect), ord, stamp, quality });
        }
        // (with no embedded face there is nothing to score or to put next to look-alikes)
        let scoring = listed.iter().any(|l| l.stamp.is_some());
        let ask = Ask::new(settings, library, scoped.then_some(photos));
        let sig = ask.sig();
        s.faces.arrange.take_in(false);
        if restart {
            s.faces.arrange.forget_stop(sig);
            s.faces.arrange.gathering.restart();
        }
        if scoring {
            have_run(s, ask, wait, "faces.unnamed")?;
        }
        have_people(s, sig, wait && scoring);
        let complete = !scoring || s.faces.arrange.is_current(sig);
        let ordering = !complete && s.faces.arrange.is_running();
        // (a run that could not be started is marked stopped for these inputs, so no run and no result is a stop)
        let stopped = !complete && !ordering;
        let mut a = s.faces.arrange.arrange(&listed, limit, stacks_first);
        if !complete && !a.suggestions.is_empty() {
            // the last order may be from before a person was renamed or their last name removed: a name nobody has is not offered
            let names: std::collections::HashSet<String> = s.catalog.people().iter().map(|p| p.name.to_lowercase()).collect();
            a.suggestions.retain(|_, (name, _)| names.contains(&name.to_lowercase()));
        }
        let mut by_place: Vec<Option<super::UnnamedBox>> = all.drain(..).map(Some).collect();
        let mut take = |i: &usize| by_place.get_mut(*i).and_then(Option::take);
        let groups: Vec<Vec<super::UnnamedBox>> = a.people.iter().map(|places| places.iter().filter_map(&mut take).collect()).collect();
        let people = if scoring {
            let jobs = &s.faces.arrange.gathering;
            let found = complete && jobs.is_current(sig);
            let gathering = !found && (ordering || jobs.is_running());
            let why = jobs.why().map_or(Some("notYet"), |why| why.map(why_nobody));
            super::SuggestedPeople { groups, bar: jobs.bar(), why, gathering, complete: found, stopped: !found && !gathering }
        } else {
            super::SuggestedPeople::nobody("fewUnnamed")
        };
        let entries: Vec<super::Entry> = a
            .order
            .iter()
            .filter_map(|item| match item {
                Item::Face(i) => take(i).map(super::Entry::Face),
                Item::Stack(places) => Some(super::Entry::Stack(places.iter().filter_map(&mut take).collect())),
            })
            .collect();
        Ok(super::Arranged {
            suggested: a.suggested,
            look_alike: a.look_alike,
            ready: true,
            ordering,
            complete,
            stopped,
            suggestions: a.suggestions,
            entries: Some(entries),
            stacks: a.stacks,
            bar: a.bar,
            clear: Some(a.clear),
            unclear_faces: a.unclear_faces,
            people,
        })
    }

    /// Whether face recognition is switched on, looked up at most once a second.
    pub(in crate::cmd) fn enabled_cached(s: &mut Session, dir: &std::path::Path) -> bool {
        if let Some((t, on)) = s.faces.enabled_seen
            && t.elapsed() < RECHECK
        {
            return on;
        }
        let on = read_settings(dir).enabled;
        s.faces.enabled_seen = Some((Instant::now(), on));
        on
    }

    pub fn suggest(s: &mut Session, p: &Value) -> Result<Value> {
        const C: &str = "faces.suggest";
        let embedder = current(s, C)?;
        collect(s);
        let targets = s.targets(p)?;
        // the same setting as everywhere else, unless the caller gives one
        let counting = counting_setting(s, &embedder);
        let shown = shown_setting(s, counting);
        // (and without the same named faces)
        let left_out = s.faces.arrange.magnets(counting.model).map(Found::keys).unwrap_or_default();
        let num = |k: &str| p.get(k).and_then(Value::as_f64).filter(|v| v.is_finite()).map(|v| v as f32);
        let threshold = num("threshold").unwrap_or(shown.threshold);
        let margin = num("margin").unwrap_or(shown.margin);
        let own_bars = num("threshold").is_some() || num("margin").is_some();
        // the photos asked about are embedded first, then the named faces they are compared with, within the budget
        let budget = Duration::from_millis(p.get("budgetMs").and_then(Value::as_u64).unwrap_or(1500).min(600_000));
        let started = Instant::now();
        let todo = pending(s, &targets, &Default::default(), false);
        let mut done = 0;
        for id in &todo {
            // a budget of zero only looks at what is already embedded
            if budget.is_zero() || (done > 0 && started.elapsed() >= budget) {
                break;
            }
            embed_photo(s, *id, &embedder)?;
            done += 1;
        }
        let pending_photos: Vec<u64> = todo.iter().skip(done).map(|id| id.0).collect();
        // each named face, and whether it is a magnet
        let gallery: Vec<(String, Arc<[f32]>, bool)> = s
            .catalog
            .photos()
            .filter(|ph| ph.in_library())
            .flat_map(|ph| {
                let any = left_out.iter().any(|at| at.0 == ph.id.0);
                let magnet = |i: usize| any && named_key(ph, i).is_some_and(|at| left_out.contains(&at));
                ph.meta
                    .regions
                    .iter()
                    .enumerate()
                    .filter(|(_, r)| r.kind == RegionKind::Face)
                    .filter_map(|(i, r)| Some((r.name.clone()?, s.faces.index.get(ph.id.0, &r.rect)?.clone(), magnet(i))))
                    .collect::<Vec<_>>()
            })
            .collect();
        let refs: Vec<(&str, &[f32])> = gallery.iter().map(|(n, e, _)| (n.as_str(), &e[..])).collect();
        let without: Vec<(&str, &[f32])> = gallery.iter().filter(|(_, _, magnet)| !magnet).map(|(n, e, _)| (n.as_str(), &e[..])).collect();
        // the faces of a stack are suggested one name together, as the last run did it; when the library changed since (or the caller
        // gives bars to try) each face goes by itself
        let library = s.faces.arrange.list(&s.catalog, &s.faces.index);
        let stacked = !own_bars && s.faces.arrange.is_setting_current(counting, &library);
        let mut photos = Vec::new();
        for id in &targets {
            let Some(photo) = s.catalog.photo(*id) else { continue };
            let here = library.photo(id.0).filter(|_| stacked);
            let mut faces = Vec::new();
            for (index, r) in photo.meta.regions.iter().enumerate().filter(|(_, r)| r.kind == RegionKind::Face && r.name.is_none()) {
                let Some(q) = s.faces.index.get(id.0, &r.rect) else {
                    faces.push(json!({"index": index, "pending": true}));
                    continue;
                };
                let rejected = s.catalog.rejected_names(r);
                let ranked = rank_without(q, &refs, &rejected);
                let face = here.and_then(|p| p.unnamed.iter().find(|(i, _)| *i == index)).map(|(_, f)| f);
                let together = face.and_then(|f| s.faces.arrange.stack_suggestion(&f.key(), f.stamp));
                let mut suggestion = match together {
                    Some(stack) => stack.map(|(name, score)| matching::Suggestion { name: name.to_string(), score, runner_up: None }),
                    None => matching::suggest(&ranked, threshold, margin),
                };
                if together.is_none()
                    && without.len() < refs.len()
                    && let Some(had) = suggestion.take()
                {
                    let now = matching::suggest(&rank_without(q, &without, &rejected), threshold, margin);
                    let same = |a: &matching::Suggestion, b: &matching::Suggestion| a.name.to_lowercase() == b.name.to_lowercase();
                    let name = had.name.clone();
                    suggestion = no_handover(Some(had), now, same).map(|now| matching::Suggestion { name, ..now });
                }
                faces.push(json!({
                    "index": index,
                    "stacked": together.is_some(),
                    "suggestion": suggestion.as_ref().map(|x| json!({"name": x.name, "personId": id_of(&s.catalog, &x.name), "score": x.score, "runnerUp": x.runner_up.as_ref().map(|(n, sc)| json!({"name": n, "personId": id_of(&s.catalog, n), "score": sc}))})),
                    "candidates": ranked.iter().take(3).map(|c| json!({"name": c.name, "personId": id_of(&s.catalog, &c.name), "score": c.score, "faces": c.faces})).collect::<Vec<_>>(),
                }));
            }
            photos.push(json!({"id": id.0, "faces": faces}));
        }
        Ok(
            json!({"model": s.faces.index.tag, "threshold": threshold, "margin": margin, "galleryFaces": gallery.len(), "pendingPhotos": pending_photos, "photos": photos}),
        )
    }
    #[cfg(test)]
    mod tests {
        use super::*;
        use crate::LibrarySource;
        use crate::tests_face_recognize::{install_yunet, region, set_regions, setup, temp, two_photos};

        fn unit(parts: &[(usize, f32)]) -> Vec<f32> {
            let mut v = vec![0.0; 64];
            for (i, x) in parts {
                v[*i] = *x;
            }
            let n = v.iter().map(|x| x * x).sum::<f32>().sqrt();
            v.iter().map(|x| x / n).collect()
        }

        /// A session with a tiny model loaded (so the index has its model's tag).
        fn loaded(name: &str) -> (Session, std::path::PathBuf) {
            let d = temp(name);
            let (mut s, _) = setup(&d, 64);
            s.execute("faces.index", &json!({"budgetMs": 0})).unwrap();
            (s, d)
        }

        fn finished(s: &Session, id: PhotoId, found: Option<Vec<Rect>>, results: Vec<(Rect, Option<Vec<f32>>, Rect)>) -> Done {
            let content = s.catalog.photo(id).map(|p| crate::media::content_key(p)).unwrap_or_default();
            Done {
                tag: s.faces.index.tag.clone(),
                epoch: s.faces.epoch,
                id,
                content,
                results,
                detect_wanted: true,
                found,
                qualities: Vec::new(),
                only_measured: false,
            }
        }

        #[test]
        fn faces_found_by_the_scan_become_unnamed_regions_without_an_undo_step() {
            let (mut s, d) = loaded("found");
            let (a, b) = two_photos(&s);
            set_regions(&mut s, b, vec![region(0.1, Some("Ann"))]);
            let (undo, redo) = (s.undo.len(), s.redo.len());
            let found = region(0.3, None).rect;
            let done = finished(&s, a, Some(vec![found]), vec![(found, Some(unit(&[(0, 1.0)])), found)]);
            assert_eq!(ingest(&mut s, done), (1, 0));
            let regions = &s.catalog.photo(a).unwrap().meta.regions;
            assert_eq!(regions.len(), 1);
            assert!(regions[0].kind == RegionKind::Face && regions[0].name.is_none() && regions[0].rect == found);
            assert!(regions[0].description.as_deref().unwrap().starts_with(MARK), "marked as detected");
            // not something the user did, and its embedding is already there
            assert_eq!((s.undo.len(), s.redo.len()), (undo, redo));
            assert!(s.skip_auto_write, "no sidecar is rewritten for it");
            assert!(s.faces.scanned.contains(a.0) && s.faces.index.contains(a.0, &found));
            // a photo that has faces by now (the user, an import) keeps exactly those
            let other = region(0.6, None).rect;
            let done = finished(&s, b, Some(vec![other]), vec![(other, None, other)]);
            ingest(&mut s, done);
            assert_eq!(s.catalog.photo(b).unwrap().meta.regions.len(), 1);
            assert!(s.faces.scanned.contains(b.0));
            let _ = std::fs::remove_dir_all(&d);
        }

        #[test]
        fn a_photo_that_could_not_be_searched_is_left_alone_for_the_session() {
            let (mut s, d) = loaded("scanfail");
            let (a, _) = two_photos(&s);
            assert!(needs_search(&s, s.catalog.photo(a).unwrap()));
            let done = finished(&s, a, None, vec![]);
            ingest(&mut s, done);
            assert!(!s.faces.scanned.contains(a.0), "not remembered as searched: the file may come back");
            assert!(!needs_search(&s, s.catalog.photo(a).unwrap()), "but not retried on every pass");
            assert!(!pending(&s, &[], &Default::default(), true).contains(&a));
            let _ = std::fs::remove_dir_all(&d);
        }

        /// A video went to the image decoders to be searched for faces and failed, once each launch: it is skipped, as the
        /// grid's thumbnails skip it (issue #2682 is about those).
        #[test]
        fn a_video_is_not_searched_for_faces() {
            let (mut s, d) = loaded("video");
            let (a, _) = two_photos(&s);
            let id = s.catalog.alloc_photo_id();
            let path = d.join("clip.mp4").to_string_lossy().into_owned();
            let clip = Photo::new(id, lightcraft_catalog::Source::File { path }, "clip.mp4", "VIDEO", 1920, 1080, "2026-10-24T00:00:00");
            s.catalog.apply(Op::AddPhoto { photo: Box::new(clip) }).unwrap();
            assert!(needs_search(&s, s.catalog.photo(a).unwrap()), "a photo is searched");
            assert!(!needs_search(&s, s.catalog.photo(id).unwrap()));
            assert!(!pending(&s, &[], &Default::default(), true).contains(&id));
            let _ = std::fs::remove_dir_all(&d);
        }

        #[test]
        fn only_the_background_scan_looks_for_faces_and_only_in_photos_without_any() {
            let (mut s, d) = loaded("search");
            // finding faces needs the detector, which is not bundled; without it the scan only embeds
            let detector = install_yunet(&mut s);
            let (a, b) = two_photos(&s);
            set_regions(&mut s, b, vec![region(0.1, Some("Ann")), region(0.5, None)]);
            // `faces.index` embeds what is boxed; only the scan (search = true) also searches the rest, last
            assert_eq!(pending(&s, &[], &Default::default(), false), vec![b]);
            let scan = pending(&s, &[], &Default::default(), true);
            assert_eq!(scan.first(), Some(&b), "named faces first");
            assert!(scan.contains(&a) && scan.len() > 2, "the unsearched photos follow");
            assert!(prepare(&mut s, a, false).is_none(), "nothing to embed in a photo without boxes");
            if detector {
                assert!(prepare(&mut s, a, true).is_some_and(|p| p.detect && p.todo.is_empty()));
            } else {
                assert!(prepare(&mut s, a, true).is_none(), "no detector: nothing to do, and not marked as searched");
            }
            assert!(prepare(&mut s, b, true).is_some_and(|p| !p.detect && p.todo.len() == 2), "a photo with boxes is not searched");
            // once searched, a photo is not searched again
            s.faces.scanned.insert(a.0);
            assert!(!pending(&s, &[], &Default::default(), true).contains(&a));
            let _ = std::fs::remove_dir_all(&d);
        }

        /// Four photos with faces to embed (`p0` unnamed, `p1` Ann, `p2` unnamed, `p3` Bob) and `p4` that only needs searching.
        fn five_photos(s: &mut Session) -> Vec<PhotoId> {
            let mut ids: Vec<PhotoId> = s.catalog.photos().map(|p| p.id).collect();
            ids.sort();
            set_regions(s, ids[0], vec![region(0.1, None)]);
            set_regions(s, ids[1], vec![region(0.1, Some("Ann"))]);
            set_regions(s, ids[2], vec![region(0.1, None)]);
            set_regions(s, ids[3], vec![region(0.1, Some("Bob"))]);
            ids.truncate(5);
            ids
        }

        fn album_of(s: &mut Session, name: &str, photos: &[PhotoId]) -> LibrarySource {
            let id = s.execute("album.create", &json!({"name": name})).unwrap()["id"].as_u64().unwrap();
            let ids: Vec<u64> = photos.iter().map(|p| p.0).collect();
            s.execute("album.addPhotos", &json!({"id": id, "ids": ids})).unwrap();
            LibrarySource::Album(lightcraft_catalog::AlbumId(id))
        }

        /// The queue in the order the scan takes it.
        fn next_up(s: &Session) -> Vec<PhotoId> {
            s.faces.queue.iter().rev().copied().collect()
        }

        #[test]
        fn the_scan_does_the_photos_of_the_view_first_those_with_named_faces_first_among_them() {
            let (mut s, d) = loaded("scan-view");
            let p = five_photos(&mut s);
            // no source narrowing: today's order, named faces first, then the rest, then the photos that only need searching
            fill_queue(&mut s);
            assert_eq!(&next_up(&s)[..4], &[p[1], p[3], p[0], p[2]]);
            // an album of the unnamed p2, Bob's p3 and the search-only p4: they come first, p3 before p2 before p4,
            // then everything else as before
            let album = album_of(&mut s, "Set", &[p[2], p[3], p[4]]);
            s.source = album;
            fill_queue(&mut s);
            let queue = next_up(&s);
            assert_eq!(&queue[..5], &[p[3], p[2], p[4], p[1], p[0]], "{queue:?}");
            assert!(queue.len() > 5, "the other photos that need searching follow");
            let _ = std::fs::remove_dir_all(&d);
        }

        #[test]
        fn the_next_fill_after_a_source_or_filter_change_follows_the_new_photos() {
            let (mut s, d) = loaded("scan-view-change");
            let p = five_photos(&mut s);
            let first = album_of(&mut s, "First", &[p[2]]);
            let second = album_of(&mut s, "Second", &[p[0]]);
            s.source = first;
            fill_queue(&mut s);
            assert_eq!(next_up(&s).first(), Some(&p[2]));
            // the queue is not empty and nothing else changed: it is left alone
            let before = next_up(&s);
            s.faces.queue.pop();
            fill_queue(&mut s);
            assert_eq!(next_up(&s).len(), before.len() - 1, "not made again while the grid asks the same");
            // the grid asks for something else: the queue is made again at once
            s.source = second;
            fill_queue(&mut s);
            assert_eq!(next_up(&s).first(), Some(&p[0]));
            // so does a filter: only Ann's photo is shown now
            s.source = LibrarySource::All;
            s.filter.person = Some("Ann".into());
            fill_queue(&mut s);
            assert_eq!(next_up(&s).first(), Some(&p[1]));
            // a photo a worker is busy with is not queued again
            s.faces.in_flight.insert(p[1]);
            s.filter.person = Some("Bob".into());
            fill_queue(&mut s);
            assert!(next_up(&s).contains(&p[3]) && !next_up(&s).contains(&p[1]));
            let _ = std::fs::remove_dir_all(&d);
        }

        #[test]
        fn opening_another_library_forgets_the_old_ones_faces() {
            let (mut s, d) = loaded("newlib");
            let (a, _) = two_photos(&s);
            let rect = region(0.2, None).rect;
            s.faces.index.insert(a.0, &rect, unit(&[(0, 1.0)]));
            s.faces.scanned.insert(a.0);
            let epoch = s.faces.epoch;
            let old = finished(&s, a, Some(vec![rect]), vec![(rect, Some(unit(&[(1, 1.0)])), rect)]);
            s.open_library(d.join("second"), true).unwrap();
            assert_eq!((s.faces.index.len(), s.faces.scanned.len(), s.faces.queue.len(), s.faces.in_flight.len()), (0, 0, 0, 0));
            assert!(s.faces.epoch != epoch && s.faces.embedder.is_none());
            // a worker that was still busy with the old library cannot put its faces into the new one
            assert_eq!(ingest(&mut s, old), (0, 0));
            assert!(s.faces.index.len() == 0 && !s.faces.scanned.contains(a.0));
            let _ = std::fs::remove_dir_all(&d);
        }

        /// Issue #5392: a content update that keeps the photo's content hash (Convert to DNG records the DNG's size) is no
        /// new file: the faces embedded from it and the record that it was searched stay, so faces the user deleted
        /// don't come back.
        #[test]
        fn a_content_update_with_the_same_hash_keeps_the_faces() {
            let (mut s, d) = loaded("same-content");
            let (a, _) = two_photos(&s);
            // the photo's content hash on record, as an import from a file gives it
            let p = s.catalog.photo(a).unwrap().clone();
            let hashed = Op::SetContent {
                id: a,
                width: p.width,
                height: p.height,
                file_size: p.file_size,
                content_hash: Some("raw".into()),
                preview_only: p.preview_only.clone(),
                preview_checked: p.preview_checked.clone(),
            };
            s.catalog.apply(hashed).unwrap();
            let rect = region(0.2, None).rect;
            s.faces.index.insert(a.0, &rect, unit(&[(0, 1.0)]));
            s.faces.scanned.insert(a.0);
            let p = s.catalog.photo(a).unwrap().clone();
            let resized = Op::SetContent {
                id: a,
                width: p.width,
                height: p.height,
                file_size: p.file_size + 1000,
                content_hash: p.content_hash.clone(),
                preview_only: p.preview_only.clone(),
                preview_checked: p.preview_checked.clone(),
            };
            s.commit("Convert 1 Photo to DNG", resized).unwrap();
            assert!(s.faces.index.get(a.0, &rect).is_some() && s.faces.scanned.contains(a.0), "the faces stay");
            assert!(!needs_search(&s, s.catalog.photo(a).unwrap()), "the photo isn't searched again");
            let _ = std::fs::remove_dir_all(&d);
        }

        /// A Reload that finds the file replaced (an outside edit) gives the photo other pixels: what a worker made from
        /// the old file is dropped when it comes back, the faces already embedded from it are forgotten and the photo is
        /// searched again (issue #1524).
        #[test]
        fn faces_made_from_a_replaced_file_are_dropped() {
            let (mut s, d) = loaded("replaced");
            let (a, b) = two_photos(&s);
            let rect = region(0.2, None).rect;
            s.faces.index.insert(a.0, &rect, unit(&[(0, 1.0)]));
            s.faces.scanned.insert(a.0);
            s.faces.index.insert(b.0, &rect, unit(&[(1, 1.0)]));
            s.faces.scanned.insert(b.0);
            let old = finished(&s, a, Some(vec![rect]), vec![(rect, Some(unit(&[(2, 1.0)])), rect)]);
            let (width, height) = s.catalog.photo(a).map(|p| (p.width, p.height)).unwrap();
            let replace = Op::SetContent {
                id: a,
                width,
                height,
                file_size: 1234,
                content_hash: Some("edited".into()),
                preview_only: None,
                preview_checked: String::new(),
            };
            s.commit("Reload Changed Files", replace).unwrap();
            assert!(s.faces.index.get(a.0, &rect).is_none() && !s.faces.scanned.contains(a.0), "the old file's faces are forgotten");
            assert!(needs_search(&s, s.catalog.photo(a).unwrap()), "and the photo is searched again");
            assert!(s.faces.index.get(b.0, &rect).is_some() && s.faces.scanned.contains(b.0), "other photos keep theirs");
            assert_eq!(ingest(&mut s, old), (0, 0), "a result made from the old file is dropped");
            assert!(s.catalog.photo(a).unwrap().meta.regions.is_empty() && !s.faces.scanned.contains(a.0));
            // what is made from the new file is taken in
            let new = finished(&s, a, Some(vec![rect]), vec![(rect, Some(unit(&[(3, 1.0)])), rect)]);
            assert_eq!(ingest(&mut s, new), (1, 0));
            assert!(s.faces.scanned.contains(a.0) && s.faces.index.get(a.0, &rect).is_some());
            let _ = std::fs::remove_dir_all(&d);
        }

        #[test]
        fn the_unnamed_faces_that_look_like_a_person_come_best_first() {
            let (mut s, d) = loaded("similar");
            let (a, b) = two_photos(&s);
            let c = s.catalog.photos().map(|p| p.id).find(|id| *id != a && *id != b).unwrap();
            set_regions(&mut s, a, vec![region(0.1, Some("Ann")), region(0.5, Some("Bob"))]);
            set_regions(&mut s, b, vec![region(0.1, None), region(0.5, None)]);
            set_regions(&mut s, c, vec![region(0.3, None)]);
            let put = |s: &mut Session, id: PhotoId, x: f64, v: Vec<f32>| s.faces.index.insert(id.0, &region(x, None).rect, v);
            put(&mut s, a, 0.1, unit(&[(0, 1.0)])); // Ann
            put(&mut s, a, 0.5, unit(&[(1, 1.0)])); // Bob
            put(&mut s, b, 0.1, unit(&[(0, 0.95), (1, 0.05)])); // looks just like Ann
            put(&mut s, b, 0.5, unit(&[(1, 1.0)])); // looks like Bob, not Ann
            put(&mut s, c, 0.3, unit(&[(0, 0.8), (1, 0.6)])); // somewhat like Ann
            let r = similar(&mut s, "ann", "Ann", 10, None, None);
            assert!(r.ready);
            let found: Vec<(u64, u64)> = r.items.iter().map(|i| (i["photo"].as_u64().unwrap(), i["index"].as_u64().unwrap())).collect();
            assert_eq!(found, vec![(b.0, 0), (c.0, 0)], "best first; the face that looks like Bob is left out");
            assert!(r.items[0]["score"].as_f64().unwrap() > r.items[1]["score"].as_f64().unwrap());
            assert_eq!(similar(&mut s, "ann", "Ann", 1, None, None).items.len(), 1, "capped");
            assert!(similar(&mut s, "nobody", "Nobody", 10, None, None).items.is_empty());
            let _ = std::fs::remove_dir_all(&d);
        }

        /// Ann's confirmed faces as `faces.person` lists them, as (photo, region) pairs.
        fn confirmed(s: &mut Session, p: Value) -> Vec<(u64, u64)> {
            let r = s.execute("faces.person", &p).unwrap();
            r["confirmed"].as_array().unwrap().iter().map(|f| (f["photo"].as_u64().unwrap(), f["index"].as_u64().unwrap())).collect()
        }

        #[test]
        fn a_persons_confirmed_faces_start_with_the_varied_picks_then_the_rest_as_before() {
            let (mut s, d) = loaded("varied");
            let (a, _) = two_photos(&s);
            // eight faces of Ann in one photo, in three looks: regions 0 to 3 alike, 4 and 5 alike, 6 on its own, 7 not embedded
            let xs = [0.0, 0.05, 0.1, 0.15, 0.3, 0.35, 0.5, 0.7];
            set_regions(&mut s, a, xs.iter().map(|x| region(*x, Some("Ann"))).collect());
            let looks = [0, 0, 0, 0, 1, 1, 2];
            for (i, look) in looks.iter().enumerate() {
                s.faces.index.insert(a.0, &region(xs[i], None).rect, unit(&[(*look, 1.0), (7, 0.01 * i as f32)]));
            }
            let today: Vec<(u64, u64)> = (0..8).map(|i| (a.0, i)).collect();
            assert_eq!(confirmed(&mut s, json!({"name": "Ann"})), today, "without `varied` the list is as it was");
            let all = confirmed(&mut s, json!({"name": "Ann", "varied": 3}));
            let look_of = |(_, i): (u64, u64)| looks[i as usize];
            let mut firsts: Vec<usize> = all[..3].iter().map(|f| look_of(*f)).collect();
            assert_eq!(look_of(all[0]), 0, "the most typical face first: {all:?}");
            firsts.sort_unstable();
            assert_eq!(firsts, [0, 1, 2], "then the least alike: one of each look: {all:?}");
            assert_eq!(all.len(), 8, "every face is listed once");
            assert!(all[3..].windows(2).all(|w| w[0].1 < w[1].1), "the rest in today's order: {all:?}");
            let mut sorted = all.clone();
            sorted.sort_unstable();
            assert_eq!(sorted, today);
            // more picks than faces with an embedding: the face without one comes last
            let many = confirmed(&mut s, json!({"name": "Ann", "varied": 500}));
            assert_eq!(many.last(), Some(&(a.0, 7)), "a face without an embedding after the embedded ones: {many:?}");
            assert_eq!(many.len(), 8);
            let _ = std::fs::remove_dir_all(&d);
        }
    }
}

#[cfg(target_arch = "wasm32")]
mod imp {
    use serde_json::Value;

    use super::super::bad;
    use crate::{Result, Session};

    pub fn index(_: &mut Session, _: &Value) -> Result<Value> {
        Err(bad("faces.index", "this build cannot run face recognition"))
    }

    pub fn suggest(_: &mut Session, _: &Value) -> Result<Value> {
        Err(bad("faces.suggest", "this build cannot run face recognition"))
    }

    pub fn evaluate(_: &mut Session, _: &Value) -> Result<Value> {
        Err(bad("faces.evaluate", "this build cannot run face recognition"))
    }

    pub fn needs() -> Value {
        Value::Null
    }

    pub fn magnets(_: &mut Session, _: &Value) -> Result<Value> {
        Err(bad("faces.magnets", "this build cannot run face recognition"))
    }

    pub fn suggestion_setting(_: &mut Session, _: &Value) -> Result<Value> {
        Err(bad("faces.suggestionSetting", "this build cannot run face recognition"))
    }

    pub fn pump(_: &mut Session, _: &Value) -> Result<Value> {
        Ok(serde_json::json!({"active": false}))
    }

    pub fn ranking(_: &mut Session, _: lightcraft_catalog::PhotoId, _: usize, _: &lightcraft_geom::Rect) -> Vec<(String, f32, usize)> {
        Vec::new()
    }

    pub fn similar(
        _: &mut Session,
        _: &str,
        _: &str,
        _: usize,
        _: Option<std::time::Duration>,
        _: Option<&[lightcraft_catalog::PhotoId]>,
    ) -> super::Similar {
        super::Similar { items: Vec::new(), ready: false, pending: 0, complete: true, matching: (0, 0), rescoring: Vec::new() }
    }

    pub fn varied_first(
        _: &Session,
        faces: Vec<(lightcraft_catalog::PhotoId, usize, lightcraft_geom::Rect)>,
        _: usize,
    ) -> Vec<(lightcraft_catalog::PhotoId, usize, lightcraft_geom::Rect)> {
        faces
    }

    pub fn arrange_unnamed(_: &mut Session, _: &mut Vec<super::UnnamedBox>, _: bool, _: bool, _: bool, _: usize, _: bool) -> Result<super::Arranged> {
        Ok(super::Arranged {
            suggested: false,
            look_alike: false,
            ready: false,
            ordering: false,
            complete: true,
            stopped: false,
            suggestions: Default::default(),
            entries: None,
            stacks: 0,
            bar: None,
            clear: None,
            unclear_faces: 0,
            people: super::SuggestedPeople::nobody("recognitionOff"),
        })
    }
}

pub fn specs() -> Vec<CommandSpec> {
    vec![
        cmd!(
            "faces.index",
            "Index Faces",
            [],
            None,
            "{budgetMs?: 200, ids?: [photo ids to do first]} → {embedded, photosDone, pendingPhotos, indexedFaces, ms, saveError} — embed the faces in the library with the chosen recognition model, as many photos as fit in the time (at least one), the photos the grid shows first; call again until `pendingPhotos` is 0. `saveError` is why the embeddings could not be written to the cache file, or that the cache file could not be loaded (else null). `budgetMs: 0` only reports",
            super::always,
            imp::index
        ),
        cmd!(
            "faces.suggest",
            "Suggest Names for Faces",
            [],
            None,
            "{ids?, threshold?, margin?, budgetMs?} → {threshold, margin, photos: [{id, faces: [{index, stacked, suggestion: {name, personId, score, runnerUp} | null, candidates: [{name, personId, score}]}]}]} — who the unnamed faces in these photos might be, from the faces already named in the library. Without `threshold` and `margin` it uses the setting all suggestions are shown at (`faces.suggestionSetting`; the model's own until one has been worked out, which this never starts). Magnet faces (`faces.magnets`, as the last run found them) are left out: a face keeps the suggestion it has with every named face when it still gets that one without them (`score` and `runnerUp` are then without them), else it gets none, never another name; `candidates` are ranked by every named face. A face that the last run of the Unnamed faces put in a stack (`faces.unnamed`) has the suggestion of the whole stack, or null like the rest of it (`stacked: true`; `score` is then the stack's, there is no `runnerUp`, and `candidates` are still the face's own); it goes by itself (`stacked: false`) when the library changed since that run, until the next, and when `threshold` or `margin` is given. Only suggestions: nothing is named",
            super::always,
            imp::suggest
        ),
        cmd!(
            query "faces.pump",
            "Index Faces in the Background",
            [],
            None,
            "{pace?: pause | light | normal | full, refillMs?: 50} → {active, inFlight, pendingPhotos, indexedFaces, searchedPhotos, workers, embedded, scanRevisions, ordersDone, ordering, suggesting: {threshold, margin, magnets}, measuringPhotos, qualityRevision, saveError} — collects finished photos and queues work until the next call (refillMs defaults to 50 and is limited to 50–250 ms). Pace limits simultaneous decodes (none when paused, one when light, half the machine's threads when normal, four fifths when full). It also takes in the order of the unnamed faces (`ordersDone` counts the finished ones, so ask `faces.unnamed` again when it changes; the suggested people of `faces.suggestedPeople` too; `ordering` says one is being worked out); `suggesting` is the setting suggestions are shown at now (`faces.suggestionSetting`), and its `magnets` is another text when other faces are left out of suggesting (`faces.magnets`); `scanRevisions` is how many of the catalog's revisions were the scan adding faces. When the scan has nothing left to do it also measures how clear the faces are that were embedded before that was measured, without embedding them again (`faces.quality`): `measuringPhotos` photos are left (not part of `pendingPhotos`), and `qualityRevision` moves when faces were measured, so ask `faces.unnamed` again. Inactive (only `active`, `ordersDone`, `ordering` and `saveError`) until face recognition is on in Settings with a model chosen; `saveError` is why the embeddings could not be written to the cache file, or that the cache file could not be loaded (else null)",
            super::always,
            imp::pump
        ),
        cmd!(
            "faces.evaluate",
            "Evaluate Face Recognition",
            [],
            None,
            "{budgetMs?: 0, burstSecs?: 5, margin?, thresholds?: [..], scope?: \"view\"} → {queries, top1, sweep: [{threshold, suggested, correct, precision, recall}]} — leave-one-out over your named faces: each is ranked against the others (ignoring shots within burstSecs of it) to show how well the chosen model recognises people in *your* photos and which threshold to trust. Faces not yet embedded are done within budgetMs (`faces.index` does them all); counts only",
            super::always,
            imp::evaluate
        ),
        cmd!(
            query "faces.suggestionSetting",
            "How Strict Name Suggestions Are",
            [],
            None,
            "{wait?: true} → {ready, model, workedOut, why, complete, threshold, margin, counting: {threshold, margin}, knownShare, expectedRight, expectedWrong, knownNamedRight, knownNamedWrong, strangersNamed, atFloor, namedFaces, people, unnamedFaces, needs: {namedFaces, people, unnamedFaces}} — the setting all suggestions are shown at (the loupe, the Unnamed faces and their stacks, the name box): a face is suggested the person it looks most like when that person scores at least `threshold` and at least `margin` more than the next one. `workedOut: true`: it was worked out from this library, as the setting with the most right names less a tenth of the wrong ones expected among the unnamed faces. Then `knownShare` is the estimated part of the unnamed faces that belongs to someone named (0 to 1), `expectedRight` and `expectedWrong` are how many of the `unnamedFaces` are expected to be suggested the right name and a wrong one, and `knownNamedRight`, `knownNamedWrong` and `strangersNamed` are what the named faces showed when each was hidden in turn (the parts of known faces given the right name and a wrong one, and of strangers given a name). The setting is never stricter than the one with the most right names among those that name at most 1 in 100 strangers, since the known share can come out too low: `atFloor` says that this limit applies. `workedOut: false`: it is the model's own setting, and `why` says why: `fewNamed` or `fewUnnamed` (less than `needs`: `namedFaces` and `people` count people named in two photos or more, with their faces), `noDifference` (known faces get names no more often than strangers), `notYet` (no run has finished) or `recognitionOff` (`ready` is false). `counting` is always the model's own setting. The whole library counts, whatever the People view shows. It is worked out in the run that puts the Unnamed faces in order (the `faceOrder` row in `activity.list`), and again when named faces, rejected names, embeddings or the library's photos change; by default the call has that run made when it is needed and waits for it, with `wait: false` it starts nothing and reports the last one (`complete` says whether it is for the library as it is now)",
            super::always,
            imp::suggestion_setting
        ),
        cmd!(
            query "faces.magnets",
            "Faces Left Out of Suggesting",
            [],
            None,
            "{wait?: true} → {ready, complete, likenessLimit, faces: [{person, personId, photo, index, rect, view, suggestions, used, namedFaces, likeness}]} — the magnet faces: named faces that attract strangers, and so are not used for suggesting names (the Unnamed faces, their stacks, the loupe, the name box). They keep their name and their place on the person's page, and More and `faces.rank` go by them as before. A face is one when all of this holds at the model's own bar and margin (`counting` in `faces.suggestionSetting`), over the unnamed faces of the whole library: its person has at least 20 suggestions (`suggestions`); it is one of the two closest faces in at least 20 % of them (`used`); that is at least 5 times an even share (2 divided by `namedFaces`, their named faces); and it is unlike its own person: its similarity to the mean of their other named faces (`likeness`) is at most `likenessLimit`, which the 6 % of all named faces least like their own person are under (null: too few named faces to say, so there are no magnets). The search is repeated without the ones found until it finds no more; the numbers of each face are those of the round that found it. An unnamed face whose best or second-best person relied on a magnet keeps the suggestion it had if it still gets that one, else it gets none. Nothing is stored: they are worked out in the run that puts the Unnamed faces in order, so naming the face as someone else, clearing its name or removing its box ends it at the next run. By default the call has that run made when it is needed and waits for it; with `wait: false` it starts nothing and reports the last one (`complete` says whether it is for the library as it is now). `ready` is false while recognition is off",
            super::always,
            imp::magnets
        ),
        cmd!(
            query "faces.unnamed",
            "Unnamed Faces",
            [],
            None,
            "{limit?: 3000, scope?: \"view\", wait?: true, restart?: false, stacksFirst?: false, suggestedPeople?: false} → {total, inSuggestedPeople, stacks, stackBar, stacksFirst, faces: [{photo, index, rect, view, suggestion: {name, personId, score} | null, stack?: {count, faces: [[photo, index, x0, y0, x1, y1, viewX0, viewY0, viewX1, viewY1]]}, last}], last, ordered, lookAlike, ready, ordering, complete, stopped, suggestedPeople?} — the faces nobody has named, but for those in a suggested person (`faces.suggestedPeople`: they are listed there, `total` leaves them out and `inSuggestedPeople` counts them; with `suggestedPeople: true` that command's answer for the same moment is in `suggestedPeople`); with recognition running, in this order: first the faces the named ones recognise (at the setting `faces.suggestionSetting` reports, worked out from the whole library in the same run), the most confident suggestion first (names mixed, ties by photo then region), a stack with a suggested name among them by its score; then the stacks without a suggestion, the biggest first; then the other faces without a suggestion, look-alikes next to each other (`lookAlike` says some are); then the faces not embedded yet, in photo order; and after all of these, also after those with a suggestion, the boxes with hardly a recognisable face in them, the clearest first (`last: true` on the entry; the top-level `last` counts their faces). Those are the faces whose quality is under the fixed `cut` of `faces.quality`; a stack goes by its most typical face, and a face that was not measured yet keeps its place. With `stacksFirst: true` (the Unnamed faces' Stacks first switch; `stacksFirst` in the answer says which order is in use) every stack comes before any single face, with or without a suggestion: the biggest first, stacks of one size by the score of their suggestion, the best first, and those without one after them; then the single faces in the order above (suggested by score, then look-alikes, then the faces not embedded), and the boxes with hardly a face in them still after everything else, so the stacks fill a list cut by `limit` first. A stack is one entry of `faces` for faces that are virtually certain to be the same person, whatever name each would be suggested by itself: its `stack.faces` are all its faces in scope, the most typical first, `stack.count` their number (at least two), and the entry's own `photo`, `index`, `rect`, `view` are its representative's (the first face); `suggestion` is the name the faces of the stack are suggested together, or null: a person's score is the mean of the scores of the stack's faces against them, and the best one has to pass the same setting as for a single face. A face that rejected that name leaves the stack and the others keep it; it stands alone, or in a stack of its own with other faces that rejected it. To act on a stack use the commands that act on faces, with all `stack.faces`: `faces.nameFaces` names every face in one undo step (the tick: the stack's `suggestion` as `name`, or a name typed), `faces.reject` with the stack's suggestion as `name` rejects it for every face in one undo step (the cross); the stack is then suggested the next name that passes, or none. The faces of a stack are listed nowhere else, and `total` counts faces, not entries; `stacks` is how many entries are stacks. Every pair of faces is compared, however large the library, and two faces stack only when each is at least as alike as the bar to every other face of the stack (the bar is the 99.9th percentile of the similarities between faces named as different people, plus 0.05, kept between 0.75 and 0.85, and 0.75 while there are fewer than 1,000 such pairs; `stackBar` is the bar in use, null until a run has finished; no chaining: A like B and B like C never puts A and C together), so naming a stack (`faces.nameFaces` with its faces, one undo step) puts no wrong name on a face; a stack with one face in scope is that face alone. Stacks are worked out in the same background run (and appear in the answer once it has finished; until then every face is its own entry), and recognition off or no model means none. Every embedded face is scored for the order, not only the ones listed, on a thread of its own (a `faceOrder` row in `activity.list`, which can be cancelled): a change (a naming, un-naming, rename, merge, rejected name, moved or removed box) scores again only the people whose named faces changed and the faces whose own box or rejections changed, with the result of scoring everything again. By default the call waits for the complete order, and for the suggested people. With `wait: false` it answers at once with the best order there is (faces keep the order and suggestions already worked out; a face whose box or rejections changed has no suggestion; faces not scored yet go with the faces that have none; a face just named is gone) and `ordering: true` says the rest is still being worked out; `faces.pump` takes the result in (its `ordersDone` count moves), and asking again then gives the order. `complete` is true when what is listed is the final order (the run was for these very faces and names, or there is nothing to score); with neither `ordering` nor `complete` the run was cancelled, died or could not be started: `stopped` is true, nothing starts it again until a face or a name changes, and `restart: true` starts it again (a cancelled run is not lost work: the order is worked out again when asked for) With `scope: \"view\"` only the faces in the photos the People view shows are listed and counted in `total` (the source chosen in the sidebar with its subfolders, every filter, the person filter, a held view, collapsed stacks with all their photos, library photos only); suggestions still compare against every named face in the library. Without a scope the whole library. `view` is the box to show the face by. Name them with `faces.nameFaces`",
            super::always,
            unnamed
        ),
        cmd!(
            query "faces.suggestedPeople",
            "Suggested People",
            [],
            None,
            "{scope?: \"view\", wait?: true, restart?: false} → {people: [{count, photo, index, rect, view, faces: [[photo, index, x0, y0, x1, y1, viewX0, viewY0, viewX1, viewY1]]}], joiningBar, why, needs: {namedFaces, people, unnamedFaces}, gathering, complete, stopped} — groups of at least 20 unnamed faces that seem to be one person nobody has named, the biggest first; `faces` are all of a group's faces, the most typical first, and `photo`, `index`, `rect` and `view` are the first one's. They are gathered from the stacks and the single faces of `faces.unnamed` that have no suggestion (at the setting `faces.suggestionSetting` reports), without the faces taken out with `faces.takeOut`; one joins a group only when more than half of the pairs of its faces with the group's reach `joiningBar`, so a chain of look-alikes never joins two people. The joining bar is worked out from the whole library, whatever the scope: it is the lowest bar at which at most 1 in 100 named faces in groups of 20 or more are of someone else than the group's main person, when the named faces are gathered among the unnamed ones as if nobody had named them. Then each group of 20 or more is checked, in this order: faces that are like at most half of the others leave, until none does; the group is held back when its faces, by what each is suggested by itself at the model's own setting, name two people or more, each for at least 2 faces and 5 % of those that are suggested anyone; and faces that are suggested somebody else than most of the others leave. What still has 20 faces is a suggested person. Its faces are not in `faces.unnamed`; all others stay there. Nothing is stored, no face is named and no face's suggestion changes. Name a group with `faces.nameFaces` and its `faces`: one undo step; a new name makes a person, that of someone named adds the faces to them. `why` says why there is no joining bar, and so nobody: `fewNamed` or `fewUnnamed` (less than `needs`, which are those of `faces.suggestionSetting`), `noBar` (at no bar do at least 100 named faces lie in groups of 20 or more with at most 1 in 100 of someone else), `notYet` (no run has finished) or `recognitionOff`; else null. It is worked out on a thread of its own after the order of the unnamed faces (a `faceGather` row in `activity.list`, which can be cancelled), from what the run before it left: only new faces are compared. By default the call waits for it. With `wait: false` it answers at once with the groups there are (faces named meanwhile are gone from them, and a group with fewer than 20 left is none) and `gathering: true` says that more is being worked out; `faces.pump` takes it in (its `ordersDone` moves). `complete` says the groups are for these very faces and names; with neither the run was cancelled or died: `stopped` is true, and `restart: true` starts it again. With `scope: \"view\"` only the faces in the photos the People view shows are gathered, else those of the whole library",
            super::always,
            suggested_people
        ),
        cmd!(
            "faces.nameFaces",
            "Name Faces",
            [],
            None,
            "{faces: [{photo, index, name?, personId?}], name?, personId?: the id of the person instead of `name`} → {named, photos, name, personId} — name (or, with a null or empty name, clear) many face regions as one undoable step; a face's own `name` wins over the top-level one, so each face can get its own; the sidecar is not touched",
            super::always,
            name_faces
        ),
        cmd!(
            query "faces.rank",
            "Rank Names for a Face",
            [],
            None,
            "{id?, index} → {photo, index, ranking: [{name, personId, score, faces, rejected}]} — every named person ranked by how much they look like this face (best first; `score` is the similarity the name box shows as a percentage). Read-only: it uses what the background scan has embedded and embeds nothing, so a face the scan has not looked at, or recognition off, gives an empty `ranking`; errors for a missing photo or an index that is not a face",
            super::always,
            rank_face
        ),
        cmd!(
            query "faces.people",
            "Named People",
            [],
            None,
            "{scope?: \"view\", sort?: \"photos\"} → {people: [{personId, name, photos, photo, face: {x0, y0, x1, y1}}], hidden} — the Named People cards, most photos first then by name (`sort: \"name\"`: A to Z, ignoring capitals): `photos` is how many photos they are in, `photo` and `face` their largest face. With `scope: \"view\"` only the photos the People view shows count (the source chosen in the sidebar with its subfolders, every filter, the person filter, a held view, collapsed stacks with all their photos, library photos only) and `hidden` is how many faces, named or unnamed, are in library photos they leave out; without a scope the whole library (`hidden` 0)",
            super::always,
            people
        ),
        cmd!(
            query "faces.person",
            "Faces of a Person",
            [],
            None,
            "{name, personId?: the id of the person instead of `name`, more?: 120, scope?: \"view\", varied?: 0, budgetMs?: 1..20, moreOnly?: false} → {name, personId, total, inLibrary, confirmed: [{photo, index, rect, view}], more: [{photo, index, rect, view, score}], ready, pendingPhotos, complete, matching: {done, total}, rescoring: [{photo, index, rect, view, score}]} — the faces named `name` across the library (`total` and `inLibrary` count photos, as `faces.people` does, not faces: a photo with two faces of this name counts once; `inLibrary` is how many photos they are named in, in scope or not, and `confirmed` still lists every face), and the unnamed faces that look most like them (best first, already embedded ones only, once recognition is on); confirm one with `faces.setName`. With `scope: \"view\"` the confirmed faces and `total` are those in the photos the People view shows, and More looks in those photos too, except that a person filter naming this same person (trimmed, any capitalization) is ignored for More, so filtering to them still shows faces that might be them; a person filter naming anyone else still applies. More always scores against all of the person's named faces in the library, so a person with no named faces in the scope (`total` 0) still gets their possible faces from it. Without a scope the whole library. With budgetMs, the matching runs on a thread of its own until complete, asked again or not (an ask that gives it new work waits for it at most budgetMs); poll until complete; what was matched for a person is kept in the library folder for the next session; fully scored suggestions appear during matching, with checked-face progress; new scan arrivals wait for the active pass to finish; a pass that has not finished leaves out of `more` the faces it has not scored again yet and lists those that were listed before it began in `rescoring` (same shape, with the score they had), so a face that is in neither has gone; moreOnly omits name, total, inLibrary and confirmed. Without budgetMs, waits for all matches. With `varied: N` (at most 5000) the first N faces of `confirmed` (fewer when fewer have an embedding) are the ones that look as different from each other as possible: the most typical face first (closest to the average of the person's embedded faces), then each next face the one least like those already picked; faces without a usable embedding are never picked; all the other faces follow in the order they have without `varied`. Every face is listed once, and `confirmed` is still capped at 5000",
            super::always,
            person
        ),
        cmd!(
            "faces.setName",
            "Name Face",
            [],
            None,
            "{id?, index, name, personId?: the id of the person instead of `name`, keepActive?: bool} → {id, index, name, personId} — name a face region (null or empty clears it): the person who has the name, or a new one; undoable; the sidecar is not touched; when this takes the active photo out of the view, the selection moves on unless `keepActive` is true",
            super::always,
            set_name
        ),
        cmd!(
            "faces.renamePerson",
            "Rename Person",
            [],
            None,
            "{from, fromId?: the id of the person instead of `from`, to, toId?: the id of the person to combine with instead of `to`, merge?: bool} → {faces, photos, from, to, personId, merged} — give the person `from` (trimmed, any capitalization) the name `to`, one undo step; they keep their id, and their faces in deleted photos follow; refused when `to` is already someone else unless `merge` is true, which combines the two: the faces go to the person called `to`, whose id is `personId`, and so do the rejections of `from` and, when `to` is in no folder of people, their folder; the sidecar is not touched",
            super::always,
            rename_person
        ),
    ]
}
