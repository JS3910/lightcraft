//! The Unnamed faces' boxes without a clear face: they lie at the end of the grid under a line that says so, on rows of their own,
//! and are worked with like any other tile. The order is the engine's, with a tiny recognition model.

use std::time::Duration;

use lightcraft_geom::Rect;
use serde_json::json;

use super::unnamed_ordering::recognising;
use super::unnamed_tiles::{picture, region};
use crate::headless::Headless;

const T: Duration = Duration::from_secs(20);
const LINE: &str = "unnamed:last";

/// Draw frames until the list on screen is in its final order.
fn settled(h: &mut Headless) {
    for _ in 0..400 {
        h.step();
        if h.app.caches.unnamed.as_ref().is_some_and(|(_, l)| l.complete) {
            h.settle(T);
            return;
        }
    }
    panic!("the list never settled");
}

/// Where a widget lies: left, top and bottom.
fn place(h: &mut Headless, id: &str) -> Option<(f64, f64, f64)> {
    let r = h.request("ui.widgets", json!({"filter": id}), T);
    let found = r["result"].as_array()?.iter().find(|w| w["id"] == id)?["rect"].clone();
    let (x, y, h) = (found[0].as_f64()?, found[1].as_f64()?, found[3].as_f64()?);
    Some((x, y, y + h))
}

#[test]
fn boxes_without_a_clear_face_lie_under_a_line_at_the_end_and_are_worked_with_like_any_other() {
    let (mut h, [p0, p1, p2], _, dir) = recognising("last-boxes");
    let rect = |x: f64| -> Rect { region(x, None).rect };
    // the face suggested Ann Lee would be the first tile
    h.app.session.test_face_look(p0, &rect(0.5), 0.1);
    h.app.session.test_face_look(p1, &rect(0.6), 0.2);
    h.app.session.test_face_look(p1, &rect(0.3), 0.9);
    h.view.ctx.enable_accesskit();
    h.request("ui.set", json!({"view": "people"}), T);
    settled(&mut h);
    let at = |h: &mut Headless, id: &str| place(h, id).unwrap_or_else(|| panic!("{id} is on screen"));
    let line = at(&mut h, LINE);
    // clear, and one that was not measured: above the line
    for id in [picture(p1, 0), picture(p2, 0)] {
        assert!(at(&mut h, &id).2 <= line.1, "{id} lies above the line");
    }
    let (first, second) = (at(&mut h, &picture(p1, 1)), at(&mut h, &picture(p0, 1)));
    assert!(first.1 >= line.2 && second.1 >= line.2, "the two without a clear face lie under it");
    assert!((first.0 - at(&mut h, &picture(p1, 0)).0).abs() < 1.0 && first.0 < second.0, "from the left edge, the clearest first");
    let said = crate::i18n::tr("Boxes without a clear face, the clearest first");
    let tree = h.view.accesskit.as_ref().expect("an accessibility tree");
    assert!(tree.nodes.iter().any(|(_, n)| n.label().or(n.value()).is_some_and(|l| l == said)), "a screen reader is told where they start");

    // selected and named as the other tiles are
    let r = h.request("ui.clickWidget", json!({"id": picture(p0, 1)}), T);
    assert_eq!(r["ok"], true, "{r}");
    settled(&mut h);
    let r = h.request("ui.clickWidget", json!({"id": format!("unnamed-face-confirm:{}:1", p0.0)}), T);
    assert_eq!(r["ok"], true, "{r}");
    settled(&mut h);
    assert_eq!(h.app.session.catalog.photo(p0).unwrap().meta.regions[1].name.as_deref(), Some("Ann Lee"));
    // its cross takes the last box away, and the line goes with it
    let r = h.request("ui.clickWidget", json!({"id": format!("unnamed-face-hide:{}:1", p1.0)}), T);
    assert_eq!(r["ok"], true, "{r}");
    settled(&mut h);
    assert_eq!(h.app.session.catalog.photo(p1).unwrap().meta.regions.len(), 1);
    assert!(place(&mut h, LINE).is_none(), "no box without a clear face is left");
    drop(h);
    let _ = std::fs::remove_dir_all(dir);
}
