use std::collections::HashMap;

use craft::behavior::DropOperation;
use craft::ui::runtime::drag::{DropMark, DropTarget, DropZone, zone_target};

use lightcraft_catalog::{Catalog, PersonId, PersonRef};

use super::albums::{pointer_over, pointer_over_row, refuse_photos, top_level_mark};
use super::dates::browse_all_photos;
use super::rows::{
    MAX_DEPTH, MenuAt, PersonDrag, Said, SideEvent, SideRow, SideSpec, entry, host_menu, rule, set_tree_open, set_tree_open_with, side_list, submenu,
    tree_inside, tree_open,
};
use super::{LightcraftApp, Rect, json, vec2};
use crate::caches::CountedPerson;
use crate::held_person::NamedPerson;
use crate::panels::filterbar::{filter_people, toggle_person};
use crate::state::Dialog;

/// What a row of the section is about, whatever that is called now.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PeopleRow {
    Person(PersonId),
    Folder(u64),
}

/// The people of the library as the sidebar lists them: folders by name, then people by name, at each level.
struct PeopleTree {
    /// The folders inside each folder (`None`: the top level).
    folders: HashMap<Option<u64>, Vec<(u64, String)>>,
    /// The people directly in each folder, with how many photos they are in.
    people: HashMap<Option<u64>, Vec<CountedPerson>>,
}

impl PeopleTree {
    fn of(cat: &Catalog, people: &[CountedPerson]) -> Self {
        let mut tree = PeopleTree { folders: HashMap::new(), people: HashMap::new() };
        let mut home = HashMap::new();
        for (id, f) in cat.person_folders() {
            tree.folders.entry(f.parent).or_default().push((*id, f.name.clone()));
            home.extend(f.people.iter().filter_map(PersonRef::id).map(|person| (person, *id)));
        }
        tree.folders.values_mut().for_each(|f| f.sort_by_key(|(_, name)| name.to_lowercase()));
        for person in people {
            tree.people.entry(home.get(&person.0).copied()).or_default().push(person.clone());
        }
        tree
    }

    /// Everyone in the folder `id` and the folders inside it.
    fn everyone(&self, id: u64) -> Vec<PersonId> {
        let (mut out, mut todo) = (Vec::new(), vec![id]);
        while let Some(id) = todo.pop() {
            out.extend(self.people.get(&Some(id)).into_iter().flatten().map(|(person, ..)| *person));
            todo.extend(self.folders.get(&Some(id)).into_iter().flatten().map(|(id, _)| *id));
        }
        out
    }
}

/// How many rows the People section has at its top level.
pub(super) fn people_at_top(cat: &Catalog, people: &[CountedPerson]) -> usize {
    let tree = PeopleTree::of(cat, people);
    tree.folders.get(&None).map_or(0, Vec::len) + tree.people.get(&None).map_or(0, Vec::len)
}

/// What a row of the section stands for.
enum Stands {
    Person(PersonId, String),
    Folder {
        id: u64,
        name: String,
        /// Everyone in it and in the folders inside it.
        people: Vec<PersonId>,
        /// Where its open state is kept, when it has rows inside.
        open_id: Option<egui::Id>,
        open: bool,
    },
}

impl Stands {
    fn row(&self) -> PeopleRow {
        match self {
            Stands::Person(id, _) => PeopleRow::Person(*id),
            Stands::Folder { id, .. } => PeopleRow::Folder(*id),
        }
    }

    /// The person, or everyone in the folder.
    fn people(&self) -> &[PersonId] {
        match self {
            Stands::Person(id, _) => std::slice::from_ref(id),
            Stands::Folder { people, .. } => people,
        }
    }
}

/// The rows of the section as they are gathered.
#[derive(Default)]
struct Rows {
    rows: Vec<SideRow>,
    stands: HashMap<String, Stands>,
    chosen: Vec<String>,
}

