//! A selected collapsed stack is all its photos: what a command given to the selection reaches.

use lightcraft_catalog::{Flag, PhotoId};
use serde_json::json;

use crate::{Selection, Session};

/// The demo library, its first six photos unflagged and in two collapsed stacks of three, nothing selected but the
/// first stack's top.
fn stacked() -> (Session, [PhotoId; 3], [PhotoId; 3]) {
    let mut s = super::demo();
    let vis = s.visible_cloned();
    let (one, two) = ([vis[0], vis[1], vis[2]], [vis[3], vis[4], vis[5]]);
    for stack in [one, two] {
        let ids = stack.map(|id| id.0);
        // (the demo photos come with flags)
        s.execute("photo.unflag", &json!({"ids": ids})).unwrap();
        s.execute("stack.group", &json!({"ids": ids, "top": ids[0]})).unwrap();
    }
    s.selection = Selection::single(one[0]);
    (s, one, two)
}

fn flags(s: &Session, of: [PhotoId; 3]) -> [Flag; 3] {
    of.map(|id| s.catalog.photo(id).unwrap().flag)
}

fn deleted(s: &Session, of: [PhotoId; 3]) -> [bool; 3] {
    of.map(|id| s.catalog.photo(id).unwrap().deleted)
}

#[test]
fn select_all_then_a_flag_or_delete_leaves_nothing_behind() {
    for (command, filter) in [("photo.pick", "none"), ("photo.reject", "none"), ("photo.unflag", "pick"), ("photo.delete", "none")] {
        let (mut s, one, two) = stacked();
        if filter == "pick" {
            s.execute("photo.pick", &json!({"ids": one.iter().chain(&two).map(|id| id.0).collect::<Vec<_>>()})).unwrap();
        }
        s.execute("library.filter", &json!({"flag": filter})).unwrap();
        s.execute("library.selectAll", &json!({})).unwrap();
        s.execute(command, &json!({})).unwrap();
        assert!(s.visible().is_empty(), "{command} left photos in the view");
    }
}

#[test]
fn a_command_on_a_collapsed_stack_reaches_every_photo_in_one_undo_step() {
    let (mut s, stack, other) = stacked();
    for (command, flag) in [("photo.pick", Flag::Pick), ("photo.reject", Flag::Reject)] {
        assert_eq!(s.execute(command, &json!({})).unwrap()["changed"], 3);
        assert_eq!(flags(&s, stack), [flag; 3]);
        assert_eq!(flags(&s, other), [Flag::None; 3], "the stack that is not selected is left alone");
        s.execute("edit.undo", &json!({})).unwrap();
        assert_eq!(flags(&s, stack), [Flag::None; 3]);
    }
    s.execute("photo.rate", &json!({"rating": 4})).unwrap();
    s.execute("photo.setMeta", &json!({"addKeywords": ["whole stack"]})).unwrap();
    s.execute("develop.quickAdjust", &json!({"control": "light.exposure", "delta": 0.5})).unwrap();
    for id in stack {
        let photo = s.catalog.photo(id).unwrap();
        assert_eq!(photo.rating, 4);
        assert!(photo.meta.keywords.iter().any(|k| k == "whole stack"));
        assert!(s.develop_of(id).unwrap().light.exposure > 0.0);
    }
    s.execute("photo.delete", &json!({})).unwrap();
    assert_eq!((deleted(&s, stack), deleted(&s, other)), ([true; 3], [false; 3]));
}

#[test]
fn auto_sync_and_sync_reach_the_photos_folded_under_the_active_one() {
    let (mut s, stack, _) = stacked();
    let exposure = |s: &Session| stack.map(|id| s.develop_of(id).unwrap().light.exposure);
    s.execute("develop.set", &json!({"control": "light.exposure", "value": 1.0})).unwrap();
    assert_ne!(exposure(&s)[0], exposure(&s)[1], "without Auto Sync an edit is the open photo's");
    s.execute("develop.sync", &json!({})).unwrap();
    assert_eq!(exposure(&s), [exposure(&s)[0]; 3]);
    s.execute("develop.autoSync", &json!({"on": true})).unwrap();
    s.execute("develop.set", &json!({"control": "light.exposure", "value": 2.0})).unwrap();
    assert_eq!(exposure(&s), [2.0; 3]);
}

#[test]
fn an_open_stack_and_named_photos_are_the_photos_themselves() {
    let (mut s, stack, _) = stacked();
    s.execute("photo.reject", &json!({"ids": [stack[0].0]})).unwrap();
    assert_eq!(flags(&s, stack), [Flag::Reject, Flag::None, Flag::None], "ids name exactly those photos");
    s.execute("stack.toggle", &json!({"collapsed": false})).unwrap();
    s.selection = Selection::single(stack[1]);
    s.execute("photo.pick", &json!({})).unwrap();
    assert_eq!(flags(&s, stack), [Flag::Reject, Flag::Pick, Flag::None]);
}

#[test]
fn photos_the_filter_hides_are_not_part_of_the_selected_stack() {
    let (mut s, stack, _) = stacked();
    s.execute("photo.reject", &json!({"ids": [stack[1].0, stack[2].0]})).unwrap();
    s.execute("photo.pick", &json!({"ids": [stack[0].0]})).unwrap();
    s.execute("library.filter", &json!({"flag": "reject"})).unwrap();
    assert!(s.visible().contains(&stack[1]), "the first reject stands in for the stack");
    s.selection = Selection::single(stack[1]);
    s.execute("photo.delete", &json!({})).unwrap();
    assert_eq!(deleted(&s, stack), [false, true, true], "the pick stays");
}

#[test]
fn output_and_taking_out_of_the_stack_use_the_photo_that_is_shown() {
    let (mut s, stack, other) = stacked();
    s.selection = Selection { ids: vec![stack[0], other[0]], active: Some(stack[0]) };
    assert_eq!(s.shown_targets(&json!({})).unwrap(), [stack[0], other[0]], "export, print and editors");
    s.execute("stack.remove", &json!({})).unwrap();
    assert!(s.catalog.stack_of(stack[0]).is_none());
    assert_eq!(s.catalog.stack_of(stack[1]).map(|st| st.photos.clone()), Some(vec![stack[1], stack[2]]));
}
