//! Filtering by people on screen: the sidebar's People section and the filter bar's People menu, which set the same filter.

use std::time::Duration;

use lightcraft_catalog::{Op, Photo, PhotoId, Source};
use lightcraft_engine::Session;
use serde_json::{Value, json};

use crate::headless::Headless;
use crate::{LightcraftApp, Services};

const T: Duration = Duration::from_secs(20);

fn ask(h: &mut Headless, method: &str, params: Value) {
    let r = h.request(method, params.clone(), T);
    assert_eq!(r["ok"], true, "{method} {params}: {r}");
    h.step();
    h.step();
    h.settle(T);
}

fn click(h: &mut Headless, id: &str) {
    ask(h, "ui.clickWidget", json!({"id": id}));
}

/// Photo 1 has Ann, 2 Ann and Bob, 3 Bob, 4 Cid and 5 nobody named. Photos 2 and 5 also have a face without a name.
fn app() -> Headless {
    let mut s = Session::new();
    let photos = [(1, vec!["Ann"]), (2, vec!["Ann", "Bob", ""]), (3, vec!["Bob"]), (4, vec!["Cid"]), (5, vec![""])];
    for (id, names) in photos {
        let mut p = Photo::new(PhotoId(id), Source::Demo { scene: 0 }, &format!("p{id}.jpg"), "JPEG", 64, 64, "2026-11-19T00:00:00");
        for (i, name) in names.into_iter().enumerate() {
            let x0 = 0.1 + 0.3 * i as f64;
            p.meta.regions.push(lightcraft_meta::Region {
                rect: lightcraft_meta::Rect { x0, y0: 0.2, x1: x0 + 0.2, y1: 0.5 },
                kind: lightcraft_meta::RegionKind::Face,
                name: (!name.is_empty()).then(|| name.into()),
                ..Default::default()
            });
        }
        s.catalog.apply(Op::AddPhoto { photo: Box::new(p) }).unwrap();
    }
    let mut app = LightcraftApp::new(s, Services { png: None, ..Default::default() });
    app.ui.filter_bar = true;
    let mut h = Headless::new(app, [1600.0, 1000.0], 1.0);
    ask(&mut h, "ui.set", json!({"view": "photoGrid", "leftPanel": true, "sidebar": ["people"]}));
    h
}

fn shown(h: &mut Headless) -> Vec<u64> {
    let mut ids: Vec<u64> = h.app.session.visible_cloned().iter().map(|id| id.0).collect();
    ids.sort_unstable();
    ids
}

fn highlighted(h: &Headless) -> Vec<String> {
    h.app.widgets.iter().filter_map(|(w, _)| w.strip_prefix("highlight:person:")).map(str::to_string).collect()
}

#[test]
fn a_person_in_the_sidebar_filters_and_ctrl_click_takes_more_people() {
    let mut h = app();
    assert_eq!(h.app.widgets.iter().filter(|(w, _)| w.starts_with("label:person:")).count(), 3, "everyone named, and nobody else");
    click(&mut h, "source:person:Ann");
    assert_eq!((shown(&mut h), highlighted(&h)), (vec![1, 2], vec!["Ann".to_string()]));
    ask(&mut h, "ui.clickWidget", json!({"id": "source:person:Cid", "ctrl": true, "cmd": true}));
    assert_eq!((shown(&mut h), highlighted(&h)), (vec![1, 2, 4], vec!["Ann".to_string(), "Cid".to_string()]));
    ask(&mut h, "ui.clickWidget", json!({"id": "source:person:Ann", "ctrl": true, "cmd": true}));
    assert_eq!((shown(&mut h), highlighted(&h)), (vec![4], vec!["Cid".to_string()]));
    // a plain click goes to that person alone, and once more to everyone
    click(&mut h, "source:person:Bob");
    assert_eq!(shown(&mut h), [2, 3]);
    click(&mut h, "source:person:Bob");
    assert_eq!((shown(&mut h).len(), highlighted(&h)), (5, vec![]));
}