/// "People": everyone named on a face in the library, by name, with how many photos they are in, in the folders they were
/// put in. A click shows the photos with that person, or with anyone in that folder (a second one all photos again),
/// Ctrl/Cmd-click adds them to the filter or takes them out. The context menu does that too, opens a person's page, renames,
/// and moves to a folder; so does dragging a row onto one.
pub(super) fn people_rows(app: &mut LightcraftApp, ui: &mut egui::Ui, people: &[CountedPerson]) {
    let tree = PeopleTree::of(&app.session.catalog, people);
    let counts = app.caches.person_folder_counts(&app.session.catalog);
    let mut listed = Rows::default();
    flatten(app, ui, &tree, &counts, None, 0, None, false, &mut listed);
    let Rows { rows, stands, chosen } = listed;
    let order: Vec<String> = rows.iter().map(|row| row.key.clone()).collect();
    let person = |key: &String| match stands.get(key) {
        Some(Stands::Person(id, _)) => Some(*id),
        _ => None,
    };
    let lit: Vec<PersonId> = chosen.iter().filter_map(person).collect();
    ui.data_mut(|d| d.insert_temp(lit_id(), lit));
    let spec = SideSpec::new("people", crate::i18n::tr("People"), app.ui.show_counts).several(&chosen).person_drag();
    let out = side_list(ui, spec, rows);
    adopt_person_drag(app, ui, &stands);
    let mut request = None;
    for event in &out.events {
        match event {
            SideEvent::Activate(key) => match stands.get(key) {
                // (nobody to filter by: the row folds, as a folder of albums does)
                Some(Stands::Folder { people, open_id: Some(open_id), open, .. }) if people.is_empty() => set_tree_open(ui, *open_id, !open),
                Some(Stands::Folder { people, .. }) if people.is_empty() => {}
                Some(row) => {
                    let (add, range) = ui.input(|i| (i.modifiers.command, i.modifiers.shift));
                    let anchor = ui.data(|d| d.get_temp::<PeopleRow>(anchor_id())).filter(|a| *a != row.row());
                    let anchor = anchor.and_then(|a| order.iter().find(|k| stands.get(*k).is_some_and(|s| s.row() == a)));
                    match anchor.filter(|_| range) {
                        Some(anchor) => choose_range(app, add, &order, &stands, anchor, key),
                        None => {
                            choose(app, add, row.people());
                            ui.data_mut(|d| d.insert_temp(anchor_id(), row.row()));
                        }
                    }
                }
                None => {}
            },
            SideEvent::Menu { key, at } => request = Some((key.clone(), MenuAt::Point(*at))),
            SideEvent::Open { key, open } => {
                if let Some(Stands::Folder { open_id: Some(open_id), .. }) = stands.get(key) {
                    let all = ui.input(|i| i.modifiers.alt);
                    set_tree_open_with(ui, *open_id, *open, all);
                }
            }
        }
    }
    for row in &out.shown {
        if let Some(Stands::Folder { id, .. }) = stands.get(&row.key) {
            folder_drop(app, ui, row.rect, *id);
        }
        refuse_photos(
            app,
            ui,
            row.rect,
            crate::i18n::tr("Name people on their faces"),
            crate::i18n::tr("People are named on their faces: in the People view, or on a face box in the photo"),
        );
    }
    host_menu(ui, "people", crate::i18n::tr("Person"), out.response.as_ref(), request, |ui, key| match stands.get(key) {
        Some(Stands::Person(id, name)) => person_menu(app, ui, *id, name),
        Some(folder) => folder_menu(app, ui, folder),
        None => {}
    });
}

