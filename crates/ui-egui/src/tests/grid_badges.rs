//! Grid badges under Settings ▸ Interface ▸ Grid: Auto keeps a mostly rated library clean (the
//! stars and the edited mark show on hover and selection), while the decision marks (flag, colour
//! label) stay visible; Always shows everything, Never nothing. And what goes with the marks on a
//! hovered or selected photo: the band under them, and Photo Grid's caption line.

use std::sync::Arc;
use std::time::Duration;

use lightcraft_catalog::{ColorLabel, Flag, Op, Photo, PhotoId, Source};
use lightcraft_engine::Session;
use serde_json::json;

use crate::headless::Headless;
use crate::state::{GridBadges, ViewMode};
use crate::{LightcraftApp, Services};

const T: Duration = Duration::from_secs(30);
const SETTLE: Duration = Duration::from_secs(60);

const RATED: PhotoId = PhotoId(1);
const PICKED: PhotoId = PhotoId(2);
const REJECTED: PhotoId = PhotoId(3);
const EDITED: PhotoId = PhotoId(4);
const PLAIN: PhotoId = PhotoId(5);
const UNRATED_PICK: PhotoId = PhotoId(6);
const FACES: PhotoId = PhotoId(7);

fn library() -> Session {
    let mut s = Session::new();
    for i in 1..=7u64 {
        let name = format!("IMG_{i:03}.jpg");
        let mut p = Photo::new(
            PhotoId(i),
            Source::File { path: format!("/lightcraft-badges-test/{name}") },
            &name,
            "JPEG",
            6000,
            4000,
            "2026-01-01T00:00:00",
        );
        match PhotoId(i) {
            RATED => p.rating = 4,
            PICKED => {
                p.rating = 5;
                p.flag = Flag::Pick;
                p.label = Some(ColorLabel::Red);
            }
            REJECTED => {
                p.flag = Flag::Reject;
                p.label = Some(ColorLabel::Blue);
            }
            EDITED => Arc::make_mut(&mut p.develop).light.exposure = 1.0,
            UNRATED_PICK => p.flag = Flag::Pick,
            FACES => {
                for (x0, name) in [(0.1, Some("Ada")), (0.6, None)] {
                    p.meta.regions.push(lightcraft_meta::Region {
                        rect: lightcraft_meta::Rect { x0, y0: 0.2, x1: x0 + 0.2, y1: 0.5 },
                        kind: lightcraft_meta::RegionKind::Face,
                        name: name.map(str::to_string),
                        ..Default::default()
                    });
                }
            }
            _ => {}
        }
        s.catalog.apply(Op::AddPhoto { photo: Box::new(p) }).unwrap();
    }
    s
}

/// The grid with `badges`, the plain photo selected and the pointer away from every tile.
fn grid(badges: GridBadges) -> Headless {
    let app = LightcraftApp::new(library(), Services { png: None, ..Default::default() });
    let mut h = Headless::new(app, [1200.0, 800.0], 1.0);
    h.app.ui.view = ViewMode::PhotoGrid;
    h.app.ui.settings.grid_badges = badges;
    let r = h.request("engine.execute", json!({"command": "library.select", "params": {"ids": [PLAIN.0]}}), T);
    assert_eq!(r["ok"], true, "{r}");
    h.settle(SETTLE);
    move_to(&mut h, egui::pos2(1.0, 1.0));
    h
}

fn move_to(h: &mut Headless, at: egui::Pos2) {
    h.request("ui.move", json!({"x": at.x, "y": at.y}), T);
    h.settle(SETTLE);
    h.step();
}

fn hover(h: &mut Headless, id: PhotoId) {
    let r = h.request("ui.hoverWidget", json!({"id": format!("thumb:{}", id.0)}), T);
    assert_eq!(r["ok"], true, "{r}");
    h.settle(SETTLE);
    h.step();
}

/// Which marks are drawn on the photo's tile, in a fixed order.
fn marks(h: &Headless, id: PhotoId) -> Vec<&'static str> {
    ["stars", "flag", "label", "edited"].into_iter().filter(|m| h.app.widgets.iter().any(|(w, _)| *w == format!("badge:{m}:{}", id.0))).collect()
}

#[test]
fn auto_hides_the_stars_of_a_photo_that_is_neither_hovered_nor_selected() {
    let h = grid(GridBadges::Auto);
    assert_eq!(marks(&h, RATED), Vec::<&str>::new());
}