#[test]
fn the_people_menu_stays_open_to_tick_several_and_asks_for_any_or_all_of_them() {
    let mut h = app();
    click(&mut h, "dropdown:filter-people");
    click(&mut h, "filter:person-Ann");
    click(&mut h, "filter:person-Bob");
    assert_eq!((shown(&mut h), highlighted(&h).len()), (vec![1, 2, 3], 2), "any of them, and the sidebar shows both");
    click(&mut h, "filter:people-all");
    assert_eq!(shown(&mut h), [2]);
    click(&mut h, "filter:people-any");
    assert_eq!(shown(&mut h), [1, 2, 3]);
    click(&mut h, "filter:person-Ann");
    assert_eq!(shown(&mut h), [2, 3]);
    click(&mut h, "filter:people-none");
    assert_eq!(shown(&mut h).len(), 5);
    assert!(!h.app.widgets.iter().any(|(w, _)| w == "filter:people-none"), "Anyone closes the menu");
}

#[test]
fn unnamed_faces_in_the_people_menu_keeps_the_photos_with_someone_left_to_name() {
    let mut h = app();
    click(&mut h, "dropdown:filter-people");
    click(&mut h, "filter:people-unnamed");
    assert_eq!(shown(&mut h), [2, 5]);
    click(&mut h, "filter:person-Ann");
    assert_eq!(shown(&mut h), [2], "together with a person: Ann next to someone not named yet");
    click(&mut h, "filter:people-unnamed");
    assert_eq!(shown(&mut h), [1, 2], "unticked, Ann's photos");
    click(&mut h, "filter:people-unnamed");
    click(&mut h, "filter:people-none");
    assert_eq!(shown(&mut h).len(), 5, "Anyone clears it with the people");
}

fn offered(h: &Headless) -> Vec<String> {
    h.app.widgets.iter().filter_map(|(w, _)| w.strip_prefix("filter:person-")).map(str::to_string).collect()
}

#[test]
fn the_people_menu_lists_whom_the_view_can_be_narrowed_to() {
    let mut h = app();
    let album = h.app.session.execute("album.create", &json!({"name": "Two", "addSelected": false})).unwrap()["id"].clone();
    h.app.session.execute("album.addPhotos", &json!({"id": album, "ids": [1, 4]})).unwrap();
    ask(&mut h, "engine.execute", json!({"command": "library.source", "params": {"kind": "album", "id": album}}));
    click(&mut h, "dropdown:filter-people");
    assert_eq!(offered(&h), ["Ann", "Cid"], "Bob is in no photo of the album");
    click(&mut h, "filter:person-Ann");
    assert_eq!(offered(&h), ["Ann", "Cid"], "the people ticked do not narrow the list");
    // someone ticked stays listed, to untick, where they are in no photo
    ask(&mut h, "engine.execute", json!({"command": "library.filter", "params": {"people": ["Bob"]}}));
    assert_eq!(offered(&h), ["Bob", "Ann", "Cid"]);
    // the other filters count too, and photos in Recently Deleted have people as well
    ask(&mut h, "engine.execute", json!({"command": "library.filter", "params": {"people": []}}));
    ask(&mut h, "engine.execute", json!({"command": "library.source", "params": {"kind": "all"}}));
    assert_eq!(offered(&h), ["Ann", "Bob", "Cid"]);
    ask(&mut h, "engine.execute", json!({"command": "library.filter", "params": {"text": "p3"}}));
    assert_eq!(offered(&h), ["Bob"]);
    ask(&mut h, "engine.execute", json!({"command": "library.filter", "params": {"text": ""}}));
    h.app.session.commit("delete", Op::SetDeleted { id: PhotoId(4), deleted: true }).unwrap();
    ask(&mut h, "engine.execute", json!({"command": "library.source", "params": {"kind": "recentlyDeleted"}}));
    assert_eq!(offered(&h), ["Cid"]);
}

fn make_folder(h: &mut Headless, name: &str, parent: Option<u64>, names: &[&str]) -> u64 {
    let id = h.app.session.execute("people.createFolder", &json!({"name": name, "parent": parent, "names": names})).unwrap()["id"].as_u64().unwrap();
    h.step();
    h.settle(T);
    id
}

fn has(h: &Headless, id: &str) -> bool {
    h.app.widgets.iter().any(|(w, _)| w == id)
}

