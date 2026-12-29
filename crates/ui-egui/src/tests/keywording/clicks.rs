//! Clicks in the panel: what was clicked stays under the pointer, and a double-click counts as one.

use egui::{Pos2, Rect};
use serde_json::json;

use super::{all_have, ask, choose_a_set, count, give, has, keywords_of, none_has, rect, two_selected, typed};
use crate::headless::Headless;

/// A keyword whose capsule takes a line of its own, so that it makes the first box taller.
fn long(n: usize) -> String {
    format!("a keyword with quite a long name {n:02}")
}

/// Where the keyword `long(1)` can be clicked: in the set, in Suggestions and in All Keywords.
fn places() -> [String; 3] {
    ["kwSet:1".to_owned(), format!("kwSuggest:{}", long(1)), format!("keywordCheck:{}", long(1))]
}

/// The panel in a window `height` tall, with `long(1)` to `long(3)` in the library and `target` there to be clicked, and in
/// sight.
fn panel_with(target: &str, height: f32) -> (Headless, Vec<u64>) {
    let (mut h, ids) = two_selected();
    let names: Vec<String> = (1..=3).map(long).collect();
    for name in &names {
        ask(&mut h, "engine.execute", json!({"command": "keyword.create", "params": {"name": name}}));
    }
    h.app.session.recent_keywords = names.clone();
    if target.starts_with("kwSet:") {
        choose_a_set(&mut h, &names.iter().map(String::as_str).collect::<Vec<_>>());
    }
    ask(&mut h, "ui.resize", json!({"width": 1400, "height": height}));
    if target.starts_with("keywordCheck:") {
        crate::tests::keyword_list::scroll_row_to(&mut h, &target.replace("Check", "Row"), 500.0);
        glide(&mut h);
    } else if rect(&h, target).bottom() > height - 60.0 {
        let below = rect(&h, target).bottom() - height + 60.0;
        scroll(&mut h, below);
    }
    (h, ids)
}

/// Scrolls the panel down by `by`.
fn scroll(h: &mut Headless, by: f32) {
    let panel = rect(h, "panel:right_panel").center();
    ask(h, "ui.move", json!({"x": panel.x, "y": panel.y}));
    ask(h, "ui.scroll", json!({"dx": 0, "dy": -by}));
    glide(h);
}

/// Runs the frames the wheel glides over.
fn glide(h: &mut Headless) {
    for _ in 0..60 {
        h.step();
    }
}

/// Clicks at `at`, whatever is there, `presses` times in quick succession.
fn click_at(h: &mut Headless, at: Pos2, presses: u32) {
    ask(h, "ui.click", json!({"x": at.x, "y": at.y, "count": presses}));
}

/// Moves the pointer off the panel.
fn leave(h: &mut Headless) {
    ask(h, "ui.move", json!({"x": 500, "y": 500}));
}

/// How tall the first box is under its title.
pub(super) fn first_box(h: &Headless) -> f32 {
    rect(h, "section:keywordSet").top() - rect(h, "keywordScope").bottom()
}

fn same_place(a: Rect, b: Rect) -> bool {
    (a.min - b.min).length() < 1.0 && (a.max - b.max).length() < 1.0
}

