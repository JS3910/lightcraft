//! Suggested people in the People view: between the Named People and the Unnamed faces, a card for each group of unnamed faces that
//! seem to be one person nobody has named. A card shows its most typical face and how many faces it holds; a click on it opens a page
//! with all of them ([`super::suggested_page`]); the name under it opens the name box of the face tiles, and a name goes to all its
//! faces at once, in one undo step.
//!
//! The engine finds the groups (`faces.suggestedPeople`), on a thread of its own. They come in one answer with the Unnamed faces
//! ([`super::unnamed::faces`]), so that no face is ever in both places. A card is an entry with a stack, as the Unnamed faces
//! have them, and the cards keep their places by the same rules ([`super::unnamed::keep_places`]).

use std::sync::Arc;

use craft::theme::TypeRole;
use craft::ui::buttons::Button;
use craft::ui::contract::{Props as _, Show as _};
use egui::{Align2, Color32, Rect, Stroke, pos2, vec2};
use serde_json::Value;

use super::detail::host;
use super::face_tile::{self, Entry, FaceKey, Gallery, Listing};
use super::people::{GAP, NAME_H, PAD, fit};
use super::person::ROWS;
use super::unnamed::{Grid, Left, Resort, Rows, Shown, Unnamed, UnnamedFace, keep_open_order, keep_places_gone, settle, stack_faces};
use crate::LightcraftApp;
use crate::theme::Tokens;
use crate::widgets::register;

/// The heading and the line under it.
const HEAD_H: f32 = 56.0;
/// The row under the cards with Show all.
const FOOT_H: f32 = 34.0;

/// What the engine said of the suggested people.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Suggested {
    /// The cards, each as a stack. `ordering`: they are still being looked for; `complete` and `stopped` as for the Unnamed faces.
    pub list: Unnamed,
    /// Why there can be none.
    pub why: Option<String>,
    /// How many named faces of how many people it takes.
    pub needs: (u64, u64),
}

/// What the view remembers of the cards while it is open.
#[derive(Clone, Debug, Default)]
pub struct Seen {
    pub now: Arc<Suggested>,
    /// Show all was pressed.
    pub expanded: bool,
    /// Which cards were on the screen, and how many were in a row, when they were last drawn.
    shown: Option<(Shown, usize)>,
    left: Vec<Left>,
    resort: Option<Resort>,
}

pub(super) fn parse(v: &Value) -> Suggested {
    let card = |p: &Value| {
        let stack = stack_faces(&p["faces"]);
        let first = stack.first()?;
        Some(UnnamedFace { photo: first.photo, index: first.index, rect: first.rect, view: first.view, suggestion: None, last: false, stack })
    };
    let faces: Vec<UnnamedFace> = v["people"].as_array().map(|a| a.iter().filter_map(card).collect()).unwrap_or_default();
    let list = Unnamed {
        total: faces.iter().map(UnnamedFace::count).sum(),
        faces,
        ordering: v["gathering"] == true,
        complete: v["complete"] == true,
        stopped: v["stopped"] == true,
        ..Unnamed::default()
    };
    let needs = |k: &str| v["needs"][k].as_u64().unwrap_or(0);
    Suggested { list, why: v["why"].as_str().map(str::to_string), needs: (needs("namedFaces"), needs("people")) }
}

/// Take in what the engine answered (`suggestedPeople` of `faces.unnamed`): the cards on the screen keep their places.
pub fn take_in(app: &mut LightcraftApp, v: &Value) {
    let mut new = parse(v);
    let seen = &mut app.caches.suggested;
    let old = &seen.now.list;
    if let Some((shown, cols)) = seen.shown.filter(|_| !old.faces.is_empty()) {
        let grid = Grid::plain(shown, cols);
        let order = new.list.clone();
        let (placed, gone) = keep_places_gone(old, new.list, shown, &|_| false, &mut seen.left);
        new.list = settle(placed, &order, &gone, shown, Rows { grid: Some(&grid), cells_of: &|_| 1 }, &mut seen.resort);
        // (the name box is open on the face its card shows)
        let named: std::collections::HashSet<FaceKey> = app.ui.name_edit.iter().map(|e| (e.photo, e.index)).collect();
        keep_open_order(old, &mut new.list, &named);
    }
    seen.now = Arc::new(new);
}