/// The rows inside the folder `parent`, and inside the open folders among them.
#[allow(clippy::too_many_arguments)]
fn flatten(
    app: &LightcraftApp,
    ui: &egui::Ui,
    tree: &PeopleTree,
    counts: &HashMap<u64, usize>,
    parent: Option<u64>,
    depth: usize,
    above: Option<Said>,
    in_chosen: bool,
    out: &mut Rows,
) {
    if depth > MAX_DEPTH {
        return;
    }
    for (id, name) in tree.folders.get(&parent).into_iter().flatten() {
        let open_key = egui::Id::unique(("person-folder-open", *id));
        let open = tree_open(ui, open_key, true, above);
        let inside = tree_inside(ui, open_key, above);
        let has_rows = tree.folders.contains_key(&Some(*id)) || tree.people.contains_key(&Some(*id));
        let people = tree.everyone(*id);
        let key = folder_key(*id);
        let mut row = SideRow::new(key.clone(), "folder", name.clone()).count(Some(counts.get(id).copied().unwrap_or(0))).depth(depth);
        if has_rows {
            row = row.group(open, format!("personFolderToggle:{id}"));
        }
        out.rows.push(row);
        // (a folder chosen lights up, not the people inside it: they are not chosen one by one)
        let chosen = !in_chosen && is_shown(app, &people);
        if chosen {
            out.chosen.push(key.clone());
        }
        out.stands.insert(key, Stands::Folder { id: *id, name: name.clone(), people, open_id: has_rows.then_some(open_key), open });
        if open && has_rows {
            flatten(app, ui, tree, counts, Some(*id), depth + 1, inside, in_chosen || chosen, out);
        }
    }
    for (id, name, count) in tree.people.get(&parent).into_iter().flatten() {
        let key = format!("person:{name}");
        if !in_chosen && app.session.filter.asks_for(&app.session.catalog, *id) {
            out.chosen.push(key.clone());
        }
        out.rows.push(SideRow::new(key.clone(), "scan", name.clone()).count(Some(*count)).depth(depth));
        out.stands.insert(key, Stands::Person(*id, name.clone()));
    }
}

fn folder_key(id: u64) -> String {
    format!("personFolder:{id}")
}

/// Whether the filter is for anyone of exactly these people.
fn is_shown(app: &LightcraftApp, people: &[PersonId]) -> bool {
    let (f, cat) = (&app.session.filter, &app.session.catalog);
    !people.is_empty() && !f.people_all && f.people_asked().len() == people.len() && people.iter().all(|id| f.asks_for(cat, *id))
}

fn refs(people: &[PersonId]) -> Vec<PersonRef> {
    people.iter().copied().map(PersonRef::Id).collect()
}

/// A click on a row: its people alone, or everyone again when they were that already; with `add` (Ctrl/Cmd) they join the
/// people filtered by, or leave them when all of them are there.
fn choose(app: &mut LightcraftApp, add: bool, people: &[PersonId]) {
    if add {
        browse_all_photos(app, true);
        add_or_remove(app, people);
    } else {
        let only = is_shown(app, people);
        browse_all_photos(app, !only);
        filter_people(app, &if only { Vec::new() } else { refs(people) }, false);
    }
}

/// The people whose own rows are lit up in the section, as the last pass listed them.
fn lit_id() -> egui::Id {
    egui::Id::unique("people-lit-rows")
}

fn lit_people(ui: &egui::Ui) -> Vec<PersonId> {
    ui.data(|d| d.get_temp::<Vec<PersonId>>(lit_id())).unwrap_or_default()
}

/// Where a Shift-click's range starts: the row clicked last without Shift.
fn anchor_id() -> egui::Id {
    egui::Id::unique("people-range-anchor")
}

/// What the section keeps by person belongs to the library that was left.
pub(crate) fn forget_people_rows(ctx: &egui::Context) {
    ctx.data_mut(|d| {
        d.remove::<Vec<PersonId>>(lit_id());
        d.remove::<PeopleRow>(anchor_id());
    });
}

/// A Shift-click: the people of the rows from the anchor to `key`, as the list shows them (with Ctrl/Cmd, added to those
/// filtered by). A folder in the range brings everyone in it.
fn choose_range(app: &mut LightcraftApp, add: bool, order: &[String], stands: &HashMap<String, Stands>, anchor: &str, key: &str) {
    let (Some(a), Some(b)) = (order.iter().position(|k| k == anchor), order.iter().position(|k| k == key)) else { return };
    let mut people: Vec<PersonId> = order[a.min(b)..=a.max(b)].iter().filter_map(|k| stands.get(k)).flat_map(Stands::people).copied().collect();
    let mut seen = std::collections::HashSet::new();
    people.retain(|id| seen.insert(*id));
    browse_all_photos(app, true);
    if add {
        let (f, cat) = (&app.session.filter, &app.session.catalog);
        let mut chosen = f.people_asked().to_vec();
        chosen.extend(people.into_iter().filter(|id| !f.asks_for(cat, *id)).map(PersonRef::Id));
        let all = f.people_all;
        filter_people(app, &chosen, all);
    } else {
        filter_people(app, &refs(&people), false);
    }
}

