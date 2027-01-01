//! A row of All Keywords: the triangle, the tick box, the name with its marks, the arrow that shows the keyword's photos,
//! how many keywords are ticked inside a closed level, and the count.

use craft::behavior::NavMove;
use craft::theme::TypeRole;
use craft::ui::contract::{Props as _, ShowContainer as _};
use craft::ui::menu::Menu;
use craft::ui::runtime::access::SetPosition;
use egui::{Align2, Rect, pos2, vec2};
use lightcraft_catalog::keywords::same;
use serde_json::json;

use super::controls::{self, Face};
use super::{Held, INDENT, List, Row, Tick, drop_target, face, fold, hover_path, inside_said, menu, row_clicked, tick_action};
use crate::LightcraftApp;
use crate::i18n::tr;
use crate::icons::{Icon, paint};
use crate::panels::keywords::{hold, mouse, spoken_name};
use crate::panels::left::{browse_all_photos, disclosure_name};
use crate::theme::Tokens;
use crate::widgets::{measuring, register, register_with_tooltip};

/// The first level's triangle starts this far from the panel's edge.
const EDGE: f32 = 16.0;
/// The triangle, the tick box and the arrow take their clicks in a square this wide, as high as the row.
const TARGET: f32 = 24.0;
/// A mark after the name, with the room before it.
const DOT_W: f32 = 14.0;
const KEY_W: f32 = 18.0;
/// Every row keeps this much for its name: both marks and an ellipsis.
const NAME_W: f32 = 44.0;
/// The room beside the name, on both sides.
const NAME_GAP: f32 = 4.0;
/// The count's distance from the lit part's edge, and the room before it.
const COUNT_EDGE: f32 = 6.0;
const COUNT_GAP: f32 = 4.0;
/// The check before the number of keywords ticked inside, with the room around both.
const INSIDE_W: f32 = 21.0;

/// The focus stop of the row of the keyword `path`.
pub(super) fn id(path: &str) -> egui::Id {
    egui::Id::unique(format!("keywordRow:{path}"))
}

/// How much each level is indented in rows `width` wide, when the deepest keyword is `deepest` levels down and the largest
/// count is `most`: less than usual where the controls of the deepest row would otherwise run into each other. Taken from
/// the whole library, so that no row moves sideways as levels open or the list scrolls.
pub(super) fn indent(ui: &egui::Ui, width: f32, deepest: usize, most: usize) -> f32 {
    let number = |n: usize| ui.painter().layout_no_wrap(n.to_string(), Tokens::role(ui, TypeRole::Caption), egui::Color32::WHITE).size().x;
    let row = Rect::from_min_size(egui::Pos2::ZERO, vec2(width, 0.0));
    let start = EDGE + 2.0 * TARGET + NAME_GAP + NAME_W + NAME_GAP;
    // (room for two digits: a longer number takes it from the name)
    let end = width - face(row).right() + COUNT_EDGE + number(most) + COUNT_GAP + INSIDE_W + number(99) + TARGET;
    ((width - start - end) / deepest.max(1) as f32).clamp(0.0, INDENT)
}

/// A row being drawn.
struct Drawn<'a> {
    r: &'a Row<'a>,
    list: &'a List<'a>,
    rect: Rect,
    /// Whether the selected photos have its keyword.
    state: Tick,
    /// The keywords inside it that they have, while its level is closed: its row stands for them.
    inside: &'a [String],
    /// New keywords go inside it.
    default: bool,
    /// The keyword shortcut adds it.
    shortcut: bool,
}

