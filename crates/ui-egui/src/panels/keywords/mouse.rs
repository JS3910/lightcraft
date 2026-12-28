//! A mouse click in the panel leaves the keys with the photos.

use craft::ui::runtime::{focus, overlay};

use crate::LightcraftApp;
use crate::panels::scroll_focus::tab_after;
use crate::widgets::measuring;

/// This many frames after a click, or after the menu or dialog it opened has gone, the focus is where the click put it:
/// a right-clicked field has opened its menu, and a menu that closed has given the focus back.
const SETTLED: u64 = 3;

/// A mouse click in the panel whose focus is still to go.
#[derive(Clone, Copy)]
struct Due {
    /// The frame from which on the focus goes.
    frame: u64,
    /// The last pass with the button down, or with a menu or a dialog open. A Tab after it is the panel's; one before it
    /// moved between the fields of the dialog.
    busy: u64,
}

impl Due {
    fn key() -> egui::Id {
        egui::Id::unique("kw-mouse-click")
    }
}

/// Lets go of the keyboard focus after a mouse click in the panel, whichever of its controls was clicked and whichever
/// had the focus, so the arrow keys move between the photos again. Called once, last in the panel: a control in a box
/// has nothing to do for it. The press counts wherever the button goes up, because the focus moves with the press. A menu
/// or a dialog the click opened keeps its keys, Tab too, and what it gives back as it closes is let go of too. A text
/// field keeps the cursor, and Tab after the click keeps what it reached.
pub(super) fn leaves_the_keys_with_the_photos(app: &LightcraftApp, ui: &egui::Ui) {
    if measuring(ui) {
        return;
    }
    let ctx = ui.ctx();
    let (frame, pass) = (ctx.cumulative_frame_nr(), ctx.cumulative_pass_nr());
    let (clicked, held) = ui.input(|i| {
        let button = i.pointer.any_pressed() || i.pointer.any_released();
        (button && i.pointer.interact_pos().is_some_and(|p| ui.clip_rect().contains(p)), i.pointer.any_down())
    });
    let due = ctx.data(|d| d.get_temp::<Due>(Due::key()));
    if !clicked && due.is_none() {
        return;
    }
    if clicked || held || app.ui.dialog.is_some() || overlay::any_open(ctx, overlay::OpenFilter::Keys) {
        ctx.data_mut(|d| d.insert_temp(Due::key(), Due { frame: frame.saturating_add(SETTLED), busy: pass }));
        if clicked {
            ctx.request_repaint();
        }
        return;
    }
    let tabbed = due.is_some_and(|due| tab_after(ctx, due.busy));
    if !tabbed && due.is_some_and(|due| frame < due.frame) {
        ctx.request_repaint();
        return;
    }
    ctx.data_mut(|d| d.remove::<Due>(Due::key()));
    if !tabbed
        && !crate::text_field::typing(ctx)
        && let Some(rec) = focus::focused_rec(ctx)
    {
        ctx.memory_mut(|m| m.surrender_focus(rec.stop.root));
    }
}

/// Whether a mouse click in the panel is about to take the focus from it: nothing in the panel moves it on then.
pub(super) fn clicked(ctx: &egui::Context) -> bool {
    ctx.data(|d| d.get_temp::<Due>(Due::key())).is_some()
}
