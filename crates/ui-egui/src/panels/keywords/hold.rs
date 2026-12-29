//! Keeps what was clicked in the panel under the pointer, and All Keywords where it is on screen, while the boxes above
//! change height.

use super::edit_text::ENTER_FIELD;
use super::field_focused;
use crate::widgets::measuring;

/// The panel's scroll area, its offset as the last pass started, and how far
/// [`hold_in_place`] asks it to move.
pub(in crate::panels) const AREA: &str = "right-scroll-id";
pub(in crate::panels) const OFFSET: &str = "right-scroll-offset";
const HOLD: &str = "right-scroll-hold";
pub(in crate::panels) const ENDED: &str = "right-scroll-ended";

/// Where [`hold_in_place`] holds the panel: its offset as the pass before started, moved by as much as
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

/// A part of the panel whose clicks change the keywords, and with them the height of the boxes above it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::panels) enum Part {
    /// The places of the keyword set.
    Set,
    /// The rows of Suggestions.
    Suggestions,
    /// All Keywords.
    List,
}

/// How far below the panel's top its parts begin; `None` for one that is not drawn.
#[derive(Clone, Copy, Default)]
pub(super) struct Tops {
    pub(super) set: Option<f32>,
    pub(super) suggestions: Option<f32>,
    pub(super) list: f32,
}

impl Tops {
    fn of(&self, part: Part) -> Option<f32> {
        match part {
            Part::Set => self.set,
            Part::Suggestions => self.suggestions,
            Part::List => Some(self.list),
        }
    }

    /// The same without `room` in the first box.
    fn without(self, room: f32) -> Self {
        Self { set: self.set.map(|y| y - room), suggestions: self.suggestions.map(|y| y - room), list: self.list - room }
    }
}

/// What the panel shows.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) struct Of {
    /// The library ([`lightcraft_engine::Session::library_generation`]).
    pub(super) library: u64,
    /// The selected photos ([`crate::key_of`]).
    pub(super) selection: u64,
    /// A photo is selected.
    pub(super) photo: bool,
}

/// The boxes above the list, as the last pass drew them.
#[derive(Clone, Copy)]
struct Above {
    /// Without the room below.
    tops: Tops,
    pass: u64,
    of: Of,
    /// The empty room at the end of the first box, which stands in for a slide back past the panel's top
    /// ([`kept_room`]). It goes when the pointer leaves the panel.
    room: f32,
    /// Without a photo: the pointer has been on the panel since the selection went.
    visited: bool,
    /// Without a photo: the panel slid back to hold the list as the selection went.
    slid: bool,
    /// A click slid the panel: until the pointer leaves it, a panel too short to stay there gets room at its end
    /// ([`room_below`]).
    clicked: bool,
}

impl Above {
    fn key() -> egui::Id {
        egui::Id::unique("kw-box-height")
    }

    fn get(ctx: &egui::Context) -> Option<Self> {
        ctx.data(|d| d.get_temp::<Self>(Self::key()))
    }
}

/// How much taller than its contents the first box is, for the photos (`photo`) or the empty selection of `library`.
pub(super) fn kept_room(ctx: &egui::Context, library: u64, photo: bool) -> f32 {
    let pass = ctx.cumulative_pass_nr();
    // (a measuring run may come after the real draw of the same pass)
    let fresh = |a: &Above| a.of.photo == photo && a.of.library == library && (a.pass == pass || a.pass.checked_add(1) == Some(pass));
    Above::get(ctx).filter(fresh).map_or(0.0, |a| a.room)
}

/// The last mouse click that changed keywords.
#[derive(Clone, Copy)]
struct Clicked {
    part: Part,
    /// The pass that did what it asks for: the boxes change in the next.
    pass: u64,
    time: f64,
}

impl Clicked {
    fn key() -> egui::Id {
        egui::Id::unique("kw-hold-click")
    }
}

/// `part` is about to change keywords. If that comes from the mouse, what was clicked stays under the pointer. A key, a
/// typed keyword or a command slides nothing.
pub(in crate::panels) fn clicked(ctx: &egui::Context, part: Part) {
    if ctx.input(|i| i.pointer.primary_released()) {
        let now = Clicked { part, pass: ctx.cumulative_pass_nr(), time: ctx.input(|i| i.time) };
        ctx.data_mut(|d| d.insert_temp(Clicked::key(), now));
    }
}

/// The last click has more to change in this pass: it closes the text of the keywords, a moment after it.
pub(super) fn still_clicked(ctx: &egui::Context) {
    let (pass, time) = (ctx.cumulative_pass_nr(), ctx.input(|i| i.time));
    ctx.data_mut(|d| {
        if let Some(last) = d.get_temp::<Clicked>(Clicked::key()).filter(|c| time - c.time < 1.0) {
            d.insert_temp(Clicked::key(), Clicked { pass, ..last });
        }
    });
}

/// The part whose click is changing the boxes in this pass.
fn clicked_part(ctx: &egui::Context) -> Option<Part> {
    let pass = ctx.cumulative_pass_nr();
    ctx.data(|d| d.get_temp::<Clicked>(Clicked::key())).filter(|c| pass.saturating_sub(c.pass) <= 2).map(|c| c.part)
}

/// Where the panel goes to keep something in place: its offset, and the room in the first box for what is missing at the
/// panel's top.
fn place(offset: f32) -> (f32, f32) {
    (offset.max(0.0), (-offset).max(0.0))
}