/// Add `people` to those the filter asks for, or take them out when it asks for them all.
fn add_or_remove(app: &mut LightcraftApp, people: &[PersonId]) {
    if let [one] = people {
        return toggle_person(app, *one);
    }
    let (f, cat) = (&app.session.filter, &app.session.catalog);
    let (all_there, all) = (people.iter().all(|id| f.asks_for(cat, *id)), f.people_all);
    let mut chosen = f.people_asked().to_vec();
    if all_there {
        chosen.retain(|who| !cat.person_meant(who).is_some_and(|id| people.contains(&id)));
    } else {
        chosen.extend(refs(people));
    }
    filter_people(app, &chosen, all);
}

fn filter_item(app: &mut LightcraftApp, ui: &mut egui::Ui, widget: &str, people: &[PersonId]) {
    let filtered = !people.is_empty() && people.iter().all(|id| app.session.filter.asks_for(&app.session.catalog, *id));
    let label = if filtered { crate::i18n::tr("Remove from Filter") } else { crate::i18n::tr("Add to Filter") };
    if entry("person", label).widget(widget).enabled(!people.is_empty()).show(ui) {
        browse_all_photos(app, !filtered);
        add_or_remove(app, people);
    }
}

fn run(app: &mut LightcraftApp, ui: &egui::Ui, command: &str, params: serde_json::Value) {
    if let Err(e) = app.run(command, params) {
        app.toast(ui.ctx(), e);
    }
}

/// A person's context menu.
fn person_menu(app: &mut LightcraftApp, ui: &mut egui::Ui, person: PersonId, name: &str) {
    let one = [person];
    filter_item(app, ui, "personRow:filter", &one);
    if entry("person", crate::i18n::tr("Show Person")).widget("personRow:page").show(ui) {
        let _ = app.run("view.person", json!({"personId": person}));
    }
    rule(ui);
    move_menu(app, ui, crate::i18n::tr("Move to"), "personRow:move", &one);
    // someone whose row is lit up with others': all of them at once
    let chosen = lit_people(ui);
    if chosen.len() > 1 && chosen.contains(&person) {
        let label = crate::i18n::tr_format!("Move {n} People to", n = chosen.len());
        move_menu(app, ui, &label, "personRow:moveAll", &chosen);
    }
    rule(ui);
    if entry("person", crate::i18n::tr("Rename Person…")).widget("personRow:rename").show(ui) {
        crate::panels::people::open_rename(app, &NamedPerson { id: Some(person), name: name.to_string() });
    }
}

/// Every folder of people by its path (`Family / Cousins`), but those `leave_out` says.
fn folder_paths(app: &LightcraftApp, leave_out: impl Fn(u64) -> bool) -> Vec<(u64, String)> {
    let folders = app.session.catalog.person_folders();
    let mut out: Vec<(u64, String)> = folders
        .iter()
        .filter(|(id, _)| !leave_out(**id))
        .map(|(id, f)| {
            let mut path = f.name.clone();
            let mut up = f.parent.and_then(|p| folders.get(&p));
            for _ in 0..MAX_DEPTH {
                let Some(f) = up else { break };
                path = format!("{} / {path}", f.name);
                up = f.parent.and_then(|p| folders.get(&p));
            }
            (*id, path)
        })
        .collect();
    out.sort_by_key(|(_, path)| path.to_lowercase());
    out
}

/// A submenu that moves `people` to the top level, a folder, or a new one.
fn move_menu(app: &mut LightcraftApp, ui: &mut egui::Ui, label: &str, widget: &str, people: &[PersonId]) {
    let homes: Vec<Option<u64>> = people.iter().map(|id| app.session.catalog.folder_of_person(*id)).collect();
    let all_in = |folder: Option<u64>| homes.iter().all(|h| *h == folder);
    let folders = folder_paths(app, |_| false);
    submenu(ui, label, Some(widget), true, |ui, _| {
        if entry("move", crate::i18n::tr("Top Level")).widget(format!("{widget}:top")).enabled(!all_in(None)).show(ui) {
            run(app, ui, "people.moveToFolder", json!({"personIds": people, "folder": null}));
        }
        for (id, path) in &folders {
            if entry(&format!("move-{id}"), path).widget(format!("{widget}:{id}")).enabled(!all_in(Some(*id))).show(ui) {
                run(app, ui, "people.moveToFolder", json!({"personIds": people, "folder": id}));
            }
        }
        rule(ui);
        if entry("move", crate::i18n::tr("New Folder…")).widget(format!("{widget}:new")).show(ui) {
            app.ui.dialog = Some(Dialog::PersonFolder { id: None, name: String::new(), parent: None, people: refs(people) });
        }
    });
}

