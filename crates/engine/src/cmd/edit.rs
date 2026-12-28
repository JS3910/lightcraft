use serde_json::json;

use super::{CommandSpec, can_redo, can_undo, cmd};
use crate::{REDO_WITHOUT_TRASH, Session};

pub fn specs() -> Vec<CommandSpec> {
    vec![
        cmd!("edit.undo", "Undo", ["Edit"], Some("Cmd+Z"), "{}", can_undo, |s, _| {
            // (an open drag ends as a step of its own, which is the one to undo then)
            s.refuse_step_while_trashing("edit.undo", s.undo.last().filter(|_| s.interaction.is_none()))?;
            s.end_interaction()?;
            Ok(json!({"undone": s.following_tagging(Session::undo_step)?}))
        }),
        cmd!("edit.redo", "Redo", ["Edit"], Some("Cmd+Shift+Z"), "{}", can_redo, |s, p| {
            let without_trash = p.get(REDO_WITHOUT_TRASH).is_some_and(|v| v == true);
            let redone = s.following_tagging(|s| if without_trash { s.redo_step_without_trash() } else { s.redo_step() })?;
            Ok(json!({"redone": redone}))
        }),
    ]
}