/// Family holds Ann and, in Cousins, Bob.
#[test]
fn a_folder_of_people_filters_by_anyone_in_it_and_folds() {
    let mut h = app();
    let family = make_folder(&mut h, "Family", None, &["Ann"]);
    let cousins = make_folder(&mut h, "Cousins", Some(family), &["Bob"]);
    let counts = h.app.caches.person_folder_counts(&h.app.session.catalog);
    assert_eq!((counts[&family], counts[&cousins]), (3, 2), "a photo with both counts once");
    click(&mut h, &format!("source:personFolder:{family}"));
    assert_eq!(shown(&mut h), [1, 2, 3]);
    assert!(has(&h, &format!("highlight:personFolder:{family}")) && !has(&h, &format!("highlight:personFolder:{cousins}")));
    ask(&mut h, "ui.clickWidget", json!({"id": "source:person:Cid", "ctrl": true, "cmd": true}));
    assert_eq!(shown(&mut h), [1, 2, 3, 4]);
    ask(&mut h, "ui.clickWidget", json!({"id": format!("source:personFolder:{family}"), "ctrl": true, "cmd": true}));
    assert_eq!(shown(&mut h), [4], "the folder's people leave the filter together");
    click(&mut h, &format!("source:personFolder:{cousins}"));
    assert_eq!(shown(&mut h), [2, 3]);
    click(&mut h, &format!("source:personFolder:{cousins}"));
    assert_eq!(shown(&mut h).len(), 5, "a second click shows everyone again");
    click(&mut h, &format!("personFolderToggle:{family}"));
    assert!(!has(&h, "source:person:Ann") && !has(&h, "source:person:Bob") && has(&h, "source:person:Cid"));
}

#[test]
fn a_folder_is_made_renamed_and_deleted_from_the_sidebar() {
    let mut h = app();
    click(&mut h, "icon:personFolderNew");
    let Some(crate::state::Dialog::PersonFolder { name, .. }) = &mut h.app.ui.dialog else { panic!("{:?}", h.app.ui.dialog) };
    *name = "Family".into();
    click(&mut h, "button:dialogOk");
    let id = *h.app.session.catalog.person_folders().keys().next().expect("made");
    let row = format!("source:personFolder:{id}");
    assert!(has(&h, &row), "an empty folder is listed");
    ask(&mut h, "ui.clickWidget", json!({"id": "source:person:Ann", "button": "right"}));
    click(&mut h, "personRow:move");
    click(&mut h, &format!("personRow:move:{id}"));
    assert_eq!(h.app.session.catalog.person_folders()[&id].people, ["Ann"]);
    ask(&mut h, "ui.clickWidget", json!({"id": row, "button": "right"}));
    click(&mut h, "personFolder:delete");
    assert!(h.app.session.catalog.person_folders().is_empty() && has(&h, "source:person:Ann"));
}

fn drag(h: &mut Headless, from: &str, to: &str) {
    let to = hold(h, from, to);
    release(h, to);
}

/// Presses on `from` and moves to `to` with the button held: where it is.
fn hold(h: &mut Headless, from: &str, to: &str) -> egui::Pos2 {
    let at = |h: &Headless, id: &str| h.app.widgets.iter().find(|(w, _)| w == id).map(|(_, r)| r.center()).unwrap_or_else(|| panic!("no {id}"));
    let (from, to) = (at(h, from), at(h, to));
    h.app.synthetic.push(egui::Event::PointerMoved(from));
    h.app.synthetic.push(button(from, true));
    for i in 1..=12 {
        h.app.synthetic.push(egui::Event::PointerMoved(from + (to - from) * (i as f32 / 8.0).min(1.0)));
    }
    h.settle(T);
    h.step();
    h.step();
    to
}

fn button(pos: egui::Pos2, pressed: bool) -> egui::Event {
    egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed, modifiers: Default::default() }
}

fn release(h: &mut Headless, at: egui::Pos2) {
    h.app.synthetic.push(button(at, false));
    h.settle(T);
    h.step();
    h.step();
}

/// The pointer says a person may be dropped on a folder, not that it may not.
#[test]
fn a_person_held_over_a_folder_may_be_dropped_there() {
    let mut h = app();
    let family = make_folder(&mut h, "Family", None, &[]);
    let at = hold(&mut h, "source:person:Ann", &format!("source:personFolder:{family}"));
    // (the framework settles the pointer after the app's pass: what it settled on, not what the app asked for)
    let refused = craft::behavior::Cursor::System(craft::behavior::CursorIcon::NotAllowed);
    assert_ne!(craft::ui::runtime::cursor::current(&h.view.ctx), Some(refused));
    release(&mut h, at);
    assert_eq!(h.app.session.catalog.person_folders()[&family].people, ["Ann"]);
}