impl Suggested {
    /// What the line under the heading says; none: the section is not shown.
    fn status(&self) -> Option<String> {
        let tr = crate::i18n::tr;
        if self.list.faces.is_empty() {
            return match self.why.as_deref() {
                Some("fewNamed") => Some(crate::i18n::tr_format!(
                    "Too few faces are named to suggest people. It takes at least {faces} named faces of {people} people who are each in two photos or more.",
                    faces = self.needs.0,
                    people = self.needs.1
                )),
                Some("noBar") => {
                    Some(tr("The faces named so far do not show how alike the faces of one person are, so no people are suggested.").to_string())
                }
                Some("notYet") | None if self.list.ordering => Some(tr("Looking for people nobody has named…").to_string()),
                Some("notYet") | None if self.list.stopped => Some(tr("Looking for people stopped before it finished.").to_string()),
                _ => None,
            };
        }
        let hint = tr("Each card is many faces that seem to be one person nobody has named. Name a card to name all its faces.");
        Some(if self.list.ordering {
            format!("{} {hint}", tr("Still looking for more…"))
        } else if self.list.stopped {
            format!("{} {hint}", tr("Looking for people stopped before it finished."))
        } else {
            hint.to_string()
        })
    }

    /// Whether there is anything to say or show.
    pub fn is_shown(&self) -> bool {
        self.status().is_some()
    }
}

impl Seen {
    fn needs_button(&self, cols: usize) -> bool {
        self.now.list.faces.len() > cols * ROWS
    }

    /// How many cards are shown: those that three rows hold, or all.
    fn visible(&self, cols: usize) -> usize {
        let all = self.now.list.faces.len();
        if self.expanded { all } else { all.min(cols * ROWS) }
    }

    /// The height of the section with `cols` cards a row (none when there is nothing to show).
    pub fn height(&self, cols: usize, row_h: f32) -> f32 {
        if !self.now.is_shown() {
            return 0.0;
        }
        let rows = self.visible(cols).div_ceil(cols.max(1)) as f32;
        let again = self.now.list.faces.is_empty() && self.now.list.stopped;
        6.0 + HEAD_H + rows * row_h + if self.needs_button(cols) || again { FOOT_H } else { 0.0 }
    }

    /// The faces of the cards.
    pub fn keys(&self) -> impl Iterator<Item = FaceKey> + '_ {
        self.now.list.all_keys()
    }
}

/// Where the section is drawn.
pub struct Place {
    /// Its top left corner in the scroll area, and the width.
    pub at: egui::Pos2,
    pub width: f32,
    pub cols: usize,
    /// The edge of a card's picture, and the height of a row.
    pub edge: f32,
    pub row_h: f32,
    pub ppp: f32,
}

/// Draw the section. How many cards asked for a picture (only those on the screen do).
pub fn show(app: &mut LightcraftApp, ui: &mut egui::Ui, place: &Place) -> usize {
    let now = app.caches.suggested.now.clone();
    let Some(status) = now.status() else {
        app.caches.suggested.shown = None;
        return 0;
    };
    let t = Tokens::get(ui.ctx());
    let top = place.at.y + 6.0;
    let (left, right) = (place.at.x + PAD, place.at.x + place.width - PAD);
    ui.painter().line_segment([pos2(left, top), pos2(right, top)], Stroke::new(1.0, t.button_border));
    let p = ui.painter();
    p.text(pos2(left, top + 14.0), Align2::LEFT_CENTER, crate::i18n::tr("Suggested people"), Tokens::role(ui, TypeRole::Heading), t.text);
    let cards = &now.list.faces;
    if !cards.is_empty() {
        p.text(pos2(right, top + 14.0), Align2::RIGHT_CENTER, cards.len().to_string(), Tokens::role(ui, TypeRole::Body), t.text_dim);
    }
    let font = Tokens::role(ui, TypeRole::Body);
    let line = fit(p, &status, font.clone(), right - left);
    let r = p.text(pos2(left, top + 38.0), Align2::LEFT_CENTER, &line, font, t.text_dim);
    if host::live(ui) {
        // the line is painted: this puts what it says in the accessibility tree, and has it read when it changes
        let response = ui.interact(r, ui.scope_id().with("suggested-status"), egui::Sense::hover());
        response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, &status));
        crate::widgets::announce_live(&response);
        register(ui, "suggested:status", r);
        if line != status {
            response.on_hover_text(&status);
        }
    }
    let grid_top = top + HEAD_H;
    let visible = app.caches.suggested.visible(place.cols);
    let entries: Vec<Entry> = cards.iter().take(visible).map(|c| Entry { key: (c.photo, c.index), suggestion: None, members: c.keys() }).collect();
    let rect = |i: usize| {
        let at = vec2((i % place.cols) as f32 * (place.edge + GAP), (i / place.cols) as f32 * place.row_h);
        Rect::from_min_size(pos2(left, grid_top) + at, vec2(place.edge, place.edge + NAME_H))
    };
    let on_screen: Vec<usize> = (0..visible).filter(|i| ui.clip_rect().intersects(rect(*i))).collect();
    let mut go_to = None;
    for i in &on_screen {
        if let Some(c) = cards.get(*i) {
            go_to = card(app, ui, c, rect(*i), place, &Listing { gallery: &Gallery::Unnamed, order: &entries, at: *i }).or(go_to);
        }
    }
    // (Tab in the name box went on to a card that may be off the screen)
    if let Some(i) = go_to.and_then(|key| entries.iter().position(|e| e.key == key)) {
        ui.scroll_to_rect(rect(i), None);
    }
    let shown = Shown { above: on_screen.first().copied().unwrap_or(0), on_screen: on_screen.len() };
    app.caches.suggested.shown = Some((shown, place.cols));
    let foot = Rect::from_min_size(pos2(left, grid_top + visible.div_ceil(place.cols) as f32 * place.row_h), vec2(130.0, 24.0));
    if app.caches.suggested.needs_button(place.cols) {
        let label = crate::i18n::tr(if app.caches.suggested.expanded { "Show fewer" } else { "Show all" });
        if button(ui, foot, label, "suggested:showAll") {
            app.caches.suggested.expanded = !app.caches.suggested.expanded;
        }
    } else if cards.is_empty() && now.list.stopped && button(ui, foot, crate::i18n::tr("Look again"), "suggested:restart") {
        app.caches.unnamed_restart = true;
    }
    on_screen.len()
}

