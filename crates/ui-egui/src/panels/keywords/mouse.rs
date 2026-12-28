//! A mouse click in the panel leaves the keys with the photos.

use craft::ui::runtime::{focus, overlay};

use crate::LightcraftApp;
use crate::panels::scroll_focus::focus_by_keys;
use crate::widgets::measuring;

/// This many frames after a click, or after the menu or dialog it opened has gone, the focus is where the click put it:
/// a right-clicked field has opened its menu, and a menu that closed has given the focus back.
const SETTLED: u64 = 3;

/// Lets go of the keyboard focus after a mouse click in the panel, whichever of its controls was clicked and whichever
/// had the focus, so the arrow keys move between the photos again. Called once, last in the panel: a control in a box
/// has nothing to do for it. A menu or a dialog the click opened keeps its keys, and what it gives back as it closes is
/// let go of too. A text field keeps the cursor, and Tab after the click keeps what it reached.
pub(super) fn leaves_the_keys_with_the_photos(app: &LightcraftApp, ui: &egui::Ui) {
    if measuring(ui) {
        return;
    }
    let ctx = ui.ctx();
    let frame = ctx.cumulative_frame_nr();
    let (released, held) = ui.input(|i| {
        let released = i.pointer.any_released() && i.pointer.interact_pos().is_some_and(|p| ui.clip_rect().contains(p));
        (released, i.pointer.any_down())
    });
    let due = ctx.data(|d| d.get_temp::<u64>(due_key()));
    if !released && due.is_none() {
        return;
    }
    if focus_by_keys(ctx) {
        ctx.data_mut(|d| d.remove::<u64>(due_key()));
        return;
    }
    if released || held || app.ui.dialog.is_some() || overlay::any_open(ctx, overlay::OpenFilter::Keys) {
        ctx.data_mut(|d| d.insert_temp(due_key(), frame.saturating_add(SETTLED)));
        if released {
            ctx.request_repaint();
        }
        return;
    }
    if due.is_some_and(|due| frame < due) {
        ctx.request_repaint();
        return;
    }
    ctx.data_mut(|d| d.remove::<u64>(due_key()));
    if !crate::text_field::typing(ctx)
        && let Some(rec) = focus::focused_rec(ctx)
    {
        ctx.memory_mut(|m| m.surrender_focus(rec.stop.root));
    }
}

/// The frame from which on the focus goes, after a mouse click in the panel.
fn due_key() -> egui::Id {
    egui::Id::unique("kw-mouse-click")
}

/// Whether a mouse click in the panel is about to take the focus from it: nothing in the panel moves it on then.
pub(super) fn clicked(ctx: &egui::Context) -> bool {
    ctx.data(|d| d.get_temp::<u64>(due_key())).is_some()
}
