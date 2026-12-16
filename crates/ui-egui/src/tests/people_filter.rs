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

/// Photo 1 has Ann, 2 Ann and Bob, 3 Bob, 4 Cid and 5 nobody.
fn app() -> Headless {
    let mut s = Session::new();
    for (id, names) in [(1, vec!["Ann"]), (2, vec!["Ann", "Bob"]), (3, vec!["Bob"]), (4, vec!["Cid"]), (5, vec![])] {
        let mut p = Photo::new(PhotoId(id), Source::Demo { scene: 0 }, &format!("p{id}.jpg"), "JPEG", 64, 64, "2026-11-19T00:00:00");
        for (i, name) in names.into_iter().enumerate() {
            let x0 = 0.1 + 0.4 * i as f64;
            p.meta.regions.push(lightcraft_meta::Region {
                rect: lightcraft_meta::Rect { x0, y0: 0.2, x1: x0 + 0.2, y1: 0.5 },
                kind: lightcraft_meta::RegionKind::Face,
                name: Some(name.into()),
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

/// However wide the window, the last control of the filter bar is on the bar: what does not fit goes to a second row.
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