/// Shift-click takes everyone from the row clicked before to this one; with Ctrl/Cmd too, they join those chosen.
#[test]
fn shift_click_chooses_the_people_in_between() {
    let mut h = app();
    click(&mut h, "source:person:Ann");
    ask(&mut h, "ui.clickWidget", json!({"id": "source:person:Cid", "shift": true}));
    assert_eq!(highlighted(&h), ["Ann", "Bob", "Cid"]);
    ask(&mut h, "ui.clickWidget", json!({"id": "source:person:Bob", "shift": true}));
    assert_eq!(highlighted(&h), ["Ann", "Bob"], "from the same start");
    click(&mut h, "source:person:Cid");
    ask(&mut h, "ui.clickWidget", json!({"id": "source:person:Bob", "shift": true, "ctrl": true, "cmd": true}));
    assert_eq!(highlighted(&h), ["Bob", "Cid"]);
}

/// Dragging one of several people chosen takes them all.
#[test]
fn a_person_dragged_with_others_chosen_takes_them_along() {
    let mut h = app();
    let family = make_folder(&mut h, "Family", None, &[]);
    click(&mut h, "source:person:Ann");
    ask(&mut h, "ui.clickWidget", json!({"id": "source:person:Cid", "ctrl": true, "cmd": true}));
    drag(&mut h, "source:person:Cid", &format!("source:personFolder:{family}"));
    let mut inside = h.app.session.catalog.person_folders()[&family].people.clone();
    inside.sort();
    assert_eq!(inside, ["Ann", "Cid"]);
}

/// A folder chosen lights up the folder, not the people in it, so one of them dragged out goes alone.
#[test]
fn someone_dragged_out_of_a_chosen_folder_goes_alone() {
    let mut h = app();
    let family = make_folder(&mut h, "Family", None, &["Ann", "Bob"]);
    let work = make_folder(&mut h, "Work", None, &[]);
    click(&mut h, &format!("source:personFolder:{family}"));
    assert!(highlighted(&h).is_empty(), "{:?}", highlighted(&h));
    drag(&mut h, "source:person:Ann", &format!("source:personFolder:{work}"));
    let folders = h.app.session.catalog.person_folders();
    assert_eq!((folders[&family].people.clone(), folders[&work].people.clone()), (vec!["Bob".to_string()], vec!["Ann".to_string()]));
}
#[test]
fn a_person_or_folder_dragged_onto_a_folder_goes_in_and_onto_the_header_comes_out() {
    let mut h = app();
    let family = make_folder(&mut h, "Family", None, &[]);
    let work = make_folder(&mut h, "Work", None, &[]);
    let row = |id: u64| format!("source:personFolder:{id}");
    drag(&mut h, "source:person:Ann", &row(family));
    assert_eq!(h.app.session.catalog.person_folders()[&family].people, ["Ann"]);
    assert!(h.app.ui.dragging_person.is_none() && shown(&mut h).len() == 5, "a drag is no click");
    drag(&mut h, &row(work), &row(family));
    assert_eq!(h.app.session.catalog.person_folders()[&work].parent, Some(family));
    drag(&mut h, &row(family), &row(work));
    assert_eq!(h.app.session.catalog.person_folders()[&family].parent, None, "not into something inside it");
    drag(&mut h, "source:person:Ann", "sidebarSection:people");
    drag(&mut h, &row(work), "sidebarSection:people");
    let folders = h.app.session.catalog.person_folders();
    assert!(folders.values().all(|f| f.parent.is_none() && f.people.is_empty()), "{folders:?}");
}

/// However wide the window, the last control of the filter bar is on the bar: what does not fit goes to a row below.
#[test]
fn the_filter_bar_never_runs_off_its_end() {
    let mut h = app();
    for width in (1300..2700).step_by(100) {
        ask(&mut h, "ui.resize", json!({"width": width, "height": 1000}));
        let rect = |id: &str| h.app.widgets.iter().find(|(w, _)| w == id).map(|(_, r)| *r).unwrap_or_else(|| panic!("{id} at {width}"));
        let (bar, last) = (rect("filterbar"), rect("button:filterPresets"));
        assert!(last.right() <= bar.right(), "{width}: {last:?} in {bar:?}");
    }
}