// Given a keyword of the set, of Suggestions or of All Keywords, in a window lower than the panel and in one taller,
// when it is clicked, which gives the first box a line, and clicked again at the same spot,
// then the second click takes the same keyword off. Once the pointer has left the panel, one that has room for everything
// is at its top again.
#[test]
fn two_clicks_at_one_spot_act_on_one_keyword() {
    for height in [760.0, 2400.0] {
        for target in places() {
            let (mut h, ids) = panel_with(&target, height);
            let what = format!("{target} in {height}");
            let had = keywords_of(&h, ids[1]);
            let (row, title, tall) = (rect(&h, &target), rect(&h, "keywordScope").top(), first_box(&h));
            click_at(&mut h, row.center(), 1);
            assert!(all_have(&h, &ids, &long(1)), "{what}: the first click gives the keyword");
            assert!(first_box(&h) > tall + 10.0, "{what}: the first box grew");
            assert!(same_place(rect(&h, &target), row), "{what}: it stays under the pointer: {:?}, was {row:?}", rect(&h, &target));
            click_at(&mut h, row.center(), 1);
            assert_eq!(keywords_of(&h, ids[1]), had, "{what}: the second click takes the same keyword off");
            assert!(same_place(rect(&h, &target), row), "{what}: and it is there still: {:?}, was {row:?}", rect(&h, &target));
            if height > 2000.0 {
                click_at(&mut h, row.center(), 1);
                assert!(rect(&h, "keywordScope").top() < title - 10.0, "{what}: the panel slid");
                leave(&mut h);
                assert!((rect(&h, "keywordScope").top() - title).abs() < 1.0, "{what}: and is at its top without the pointer");
            }
        }
    }
}

// Given a keyword the photos have, in a panel at its top,
// when a click takes it off, which costs the first box a line the panel can't slide back for,
// then the first box keeps its height, and the next click at the spot gives the same keyword. It is shorter once the
// pointer has left the panel.
#[test]
fn the_first_box_keeps_its_height_until_the_pointer_leaves() {
    for target in ["kwSet:1".to_owned(), format!("keywordCheck:{}", long(1))] {
        let (mut h, ids) = panel_with(&target, 2400.0);
        give(&mut h, &ids, &[long(1), long(2), long(3)]);
        let (row, tall) = (rect(&h, &target), first_box(&h));
        click_at(&mut h, row.center(), 1);
        assert!(none_has(&h, &ids, &long(1)), "{target}: the click takes the keyword off");
        assert!(same_place(rect(&h, &target), row), "{target}: it stays under the pointer: {:?}, was {row:?}", rect(&h, &target));
        assert!((first_box(&h) - tall).abs() < 1.0, "{target}: the first box keeps its height");
        click_at(&mut h, row.center(), 1);
        assert!(all_have(&h, &ids, &long(1)), "{target}: the next click gives the same keyword");
        assert!(same_place(rect(&h, &target), row) && (first_box(&h) - tall).abs() < 1.0, "{target}: nothing moved");
        click_at(&mut h, row.center(), 1);
        leave(&mut h);
        assert!(first_box(&h) < tall - 10.0, "{target}: without the pointer the first box is as tall as what is in it");
        assert!(rect(&h, &target).top() < row.top() - 10.0, "{target}: and the rest moves up");
    }
}

// Given the pointer on a place of the set, in a panel at its top or scrolled a little,
// when keywords come and go by a command, by a key, also right after a click, or by typing,
// then the panel doesn't slide: the first box changes in sight and pushes what is under it.
#[test]
fn keys_typing_and_commands_do_not_slide_the_panel() {
    for scrolled in [0.0, 40.0] {
        let (mut h, ids) = panel_with("kwSet:1", 760.0);
        scroll(&mut h, scrolled);
        ask(&mut h, "ui.hoverWidget", json!({"id": "kwSet:1"}));
        let title = rect(&h, "keywordScope").top();
        let changes: [(&str, &str, serde_json::Value); 4] = [
            ("a command", "engine.execute", json!({"command": "photo.setMeta", "params": {"ids": ids, "addKeywords": [long(1)]}})),
            ("a key", "ui.key", json!({"key": "2", "alt": true})),
            ("the key again", "ui.key", json!({"key": "2", "alt": true})),
            ("a command back", "engine.execute", json!({"command": "photo.setMeta", "params": {"ids": ids, "removeKeywords": [long(1)]}})),
        ];
        for (what, method, params) in changes {
            let set = rect(&h, "kwSet:1").top();
            ask(&mut h, method, params);
            assert!((rect(&h, "keywordScope").top() - title).abs() < 1.0, "{what}, scrolled {scrolled}: the panel stays");
            assert!((rect(&h, "kwSet:1").top() - set).abs() > 10.0, "{what}, scrolled {scrolled}: the first box changed in sight");
        }
        let at = rect(&h, "kwSet:1").center();
        click_at(&mut h, at, 1);
        let (slid, set) = (rect(&h, "keywordScope").top(), rect(&h, "kwSet:1").top());
        assert!(slid < title - 10.0, "scrolled {scrolled}: the click slides it");
        ask(&mut h, "ui.key", json!({"key": "2", "alt": true}));
        assert!((rect(&h, "keywordScope").top() - slid).abs() < 1.0, "a key after the click, scrolled {scrolled}: the panel stays");
        assert!(rect(&h, "kwSet:1").top() > set + 10.0, "a key after the click, scrolled {scrolled}: the first box grew in sight");
    }
    let (mut h, ids) = panel_with("kwSet:1", 760.0);
    let (title, set) = (rect(&h, "keywordScope").top(), rect(&h, "kwSet:1").top());
    typed(&mut h, &long(4));
    ask(&mut h, "ui.key", json!({"key": "Enter"}));
    assert!(all_have(&h, &ids, &long(4)));
    assert!((rect(&h, "keywordScope").top() - title).abs() < 1.0 && rect(&h, "kwSet:1").top() > set + 10.0, "typing pushes the set down");
}