/// Keeps things where they are on screen when the boxes above All Keywords (starting at `top`) grow or shrink.
///
/// After a mouse click in the set, Suggestions or All Keywords, that part stays where it is, so the next click hits the
/// same row. The panel slides by as much as what is above the part grew. Where it can't slide back that far, the first box
/// keeps its height until the pointer leaves the panel.
///
/// When the last photo is deselected or one is selected again, All Keywords holds. Going to no photo the boxes shrink: the
/// panel slides back as far as it can, and the first box keeps the rest as empty room, until the pointer has been on the
/// panel and left it (a photo deselected in the grid has the pointer elsewhere already). Coming back the panel slides
/// forward again, except at the very top of a panel that never slid, where the boxes grow in sight.
///
/// Another library than on the pass before has another list, with no place to hold.
///
/// Otherwise All Keywords holds only where nothing in sight moves for it: a key, a typed keyword or a command changes the
/// boxes while all of them are scrolled out of sight. For another selection it is enough that their top is. It doesn't
/// hold while the change comes from the boxes themselves (typing in a field, or a key that took the focused keyword off:
/// the panel then follows the focus).
pub(super) fn hold_in_place(ui: &egui::Ui, top: f32, tops: Tops, of: Of) {
    // A sizing or measuring run draws the boxes at another width and height than the real pass: its numbers are not
    // the boxes', and would make the real pass look like they had grown.
    if measuring(ui) {
        return;
    }
    let ctx = ui.ctx();
    let pass = ctx.cumulative_pass_nr();
    let drawn = if tops.set.is_some() { kept_room(ctx, of.library, of.photo) } else { 0.0 };
    // (as drawn on the pass before: a height from an earlier visit to the panel says nothing)
    let before = Above::get(ctx).filter(|a| a.of.library == of.library && a.pass.checked_add(1) == Some(pass));
    let tops = tops.without(drawn);
    let mut now = Above { tops, pass, of, room: drawn, visited: false, slid: false, clicked: false };
    let at = offset(ctx).unwrap_or(0.0);
    let mut to = at;
    if let Some(before) = before {
        // how far the panel is to slide for the list to stay, the room in the first box gone
        let list_moved = tops.list - before.tops.list - before.room;
        if of.photo != before.of.photo {
            if of.photo {
                if before.slid || at > 0.5 {
                    to = (at + list_moved).max(0.0);
                }
            } else {
                (to, now.room) = place(at + list_moved);
                now.slid = at - to > 0.5;
                now.visited = pointer_in(ui);
            }
        } else {
            now.visited = before.visited || pointer_in(ui);
            now.slid = before.slid;
            now.clicked = before.clicked;
            let part = clicked_part(ctx).and_then(|part| Some(tops.of(part)? - before.tops.of(part)?));
            if let Some(moved) = part {
                if moved.abs() >= 0.5 {
                    (to, now.room) = place(at + moved - drawn);
                    now.clicked = true;
                }
            } else {
                if !pointer_in(ui) && (of.photo || before.visited) {
                    if !of.photo && drawn > 0.0 {
                        // (the list has moved up with the boxes: coming back, they grow in sight again)
                        now.slid = false;
                    }
                    now.room = 0.0;
                    now.clicked = false;
                } else if let (Some(is), Some(was)) = (tops.set, before.tops.set) {
                    // (what the first box gets goes into its empty room)
                    now.room = (drawn - (is - was).max(0.0)).max(0.0);
                }
                let grew = list_moved + now.room;
                let above = if before.of == of { before.tops.list + before.room } else { 0.0 };
                if grew.abs() >= 0.5 && top + above < ui.clip_rect().top() - 0.5 && !worked_in(ctx) {
                    to = (at + grew).max(0.0);
                }
            }
        }
    }
    if tops.set.is_none() {
        now.room = 0.0;
    }
    ctx.data_mut(|d| d.insert_temp(Above::key(), now));
    if (to - at).abs() >= 0.5 || (now.room - drawn).abs() >= 0.5 {
        slide(ctx, to - at);
    }
    if before.is_some_and(|b| b.clicked) && !now.clicked {
        // (the room below goes in this pass, and the panel slides back in the next)
        ctx.request_repaint();
    }
}

/// The pointer is on the panel.
fn pointer_in(ui: &egui::Ui) -> bool {
    ui.input(|i| i.pointer.latest_pos()).is_some_and(|p| ui.clip_rect().contains(p))
}

/// The boxes are what is being worked in: they are watched as they change.
fn worked_in(ctx: &egui::Context) -> bool {
    field_focused(ctx) || crate::text_field::focused(ctx, ENTER_FIELD) || super::keys::focus_moved(ctx)
}

/// Draws the pass again at once with the panel scrolled on by `by`, so nothing shows a frame out of place.
fn slide(ctx: &egui::Context, by: f32) {
    let pass = ctx.cumulative_pass_nr();
    ctx.data_mut(|d| d.insert_temp(egui::Id::unique(HOLD), (by, pass)));
    ctx.request_discard("the Keywords panel holds its place");
    if !ctx.will_discard() {
        // (drawn again too often already: the next frame does it)
        ctx.request_repaint();
    }
}

/// Empty room at the end of the panel (which starts at `top`) when it is too short to stay where a click slid it. It goes
/// when the pointer leaves the panel, which then slides back.
pub(super) fn room_below(ui: &mut egui::Ui, top: f32) {
    let pass = ui.ctx().cumulative_pass_nr();
    if measuring(ui) || !Above::get(ui.ctx()).is_some_and(|a| a.clicked && a.pass == pass) {
        return;
    }
    let at = offset(ui.ctx()).unwrap_or(0.0);
    let missing = at + ui.clip_rect().height() - (ui.cursor().top() - top);
    if at > 0.5 && missing > 0.0 {
        ui.add_space(missing);
    }
}
