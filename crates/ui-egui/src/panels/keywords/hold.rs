//! Keeps All Keywords where it is on screen while the boxes above it change height.

use egui::Rect;

use super::edit_text::ENTER_FIELD;
use super::field_focused;
use crate::widgets::measuring;

/// The panel's scroll area, its offset as the last pass started, and how far
/// [`hold_list_in_place`] asks it to move.
pub(in crate::panels) const AREA: &str = "right-scroll-id";
pub(in crate::panels) const OFFSET: &str = "right-scroll-offset";
const HOLD: &str = "right-scroll-hold";
pub(in crate::panels) const ENDED: &str = "right-scroll-ended";

/// Where [`hold_list_in_place`] holds the panel: its offset as the pass before started, moved by as much as
/// the boxes grew. Set on the scroll area as it starts, so the pass drawn again shows the list
/// in place (a scroll asked for during a pass only lands a frame later).
pub(in crate::panels) fn held_offset(ctx: &egui::Context) -> Option<f32> {
    let (grew, asked) = ctx.data_mut(|d| d.remove_temp::<(f32, u64)>(egui::Id::unique(HOLD)))?;
    if asked.checked_add(1) != Some(ctx.cumulative_pass_nr()) {
        return None;
    }
    Some((offset(ctx)? + grew).max(0.0)).filter(|o| o.is_finite())
}

/// The panel's scroll offset as this pass (or the one before, asked before the panel is drawn) started.
fn offset(ctx: &egui::Context) -> Option<f32> {
    ctx.data(|d| d.get_temp::<f32>(egui::Id::unique(OFFSET)))
}

/// The boxes above the list, as the last pass drew them.
#[derive(Clone, Copy)]
struct Above {
    height: f32,
    pass: u64,
    /// The library they are of ([`lightcraft_engine::Session::library_generation`]).
    library: u64,
    /// A photo was selected.
    photo: bool,
    /// Without a photo: the room the first box keeps, because the panel could not slide back far enough to hold
    /// the list ([`kept_room`]).
    room: f32,
    /// Without a photo: the panel slid back to hold the list as the selection went.
    slid: bool,
}

impl Above {
    fn key() -> egui::Id {
        egui::Id::unique("kw-box-height")
    }
}

/// How much taller than its contents the first box is while no photo of `library` is selected.
pub(super) fn kept_room(ctx: &egui::Context, library: u64) -> f32 {
    let pass = ctx.cumulative_pass_nr();
    // (a measuring run may come after the real draw of the same pass)
    let fresh = |a: &Above| !a.photo && a.library == library && (a.pass == pass || a.pass.checked_add(1) == Some(pass));
    ctx.data(|d| d.get_temp::<Above>(Above::key())).filter(fresh).map_or(0.0, |a| a.room)
}

/// Keeps All Keywords where it is on screen when the boxes above it (starting at `top`) grow or shrink.
///
/// When the last photo is deselected or one is selected again (`photo`: whether one is), the list always holds. Going to
/// no photo the boxes shrink: the panel slides back as far as it can, and the first box keeps the rest as empty room.
/// Coming back it slides forward again, except at the very top of a panel that never slid, where the boxes grow in
/// sight.
///
/// Another `library` than on the pass before has another list, with no place to hold.
///
/// Otherwise (a keyword ticked or unticked in the list, another selection) it holds only while the boxes' top is scrolled
/// out of sight (at the top of the panel they are watched growing) and while the change does not come from the boxes
/// themselves (the pointer on them, typing in a field, or a key that took the focused keyword off: the panel then follows
/// the focus). Without it a long tree slides away from under the pointer by a
/// row of keywords each time.
pub(super) fn hold_list_in_place(ui: &mut egui::Ui, top: f32, photo: bool, library: u64) {
    // A sizing or measuring run draws the boxes at another width and height than the real pass: its numbers are not
    // the boxes', and would make the real pass look like they had grown.
    if measuring(ui) {
        return;
    }
    let pass = ui.ctx().cumulative_pass_nr();
    // (as drawn on the pass before: a height from an earlier visit to the panel says nothing)
    let before = ui.data(|d| d.get_temp::<Above>(Above::key())).filter(|a| a.library == library && a.pass.checked_add(1) == Some(pass));
    let height = ui.cursor().top() - top;
    let (room, slid) = before.filter(|_| !photo).map_or((0.0, false), |a| (a.room, a.slid));
    let mut now = Above { height, pass, library, photo, room, slid };
    if let Some(before) = before {
        let grew = height - before.height;
        if !grew.is_finite() || grew.abs() < 0.5 {
            // nothing to hold against
        } else if before.photo == photo {
            if !in_sight_or_worked_in(ui, top, before.height) {
                slide(ui, grew);
            }
        } else {
            let at = offset(ui.ctx()).unwrap_or(0.0);
            if photo {
                if before.slid || at > 0.5 {
                    slide(ui, grew);
                }
            } else {
                let back = (-grew).min(at);
                now.room = (-grew - back).max(0.0);
                now.slid = back > 0.5;
                slide(ui, -back);
            }
        }
    }
    ui.data_mut(|d| d.insert_temp(Above::key(), now));
}

/// The boxes' top is in sight, or they are what is being worked in: they are watched as they change.
fn in_sight_or_worked_in(ui: &egui::Ui, top: f32, height: f32) -> bool {
    if top >= ui.clip_rect().top() - 0.5 {
        return true;
    }
    // (only the part in sight: the pointer on the top bar above half-hidden boxes isn't on them)
    let boxes = Rect::from_x_y_ranges(ui.max_rect().x_range(), top..=top + height).intersect(ui.clip_rect());
    ui.input(|i| i.pointer.latest_pos()).is_some_and(|p| boxes.contains(p))
        || field_focused(ui.ctx())
        || crate::text_field::focused(ui.ctx(), ENTER_FIELD)
        || super::keys::focus_moved(ui.ctx())
}

/// Draws the pass again at once with the panel scrolled on by `by`, so the list never shows a frame out of place.
fn slide(ui: &mut egui::Ui, by: f32) {
    let pass = ui.ctx().cumulative_pass_nr();
    ui.data_mut(|d| d.insert_temp(egui::Id::unique(HOLD), (by, pass)));
    ui.ctx().request_discard("All Keywords holds its place");
}
