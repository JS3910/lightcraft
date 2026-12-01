//! "Flag and delete whole stacks" (`library.wholeStacks`): a collapsed stack is flagged and deleted as one thing.

use lightcraft_catalog::{Flag, PhotoId};
use serde_json::{Value, json};

use crate::{Selection, Session};

/// The demo library with its first three photos in a collapsed stack (`[top, second, third]`) and the setting as
/// `on`; the top is selected.
fn stacked(on: bool) -> (Session, [PhotoId; 3]) {
    let mut s = super::demo();
    let vis = s.visible_cloned();
    let stack = [vis[0], vis[1], vis[2]];
    let ids: Vec<u64> = stack.iter().map(|id| id.0).collect();
    s.selection = Selection::single(stack[0]);
    // (the demo photos come with flags)
    s.execute("photo.unflag", &json!({"ids": ids})).unwrap();
    s.execute("stack.group", &json!({"ids": ids, "top": ids[0]})).unwrap();
    assert_eq!(s.execute("library.wholeStacks", &json!({"on": on})).unwrap(), json!({"on": on}));
    s.selection = Selection::single(stack[0]);
    (s, stack)
}

fn flags(s: &Session, of: [PhotoId; 3]) -> [Flag; 3] {
    of.map(|id| s.catalog.photo(id).unwrap().flag)
}

fn ids(reply: &Value) -> Vec<u64> {
    let mut ids: Vec<u64> = reply["ids"].as_array().map(|a| a.iter().filter_map(Value::as_u64).collect()).unwrap_or_default();
    ids.sort_unstable();
    ids
}

fn expand(s: &mut Session, stack: [PhotoId; 3], open: bool) {
    s.execute("stack.toggle", &json!({"ids": [stack[0].0], "collapsed": !open})).unwrap();
}

#[test]
fn with_the_setting_off_a_collapsed_stack_is_its_top_photo() {
    let (mut s, stack) = stacked(false);
    assert_eq!(s.execute("photo.reject", &json!({})).unwrap(), json!({"changed": 1}));
    assert_eq!(flags(&s, stack), [Flag::Reject, Flag::None, Flag::None]);
    s.execute("photo.pick", &json!({})).unwrap();
    assert_eq!(flags(&s, stack), [Flag::Pick, Flag::None, Flag::None]);
    assert_eq!(s.execute("photo.delete", &json!({})).unwrap(), json!({"changed": 1}));
    assert!(s.catalog.photo(stack[0]).unwrap().deleted);
    assert!(!s.catalog.photo(stack[1]).unwrap().deleted && !s.catalog.photo(stack[2]).unwrap().deleted);
}

#[test]
fn a_flag_on_a_collapsed_stack_reaches_every_photo_in_it() {
    let (mut s, stack) = stacked(true);
    let mut all: Vec<u64> = stack.iter().map(|id| id.0).collect();
    all.sort_unstable();
    let reply = s.execute("photo.reject", &json!({})).unwrap();
    assert_eq!((reply["changed"].as_u64(), ids(&reply)), (Some(3), all.clone()), "the reply names the photos it did not have to be told about");
    assert_eq!(flags(&s, stack), [Flag::Reject; 3]);
    // one step back for the whole stack
    s.execute("edit.undo", &json!({})).unwrap();
    assert_eq!(flags(&s, stack), [Flag::None; 3]);
    // a flag that comes to reject by another road is the same
    s.execute("photo.decreaseFlag", &json!({})).unwrap();
    assert_eq!(flags(&s, stack), [Flag::Reject; 3]);
    s.execute("photo.unflag", &json!({})).unwrap();
    assert_eq!(flags(&s, stack), [Flag::None; 3]);
    // a photo outside any stack is flagged alone
    let loose = s.visible_cloned()[1];
    let reply = s.execute("photo.reject", &json!({"ids": [loose.0]})).unwrap();
    assert_eq!(ids(&reply), [loose.0]);
    assert_eq!(flags(&s, stack), [Flag::None; 3]);
}