/// Draws the row `r`, `place` its place in the list, in `rect`, and does what a click or a key on it asks for. Gives the
/// key that goes to another row, or opens or closes this one. `next`: what the list keeps for the next pass.
pub(super) fn show(
    app: &mut LightcraftApp,
    ui: &mut egui::Ui,
    rect: Rect,
    (r, place): (&Row, SetPosition),
    list: &List,
    next: &mut Held,
) -> Option<NavMove> {
    let picked = app.ui.keyword_list_selected.as_deref().is_some_and(|k| same(k, r.path));
    let state = list.ticks.tick(r.path);
    let place = place.level(r.depth + 1);
    let resp = controls::show(ui, &format!("keywordRow:{}", r.path), rect, Face::Row { selected: picked, place, state }, spoken_name(r.path), true);
    if measuring(ui) {
        return None;
    }
    next.note(list.last, &resp, r.path);
    let drawn = Drawn {
        r,
        list,
        rect,
        state,
        inside: if r.has_children && !r.open { list.ticks.inside(r.path) } else { &[] },
        default: app.session.catalog.default_keyword_parent().as_deref().is_some_and(|k| same(k, r.path)),
        shortcut: app.session.catalog.keyword_info(r.path).is_some_and(|i| i.keyword_shortcut),
    };
    drawn.describe(&resp);
    if resp.drag_started() {
        app.ui.dragging_keyword = Some(r.path.to_string());
    }
    // SDK consumes Escape when it cancels its captured row press. Retire this caller's
    // drag from the genuine owner's cancellation, not by rereading a consumed key.
    if resp.cancelled && app.ui.dragging_keyword.as_deref().is_some_and(|path| same(path, r.path)) {
        app.ui.dragging_keyword = None;
    }
    drop_target(app, ui, rect, r.path);
    // (the other controls are inside the row's item for a screen reader, not items of the tree themselves)
    let parts = egui::UiBuilder::new().id_salt(("keyword-row-parts", r.path)).max_rect(rect).accessibility_parent(resp.id);
    let parts = &mut ui.new_child(parts);
    let part =
        |n: f32| Rect::from_min_size(pos2(rect.left() + EDGE + r.depth as f32 * list.indent + n * TARGET, rect.top()), vec2(TARGET, rect.height()));
    let mut step = resp.step;
    if r.has_children {
        step = drawn.triangle(app, parts, part(0.0), next).or(step);
    }
    step = drawn.tick(app, parts, part(1.0), next).or(step);
    // (a tick box that waits for a photo lets the pointer through to the row)
    let over_waiting = !list.can_tick() && ui.rect_contains_pointer(part(1.0));
    if resp.space && list.can_tick() {
        // (held down, the key would take back what it did)
        crate::shortcuts::use_up_held_keys(ui.ctx());
        drawn.give_or_take(app);
    }
    let lit = resp.hovered() || next.focused == Some(resp.id);
    let (right, shows, over_count) = drawn.end(app, parts, lit, next);
    let name = Rect::from_min_max(pos2(part(2.0).left() + NAME_GAP, rect.top()), pos2(right - NAME_GAP, rect.bottom()));
    let over_mark = drawn.name(ui, name, picked);
    let resp = if over_count || over_mark || over_waiting { resp } else { resp.on_hover_text(hover_path(r.path)) };
    if resp.clicked() {
        row_clicked(app, r.path, mouse::click(&resp.response), resp.double_clicked());
    }
    if !crate::widgets::carrying(ui.ctx()) {
        Menu::context(r.path.to_string(), &resp.response).id_salt(("keyword-context", r.path)).show(ui, |ui, _| {
            // (its menu open, the row is built next pass too, out of view or not)
            next.menu = Some(r.path.to_string());
            next.used = next.menu.clone();
            menu(app, ui, r.path, list.selection);
        });
    }
    shows.or(step)
}