// A double-click gives a keyword as one click does, and the row stays under the pointer.
#[test]
fn a_double_click_on_a_keyword_gives_it_once() {
    for target in places() {
        let (mut h, ids) = panel_with(&target, 1600.0);
        let row = rect(&h, &target);
        click_at(&mut h, row.center(), 2);
        assert!(all_have(&h, &ids, &long(1)), "{target}");
        assert!(same_place(rect(&h, &target), row), "{target} stays: {:?}, was {row:?}", rect(&h, &target));
    }
}

// Given keywords whose × are one under the other,
// when × of the first is double-clicked, which brings the next one under the pointer,
// then only the first keyword goes. A click of its own then takes off the next.
#[test]
fn a_double_click_on_a_cross_takes_off_one_keyword() {
    let (mut h, ids) = two_selected();
    give(&mut h, &ids, &[long(1), long(2), long(3)]);
    let cross = rect(&h, &format!("keywordChipRemove:{}", long(1)));
    click_at(&mut h, cross.center(), 2);
    assert_eq!(keywords_of(&h, ids[0]), [long(2), long(3)]);
    assert!(rect(&h, &format!("keywordChipRemove:{}", long(2))).contains(cross.center()), "the next × is under the pointer");
    click_at(&mut h, cross.center(), 1);
    assert_eq!(keywords_of(&h, ids[0]), [long(3)]);
}

// A double-click on a keyword's name opens its menu and leaves it open, on a box's title folds the box, on Show N More shows
// all, and on the panel's title folds all the boxes.
#[test]
fn a_double_click_on_the_panels_other_controls_counts_once() {
    let (mut h, ids) = two_selected();
    let at = rect(&h, "keywordChip:beach").center();
    click_at(&mut h, at, 2);
    assert!(has(&h, "keywordChipMenu:show"), "the menu is open");
    ask(&mut h, "ui.key", json!({"key": "Escape"}));
    let at = rect(&h, "section:keywordTagging").center();
    click_at(&mut h, at, 2);
    assert!(h.app.ui.section_folded("keywordTagging"), "the box is shut");
    give(&mut h, &ids, &super::sixteen());
    let shown = count(&h, "keywordChipRemove:");
    let at = rect(&h, "button:keywordChipsAll").center();
    click_at(&mut h, at, 2);
    assert!(shown < 16 && count(&h, "keywordChipRemove:") == 16, "all are shown, not {shown}");
    let at = rect(&h, "section:keywording").center();
    click_at(&mut h, at, 2);
    assert!(h.app.ui.section_folded("keywording"), "all the boxes are shut");
}