#[test]
fn auto_shows_the_stars_while_the_photo_is_hovered_or_selected() {
    let mut h = grid(GridBadges::Auto);
    hover(&mut h, RATED);
    assert_eq!(marks(&h, RATED), ["stars"], "hovered");
    move_to(&mut h, egui::pos2(1.0, 1.0));
    assert_eq!(marks(&h, RATED), Vec::<&str>::new(), "the pointer left");
    let r = h.request("engine.execute", json!({"command": "library.select", "params": {"ids": [RATED.0]}}), T);
    assert_eq!(r["ok"], true, "{r}");
    h.settle(SETTLE);
    assert_eq!(marks(&h, RATED), ["stars"], "selected");
}

#[test]
fn auto_always_shows_the_flag_and_the_colour_label() {
    let mut h = grid(GridBadges::Auto);
    assert_eq!(marks(&h, PICKED), ["flag", "label"], "the stars of a picked photo stay hidden");
    assert_eq!(marks(&h, REJECTED), ["flag", "label"]);
    hover(&mut h, PICKED);
    assert_eq!(marks(&h, PICKED), ["stars", "flag", "label"], "hover adds the stars to the marks");
}

#[test]
fn always_shows_everything_and_never_shows_nothing() {
    let h = grid(GridBadges::Always);
    assert_eq!(marks(&h, RATED), ["stars"]);
    assert_eq!(marks(&h, PICKED), ["stars", "flag", "label"]);
    assert_eq!(marks(&h, EDITED), ["edited"]);
    // (the setting is about ratings and flags: the justified grid has no surround to tint with a
    // colour label, so the label's dot stays, #2164)
    let h = grid(GridBadges::Never);
    for id in [RATED, EDITED] {
        assert_eq!(marks(&h, id), Vec::<&str>::new(), "photo {}", id.0);
    }
    for id in [PICKED, REJECTED] {
        assert_eq!(marks(&h, id), ["label"], "photo {}", id.0);
    }
}

#[test]
fn auto_shows_the_edited_mark_with_the_stars() {
    let mut h = grid(GridBadges::Auto);
    assert_eq!(marks(&h, EDITED), Vec::<&str>::new());
    hover(&mut h, EDITED);
    assert_eq!(marks(&h, EDITED), ["edited"]);
}

fn rect(h: &Headless, id: String) -> egui::Rect {
    h.app.widgets.iter().find(|(w, _)| *w == id).map(|(_, r)| *r).unwrap_or_else(|| panic!("no widget {id}"))
}

#[test]
fn auto_puts_the_flag_at_the_left_when_the_stars_are_hidden() {
    let mut h = grid(GridBadges::Auto);
    let cell = rect(&h, format!("thumb:{}", PICKED.0));
    let flag = rect(&h, format!("badge:flag:{}", PICKED.0));
    assert!(flag.left() - cell.left() < 12.0, "no gap for stars that aren't drawn: flag {flag:?} in {cell:?}");
    hover(&mut h, PICKED);
    let flag = rect(&h, format!("badge:flag:{}", PICKED.0));
    let stars = rect(&h, format!("badge:stars:{}", PICKED.0));
    assert!(flag.left() >= stars.right(), "the flag follows the stars: {flag:?} after {stars:?}");
}

#[test]
fn an_unrated_photos_flag_does_not_move_on_hover() {
    let mut h = grid(GridBadges::Auto);
    let before = rect(&h, format!("badge:flag:{}", UNRATED_PICK.0));
    hover(&mut h, UNRATED_PICK);
    assert_eq!(rect(&h, format!("badge:flag:{}", UNRATED_PICK.0)), before);
}

/// The translucent dark bands painted across the photo's tile.
fn bands(h: &Headless, id: PhotoId) -> Vec<egui::Rect> {
    let cell = rect(h, format!("thumb:{}", id.0));
    let band = |fill: egui::Color32| fill.a() > 0 && fill.a() < 255 && fill == egui::Color32::from_black_alpha(fill.a());
    // (as wide as the photo, which in Square Grid is narrower than its cell)
    let across = |r: egui::Rect| cell.expand(1.0).contains_rect(r) && r.width() > cell.width() / 2.0 && r.height() < cell.height() / 2.0;
    h.view
        .painted_shapes()
        .iter()
        .filter_map(|s| match s {
            egui::epaint::Shape::Rect(r) if band(r.fill) && across(r.rect) => Some(r.rect),
            _ => None,
        })
        .collect()
}

