//! Mouse clicks in the panel: they leave the keys with the photos, and a double-click counts as one.

use craft::ui::contract::Trigger;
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

/// Which press of a double-click a click ends.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::panels) enum Click {
    /// The first, or a click by key or by a screen reader.
    First,
    /// The second, on the control the first one was on.
    Again,
    /// The second, in the place of the first, where another control has come since.
    Stray,
}

/// A press of the main button.
#[derive(Clone, Copy)]
struct Press {
    time: f64,
    at: egui::Pos2,
    /// The control it clicked.
    on: Option<egui::Id>,
}

/// The last press of the main button, wherever it was.
#[derive(Clone, Copy)]
struct Presses {
    last: Press,
    /// The press before it, when that was so short a time ago that the two can be a double-click.
    before: Option<Press>,
    /// The pass that looked for a press last.
    seen: u64,
}

impl Presses {
    fn key() -> egui::Id {
        egui::Id::unique("kw-mouse-presses")
    }

    /// The presses, if the panel was drawn in this pass or the one before: it has missed none.
    fn get(ctx: &egui::Context) -> Option<Self> {
        let pass = ctx.cumulative_pass_nr();
        ctx.data(|d| d.get_temp::<Self>(Self::key())).filter(|p| p.seen.saturating_add(1) >= pass)
    }

    /// What the last press is to the control `id`, when it is the second of a double-click.
    fn second(&self, ctx: &egui::Context, id: egui::Id) -> Option<Click> {
        let before = self.before?;
        if before.on == Some(id) {
            return Some(Click::Again);
        }
        let near = ctx.options(|o| o.input_options.max_click_dist);
        (before.at.distance(self.last.at) <= near).then_some(Click::Stray)
    }
}

/// Notes a press of the main button, for [`click`]. Called once, before anything in the panel is drawn.
pub(super) fn note_press(ui: &egui::Ui) {
    if measuring(ui) {
        return;
    }
    let ctx = ui.ctx();
    let pass = ctx.cumulative_pass_nr();
    let known = Presses::get(ctx);
    if known.is_some_and(|p| p.seen == pass) {
        return;
    }
    let pressed =
        ui.input(|i| i.pointer.primary_pressed().then(|| i.pointer.interact_pos()).flatten().map(|at| Press { time: i.time, at, on: None }));
    let presses = match (pressed, known) {
        (Some(last), known) => {
            let delay = ctx.options(|o| o.input_options.max_double_click_delay);
            Presses { last, before: known.map(|p| p.last).filter(|p| last.time - p.time <= delay), seen: pass }
        }
        (None, Some(known)) => Presses { seen: pass, ..known },
        (None, None) => return,
    };
    ctx.data_mut(|d| d.insert_temp(Presses::key(), presses));
}

/// What a click on `response` in this pass is. Asked once, when the control was clicked: it notes which control that was.
pub(in crate::panels) fn click(response: &egui::Response) -> Click {
    let ctx = &response.ctx;
    if !ctx.input(|i| i.pointer.primary_released()) {
        return Click::First;
    }
    let Some(mut presses) = Presses::get(ctx) else { return Click::First };
    let click = presses.second(ctx, response.id).unwrap_or(Click::First);
    presses.last.on = (click != Click::Stray).then_some(response.id);
    ctx.data_mut(|d| d.insert_temp(Presses::key(), presses));
    click
}

/// Whether a click on `response` in this pass counts: a double-click counts as one click, also when the first press has
/// brought another control under the pointer. Asked as [`click`] is.
pub(in crate::panels) fn once(response: &egui::Response) -> bool {
    click(response) == Click::First
}

/// How `opener` opens its menu: with a click, which closes it again. The second press of a double-click does neither.
pub(super) fn opens_menu(opener: &egui::Response) -> Trigger {
    let ctx = &opener.ctx;
    let second = ctx.input(|i| i.pointer.primary_pressed()) && Presses::get(ctx).is_some_and(|p| p.second(ctx, opener.id).is_some());
    if second { Trigger::Manual } else { Trigger::Click }
}