fn button(ui: &mut egui::Ui, r: Rect, label: &'static str, id: &'static str) -> bool {
    let b = Button::new(label).id_salt(id).show_at(ui, r);
    if !host::live(ui) {
        return false;
    }
    crate::widgets::register_response(id, b.response.rect, &b.response);
    b.clicked()
}

/// What a screen reader is told a card is.
fn announced(count: usize) -> String {
    crate::i18n::tr_format!("Suggested person, {n} faces", n = count)
}

/// One card, in `r`: the picture with the number of faces on it, and under it the name to give. The face that Tab in the name box went
/// on to.
fn card(app: &mut LightcraftApp, ui: &mut egui::Ui, c: &UnnamedFace, r: Rect, place: &Place, list: &Listing) -> Option<FaceKey> {
    let t = Tokens::get(ui.ctx());
    let (photo, index) = (c.photo, c.index);
    let picture = Rect::from_min_size(r.min, vec2(place.edge, place.edge));
    let strip = Rect::from_min_max(pos2(r.left(), picture.bottom()), r.max);
    let says = announced(c.count());
    let name = crate::i18n::tr("Name…");
    let opens =
        host::target(ui, ("suggested", photo, index), picture, host::Target::new(says.clone()).tooltip(crate::i18n::tr("Show all of these faces")));
    let resp = host::target(
        ui,
        ("suggested-name", photo, index),
        strip,
        host::Target::new(format!("{name} {says}")).tooltip(crate::i18n::tr_format!("Name all {n} faces of this person", n = c.count())),
    );
    if host::live(ui) {
        crate::widgets::register_response(format!("suggested:{photo}:{index}"), picture, &opens);
        crate::widgets::register_response(format!("suggested-name:{photo}:{index}"), strip, &resp);
    }
    let p = ui.painter();
    p.rect_filled(picture, 3.0, t.canvas);
    if let Some(job) = app.session.face_job(lightcraft_catalog::PhotoId(photo), c.view, (place.edge * place.ppp).ceil() as usize)
        && let Some(tex) = app.renderer.variant(job)
    {
        p.image(tex.id(), super::layout_overlay::fit(picture, tex.size), Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
    }
    super::people::count_pill(ui, picture, c.count());
    if opens.hovered() {
        p.rect_stroke(picture, 3.0, Stroke::new(1.0, t.text_dim), egui::StrokeKind::Outside);
    }
    let editing = app.ui.name_edit.as_ref().is_some_and(|e| (e.photo, e.index) == (photo, index));
    p.rect_filled(strip.shrink2(vec2(0.0, 1.0)), 2.0, if editing || resp.hovered() { t.button_border } else { t.canvas });
    let shown = fit(p, name, Tokens::role(ui, TypeRole::Body), place.edge - 8.0);
    p.text(pos2(strip.left() + 5.0, strip.center().y), Align2::LEFT_CENTER, shown, Tokens::role(ui, TypeRole::Body), t.text);
    if resp.clicked()
        && !editing
        && let Some(e) = list.order.get(list.at)
    {
        face_tile::open(app, ui.ctx(), e);
    }
    let went_to = face_tile::name_box_for(app, ui.ctx(), r, list);
    if host::live(ui) && opens.clicked() {
        let _ = app.run("view.suggestedPerson", serde_json::json!({"photo": photo, "index": index}));
    }
    went_to
}