impl Drawn<'_> {
    /// Tells a screen reader on the row what its other controls and marks show.
    fn describe(&self, row: &egui::Response) {
        let marks = [
            self.default.then(default_said),
            self.shortcut.then(shortcut_said),
            inside_said(self.inside),
            (!self.list.can_tick()).then(|| tr("Select photos to use the tick boxes").to_owned()),
        ];
        let said = marks.into_iter().flatten().collect::<Vec<_>>().join(". ");
        let open = self.r.has_children.then_some(self.r.open);
        // (the framework says only that a row is ticked)
        let not_ticked = self.state == Tick::No && self.list.can_tick();
        row.ctx.accesskit_node_builder(row.id, |node| {
            if !said.is_empty() {
                node.set_description(said);
            }
            if let Some(open) = open {
                node.set_expanded(open);
            }
            if not_ticked {
                node.set_toggled(egui::accesskit::Toggled::False);
            }
        });
    }

    /// The triangle, which opens and closes the level.
    fn triangle(&self, app: &mut LightcraftApp, ui: &mut egui::Ui, rect: Rect, next: &mut Held) -> Option<NavMove> {
        let Self { r, list, .. } = self;
        let face = Face::Disclosure { open: r.open, can_fold: list.can_fold };
        let shown = controls::show(ui, &format!("keywordRowToggle:{}", r.path), rect, face, disclosure_name(r.open, r.name), true);
        next.note(list.last, &shown, r.path);
        if shown.clicked() && list.can_fold && mouse::once(&shown.response) {
            // (held down, the key would open and close it over and over)
            crate::shortcuts::use_up_held_keys(ui.ctx());
            fold(app, r);
        }
        shown.step
    }

    /// The tick box: whether the selected photos have the keyword. A click gives it to them or takes it off.
    fn tick(&self, app: &mut LightcraftApp, ui: &mut egui::Ui, rect: Rect, next: &mut Held) -> Option<NavMove> {
        let Self { r, list, state, .. } = self;
        let on = list.can_tick();
        let photos = list.ticks.photos();
        // (the tooltip has the whole path; a screen reader says the keyword's own name first, as on its row)
        let action = tick_action(*state, &hover_path(r.path), photos);
        let spoken = spoken_name(r.path);
        let said = tick_action(*state, &spoken, photos).unwrap_or_else(|| format!("{} {spoken}", tr("Keyword")));
        // The actual SDK tick owns CLICK|DRAG|FOCUS when enabled, so moving a press
        // on it cannot become a drag on the row underneath. No photo selection: no member of the list's group.
        let shown = controls::show(ui, &format!("keywordCheck:{}", r.path), rect, Face::Check { state: *state, on }, said, on);
        next.note(list.last, &shown, r.path);
        let shown = match action {
            Some(action) => shown.on_hover_text(action),
            None => shown.on_disabled_hover_text(tr("Select photos to tick")),
        };
        if shown.clicked() && mouse::once(&shown.response) {
            hold::clicked(ui.ctx(), hold::Part::List);
            self.give_or_take(app);
        }
        shown.step
    }

    /// Gives the keyword to the selected photos, or takes it off when they all have it.
    fn give_or_take(&self, app: &mut LightcraftApp) {
        let key = if self.state == Tick::All { "removeKeywords" } else { "addKeywords" };
        let _ = app.run("photo.setMeta", json!({key: [self.r.path]}));
    }

    /// The end of the row: the count, before it a check with the number of keywords ticked inside a closed level, and
    /// before that the arrow, painted while the row is `lit`. Gives where the arrow starts, the key pressed on it, and
    /// whether the pointer is on the check.
    fn end(&self, app: &mut LightcraftApp, ui: &mut egui::Ui, lit: bool, next: &mut Held) -> (f32, Option<NavMove>, bool) {
        let Self { r, list, rect, inside, .. } = self;
        let t = Tokens::get(ui.ctx());
        let cy = rect.center().y;
        let number = |n: usize, ink| ui.painter().layout_no_wrap(n.to_string(), Tokens::role(ui, TypeRole::Caption), ink);
        let count = number(r.count, t.text_dim);
        let ticked = number(inside.len(), t.focus);
        let count_rect = Rect::from_min_size(pos2(face(*rect).right() - COUNT_EDGE - count.size().x, cy - count.size().y / 2.0), count.size());
        register(ui, format!("keywordCount:{}", r.path), count_rect);
        ui.painter().galley(count_rect.min, count, t.text_dim);
        let mut left = count_rect.left() - COUNT_GAP;
        let mut over = false;
        if let Some(said) = inside_said(inside) {
            let check = Rect::from_center_size(pos2(left - 4.0 - ticked.size().x - 2.0 - 6.0, cy), vec2(12.0, 12.0));
            let area = Rect::from_x_y_ranges(check.left() - 3.0..=left, rect.y_range());
            paint(ui.painter(), check, Icon::Check, t.focus);
            ui.painter().galley(pos2(check.right() + 2.0, cy - ticked.size().y / 2.0), ticked, t.focus);
            over = mark(ui, "keywordInside", r.path, area, &said);
            left = area.left();
        }
        let arrow = Rect::from_x_y_ranges(left - TARGET..=left, rect.y_range());
        let shown = controls::show(ui, &format!("keywordShow:{}", r.path), arrow, Face::Arrow { revealed: lit }, tr("Show photos").to_owned(), true);
        next.note(list.last, &shown, r.path);
        let shown = shown.on_hover_text(tr("Show Photos with Keyword"));
        if shown.clicked() && mouse::once(&shown.response) {
            // (a held key does it once)
            crate::shortcuts::use_up_held_keys(ui.ctx());
            browse_all_photos(app, true);
            let _ = app.run("library.filter", json!({"keyword": r.path}));
        }
        (arrow.left(), shown.step, over)
    }

    /// The name in `room`, cut short to leave room for the marks after it. Gives whether the pointer is on a mark.
    fn name(&self, ui: &egui::Ui, room: Rect, picked: bool) -> bool {
        let t = Tokens::get(ui.ctx());
        let path = self.r.path;
        let font = Tokens::role(ui, TypeRole::Body);
        let measure = |s: &str| ui.painter().layout_no_wrap(s.to_string(), font.clone(), t.text_label).size().x;
        let marks = if self.default { DOT_W } else { 0.0 } + if self.shortcut { KEY_W } else { 0.0 };
        let width = (room.width() - marks).max(0.0);
        let flat = lightcraft_catalog::keywords::one_line(self.r.name);
        let name = if measure(&flat) <= width { flat.to_string() } else { crate::widgets::elide_head(&flat, width, measure) };
        let ink = if picked { t.text } else { t.text_label };
        let label = ui.painter().text(room.left_center(), Align2::LEFT_CENTER, name, font.clone(), ink);
        let mut after = label.right();
        let mut over = false;
        let mut area = |width: f32| {
            let area = Rect::from_x_y_ranges(after..=after + width, room.y_range());
            after += width;
            area
        };
        if self.default {
            let area = area(DOT_W);
            ui.painter().circle_filled(area.center() + vec2(1.0, 0.0), 3.0, t.text_dim);
            over |= mark(ui, "keywordDefault", path, area, &default_said());
        }
        if self.shortcut {
            let area = area(KEY_W);
            paint(ui.painter(), Rect::from_center_size(area.center() + vec2(1.0, 0.0), vec2(12.0, 12.0)), Icon::Key, t.text_dim);
            over |= mark(ui, "keywordShortcut", path, area, &shortcut_said());
        }
        over
    }
}

/// What the marks after a name say.
fn default_said() -> String {
    tr("New keywords go inside this keyword").to_owned()
}

fn shortcut_said() -> String {
    tr("Part of the keyword shortcut").to_owned()
}

/// Gives what is painted in `area` of the row of `path` the tooltip `said` and the automation name `<widget>:<path>`. True
/// while the pointer is on it: the row's own tooltip waits then.
fn mark(ui: &egui::Ui, widget: &str, path: &str, area: Rect, said: &str) -> bool {
    register_with_tooltip(ui, format!("{widget}:{path}"), area, Some(said));
    ui.rect_contains_pointer(area)
}