fn caption(h: &Headless, id: PhotoId) -> Option<egui::Rect> {
    h.app.widgets.iter().find(|(w, _)| *w == format!("caption:{}", id.0)).map(|(_, r)| *r)
}

/// A band darkens the photo only under something drawn on it: a photo with no marks, and no
/// caption to write, stays clear under the pointer and when it is selected.
#[test]
fn a_photo_with_nothing_to_show_gets_no_band() {
    let mut h = grid(GridBadges::Auto);
    h.app.ui.show_filenames = false;
    for view in [ViewMode::PhotoGrid, ViewMode::SquareGrid] {
        h.app.ui.view = view;
        h.settle(SETTLE);
        // (the plain photo is the selected one)
        hover(&mut h, PLAIN);
        assert_eq!(bands(&h, PLAIN), Vec::<egui::Rect>::new(), "{view:?}");
        hover(&mut h, RATED);
        assert_eq!(bands(&h, RATED).len(), 1, "{view:?}: the stars keep their band");
    }
}

/// The band of a hovered photo says who is in it, in both grids: the names, then how many faces
/// have none. A photo nobody is hovering or has selected says nothing.
#[test]
fn the_marks_row_says_who_is_in_a_hovered_photo() {
    let mut h = grid(GridBadges::Auto);
    let people = format!("badge:people:{}", FACES.0);
    for view in [ViewMode::PhotoGrid, ViewMode::SquareGrid] {
        h.app.ui.view = view;
        h.settle(SETTLE);
        move_to(&mut h, egui::pos2(1.0, 1.0));
        assert!(!h.app.widgets.iter().any(|(w, _)| *w == people), "{view:?}: neither hovered nor selected");
        hover(&mut h, FACES);
        let (cell, at) = (rect(&h, format!("thumb:{}", FACES.0)), rect(&h, people.clone()));
        assert!(cell.contains_rect(at), "{view:?}: {at:?} is on the photo {cell:?}");
        assert!(h.painted_text().iter().any(|t| t == "Ada, 1 unnamed"), "{view:?}: {:?}", h.painted_text());
        assert!(bands(&h, FACES).iter().any(|band| band.contains_rect(at)), "{view:?}: the text has a band under it");
    }
    // a photo without faces has no such mark
    hover(&mut h, RATED);
    assert!(!h.app.widgets.iter().any(|(w, _)| w.starts_with("badge:people:")));
}

/// Photo Grid has no surround to write the caption in, as Square Grid does: it is a line over the
/// photo while the photo is hovered or selected, and the cell keeps its place and shape.
#[test]
fn photo_grid_writes_the_caption_over_a_hovered_or_selected_photo() {
    let mut h = grid(GridBadges::Auto);
    let cell = rect(&h, format!("thumb:{}", RATED.0));
    assert_eq!(caption(&h, RATED), None, "neither hovered nor selected");
    assert!(caption(&h, PLAIN).is_some(), "the selected photo");
    hover(&mut h, RATED);
    let line = caption(&h, RATED).expect("the hovered photo");
    assert_eq!(rect(&h, format!("thumb:{}", RATED.0)), cell, "the cell does not move or grow");
    assert!(cell.expand(0.5).contains_rect(line), "{line:?} is over the photo {cell:?}");
    let stars = rect(&h, format!("badge:stars:{}", RATED.0));
    assert!(line.bottom() <= stars.top() + 0.5, "on top of the marks: {line:?}, {stars:?}");
    assert!(h.painted_text().iter().any(|t| t == "IMG_001"), "{:?}", h.painted_text());
    // Grid Info picks what the line says, here as in Square Grid
    let r = h.request("engine.execute", json!({"command": "view.gridInfo", "params": {"info": "exposure"}}), T);
    assert_eq!(r["ok"], true, "{r}");
    hover(&mut h, RATED);
    assert!(caption(&h, RATED).is_some() && !h.painted_text().iter().any(|t| t == "IMG_001"), "{:?}", h.painted_text());
    // Square Grid writes it in the surround, not a second time over the photo
    h.app.ui.view = ViewMode::SquareGrid;
    h.settle(SETTLE);
    hover(&mut h, RATED);
    assert_eq!(caption(&h, RATED), None);
    // and the setting turns it off
    h.app.ui.view = ViewMode::PhotoGrid;
    h.app.ui.show_filenames = false;
    h.settle(SETTLE);
    hover(&mut h, RATED);
    assert_eq!(caption(&h, RATED), None);
}