/// The context menu of a folder of people.
fn folder_menu(app: &mut LightcraftApp, ui: &mut egui::Ui, folder: &Stands) {
    let Stands::Folder { id, name, people, .. } = folder else { return };
    filter_item(app, ui, "personFolder:filter", people);
    rule(ui);
    if entry("folder", crate::i18n::tr("Create Folder…")).widget("personFolder:new").show(ui) {
        app.ui.dialog = Some(Dialog::PersonFolder { id: None, name: String::new(), parent: Some(*id), people: Vec::new() });
    }
    let parent = app.session.catalog.person_folders().get(id).and_then(|f| f.parent);
    let others = folder_paths(app, |other| app.session.catalog.person_folder_within(other, *id));
    submenu(ui, crate::i18n::tr("Move to"), Some("personFolder:move"), parent.is_some() || !others.is_empty(), |ui, _| {
        if entry("move", crate::i18n::tr("Top Level")).widget("personFolder:move:top").enabled(parent.is_some()).show(ui) {
            run(app, ui, "people.moveFolder", json!({"id": id, "parent": null}));
        }
        for (other, path) in &others {
            if entry(&format!("move-{other}"), path).widget(format!("personFolder:move:{other}")).enabled(parent != Some(*other)).show(ui) {
                run(app, ui, "people.moveFolder", json!({"id": id, "parent": other}));
            }
        }
    });
    if entry("folder", crate::i18n::tr("Rename…")).widget("personFolder:rename").show(ui) {
        app.ui.dialog = Some(Dialog::PersonFolder { id: Some(*id), name: name.clone(), parent, people: Vec::new() });
    }
    let delete = entry("folder", crate::i18n::tr("Delete"))
        .widget("personFolder:delete")
        .tip(crate::i18n::tr("The people in it stay, one level up. You can undo this."))
        .show(ui);
    if delete {
        run(app, ui, "people.deleteFolder", json!({"id": id}));
    }
}

/// The People header's +.
pub(super) fn new_person_folder(app: &mut LightcraftApp, _ctx: &egui::Context) {
    app.ui.dialog = Some(Dialog::PersonFolder { id: None, name: String::new(), parent: None, people: Vec::new() });
}

// ------------------------------------------------------------------------------ dragging

/// What the dragged row stands for, with everyone who comes along.
enum Dragged {
    People(Vec<PersonId>),
    Folder(u64),
}

/// A person whose row is lit up together with other people's rows takes them all along, as the context menu's
/// "Move N People to" does. People lit up only because their folder was chosen are not taken.
fn dragged(app: &LightcraftApp, ui: &egui::Ui) -> Option<Dragged> {
    Some(match app.ui.dragging_person? {
        PeopleRow::Folder(id) => Dragged::Folder(id),
        PeopleRow::Person(id) => {
            let lit = lit_people(ui);
            Dragged::People(if lit.contains(&id) { lit } else { vec![id] })
        }
    })
}

/// The framework's drop target for a person or folder over `rect`: with it the drag shows it may drop there (the pointer
/// isn't "no drop"). The row does the drop itself.
struct Onto(Rect);

impl DropTarget<PersonDrag> for Onto {
    type Drop = ();

    fn accept(&self, _: &PersonDrag, _: egui::Pos2, _: DropOperation) -> Option<()> {
        Some(())
    }

    fn mark(&self, _: &()) -> DropMark {
        DropMark::Into(self.0)
    }
}

fn takes_drop(ui: &egui::Ui, owner: &str, rect: Rect) {
    let rect = rect.intersect(ui.clip_rect());
    let _ = zone_target(ui, egui::Id::unique(("person-drop", owner)), DropZone::new(ui.layer_id(), rect), &Onto(rect));
}