#[test]
fn a_pick_is_the_photo_kept_of_its_stack() {
    let (mut s, stack) = stacked(true);
    s.execute("photo.pick", &json!({})).unwrap();
    assert_eq!(flags(&s, stack), [Flag::Pick, Flag::Reject, Flag::Reject]);
    // inside the open stack: a second pick keeps the first, a reject or an unflag is that photo's alone
    expand(&mut s, stack, true);
    let reply = s.execute("photo.pick", &json!({"ids": [stack[1].0]})).unwrap();
    assert_eq!(ids(&reply), [stack[1].0], "the third photo is a reject already and the first stays a pick");
    assert_eq!(flags(&s, stack), [Flag::Pick, Flag::Pick, Flag::Reject]);
    s.execute("photo.unflag", &json!({"ids": [stack[2].0]})).unwrap();
    assert_eq!(flags(&s, stack), [Flag::Pick, Flag::Pick, Flag::None]);
    s.execute("photo.reject", &json!({"ids": [stack[1].0]})).unwrap();
    assert_eq!(flags(&s, stack), [Flag::Pick, Flag::Reject, Flag::None]);
    // two photos of one stack picked in one call are both kept, and the third is not
    s.execute("photo.unflag", &json!({"ids": [stack[0].0, stack[1].0]})).unwrap();
    s.execute("photo.pick", &json!({"ids": [stack[0].0, stack[1].0]})).unwrap();
    assert_eq!(flags(&s, stack), [Flag::Pick, Flag::Pick, Flag::Reject]);
    // collapsed again, rejecting the stack rejects its picks too
    expand(&mut s, stack, false);
    s.selection = Selection::single(stack[0]);
    s.execute("photo.reject", &json!({})).unwrap();
    assert_eq!(flags(&s, stack), [Flag::Reject; 3]);
}

#[test]
fn delete_takes_the_photos_of_a_collapsed_stack_that_the_filter_passes() {
    let deleted = |s: &Session, of: [PhotoId; 3]| of.map(|id| s.catalog.photo(id).unwrap().deleted);
    // no filter: the whole stack, in one undo step
    let (mut s, stack) = stacked(true);
    assert_eq!(crate::cmd::library::delete_targets(&mut s, &json!({})).unwrap(), stack, "what a confirmation counts");
    let reply = s.execute("photo.delete", &json!({})).unwrap();
    assert_eq!(reply["changed"], 3);
    assert_eq!(deleted(&s, stack), [true; 3]);
    s.execute("edit.undo", &json!({})).unwrap();
    assert_eq!(deleted(&s, stack), [false; 3]);
    assert_eq!(s.catalog.stack_of(stack[0]).map(|st| st.photos.clone()), Some(stack.to_vec()), "undo puts the stack back");
    // the filter on rejects: the stack shows a reject, and its pick is not deleted with it
    s.execute("photo.pick", &json!({"ids": [stack[0].0]})).unwrap();
    s.execute("library.filter", &json!({"flag": "reject"})).unwrap();
    let shown = s.visible_cloned();
    assert!(shown.contains(&stack[1]) && !shown.contains(&stack[0]), "the first reject stands in for the stack");
    s.selection = Selection::single(stack[1]);
    let reply = s.execute("photo.delete", &json!({})).unwrap();
    assert_eq!(ids(&reply).len(), 2);
    assert_eq!(deleted(&s, stack), [false, true, true]);
    // in an open stack Delete takes the photos named
    let (mut s, stack) = stacked(true);
    expand(&mut s, stack, true);
    s.execute("photo.delete", &json!({"ids": [stack[1].0]})).unwrap();
    assert_eq!(deleted(&s, stack), [false, true, false]);
}

#[test]
fn the_setting_is_asked_for_plainly_and_other_commands_do_not_follow_it() {
    let (mut s, stack) = stacked(true);
    assert!(s.execute("library.wholeStacks", &json!({"on": "yes"})).is_err());
    assert!(s.whole_stacks, "a refused call changes nothing");
    let ratings = |s: &Session| stack.map(|id| s.catalog.photo(id).unwrap().rating);
    let before = ratings(&s);
    let other = if before[0] == 4 { 3 } else { 4 };
    s.execute("photo.rate", &json!({"rating": other})).unwrap();
    assert_eq!(ratings(&s), [other, before[1], before[2]], "a rating is the top photo's alone");
    assert_eq!(s.execute("library.wholeStacks", &json!({})).unwrap(), json!({"on": false}), "no value toggles");
}