/// What a release says beside the pointer when several people are dragged.
fn several_hint(ui: &egui::Ui, dragged: &Dragged, to: &str) {
    if let Dragged::People(people) = dragged
        && people.len() > 1
    {
        crate::panels::grid::drag_hint(ui.ctx(), crate::i18n::tr_format!("Move {n} people to “{}”", to, n = people.len()));
    }
}

/// Whether what is dragged can go to `target` (`None`: the top level): somewhere it is not yet, and no folder into itself.
fn can_drop(app: &LightcraftApp, dragged: &Dragged, target: Option<u64>) -> bool {
    let cat = &app.session.catalog;
    match dragged {
        Dragged::People(people) => people.iter().any(|id| cat.folder_of_person(*id) != target),
        Dragged::Folder(id) => {
            cat.person_folders().get(id).is_some_and(|f| f.parent != target) && !target.is_some_and(|t| cat.person_folder_within(t, *id))
        }
    }
}

fn drop_on(app: &mut LightcraftApp, ui: &egui::Ui, dragged: &Dragged, target: Option<u64>) {
    match dragged {
        Dragged::People(people) => run(app, ui, "people.moveToFolder", json!({"personIds": people, "folder": target})),
        Dragged::Folder(id) => run(app, ui, "people.moveFolder", json!({"id": id, "parent": target})),
    }
    app.ui.dragging_person = None;
}

/// The row of the folder `id` while a person or folder is dragged: outlined under the pointer, and a release moves it in.
fn folder_drop(app: &mut LightcraftApp, ui: &egui::Ui, rect: Rect, id: u64) {
    let Some(dragged) = dragged(app, ui) else { return };
    if !pointer_over_row(ui, rect) || !can_drop(app, &dragged, Some(id)) {
        return;
    }
    // (the framework paints the outline: the mark of the target that takes the drop)
    takes_drop(ui, &folder_key(id), rect.shrink2(vec2(8.0, 1.0)));
    let name = app.session.catalog.person_folders().get(&id).map(|f| f.name.clone()).unwrap_or_default();
    several_hint(ui, &dragged, &name);
    if ui.input(|i| i.pointer.primary_released()) {
        drop_on(app, ui, &dragged, Some(id));
    }
}

/// While someone in a folder, or a folder inside one, is dragged: the People header takes them to the top level.
pub(super) fn people_top_level_drop(app: &mut LightcraftApp, ui: &mut egui::Ui, header: Rect) {
    let Some(dragged) = dragged(app, ui).filter(|d| can_drop(app, d, None)) else { return };
    if pointer_over(ui, header) {
        takes_drop(ui, "top", header.shrink2(vec2(8.0, 3.0)));
        several_hint(ui, &dragged, crate::i18n::tr("Top Level"));
    }
    if top_level_mark(ui, "personDrop:top", header) {
        drop_on(app, ui, &dragged, None);
    }
}

/// The app's `dragging_person` follows the framework's drag session, as the album's does (`sections::adopt_drags`).
fn adopt_person_drag(app: &mut LightcraftApp, ui: &egui::Ui, stands: &HashMap<String, Stands>) {
    if app.drawing_offscreen {
        return;
    }
    let session = craft::ui::runtime::drag::active::<PersonDrag>(ui.ctx());
    let flag = egui::Id::unique("left-person-from-session");
    let adopted = ui.data(|d| d.get_temp::<bool>(flag)).unwrap_or(false);
    match (session, app.ui.dragging_person.is_some()) {
        (Some(p), false) if ui.input(|i| i.pointer.primary_down()) => {
            app.ui.dragging_person = stands.get(&p.0).map(Stands::row);
            ui.data_mut(|d| d.insert_temp(flag, true));
        }
        (None, _) if adopted => {
            app.ui.dragging_person = None;
            ui.data_mut(|d| d.insert_temp(flag, false));
        }
        _ => {}
    }
}

/// Ends the drag of a person or folder once the button is up (the rows act on the release frame, before this runs).
pub fn person_drag_feedback(app: &mut LightcraftApp, ctx: &egui::Context) {
    if app.ui.dragging_person.is_none() {
        return;
    }
    if ctx.input(|i| i.pointer.primary_released() || !i.pointer.primary_down()) {
        app.ui.dragging_person = None;
    } else {
        ctx.set_cursor_icon(egui::CursorIcon::Grabbing);
    }
}
