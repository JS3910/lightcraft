//! A person's page in the People view: only cropped faces, never whole photos. First the faces already named, then a
//! "More" section with the unnamed faces that look like them (best first), to be confirmed one at a time or in a
//! user-chosen batch.
//!
//! The engine does the looking (`faces.person`); this draws it. Only the rows on screen ask for a face render.

use std::sync::Arc;

use craft::ui::buttons::Button;
use craft::ui::contract::{Props as _, Show as _};
use craft::ui::primitives::IconSpec;
use egui::{Align2, Pos2, Rect, RichText, Sense, pos2, vec2};
use lightcraft_catalog::PersonRef;
use lightcraft_catalog::person_ref::is_same;
use serde_json::{Value, json};

use super::face_tile::{self, Entry, FaceTile, Gallery, Hover, Listing, STRIP_H, TileEvent};
use crate::LightcraftApp;
use crate::held_person::{HeldPerson, NamedPerson, with_person};
use crate::theme::Tokens;
use crate::widgets::register;
use crate::widgets::register_response;
use craft::theme::TypeRole;

const PAD: f32 = 20.0;
const SECTION_H: f32 = 56.0;
/// The line that says a person has no named faces in these photos.
const NOTE_H: f32 = 30.0;

/// One face: which photo, which of its regions, the box to show it by, and (for the "More" faces) how alike.
#[derive(Clone, Debug, PartialEq)]
pub struct Face {
    pub photo: u64,
    pub index: usize,
    pub rect: lightcraft_geom::Rect,
    pub score: f32,
}

/// What `faces.person` said about one person.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PersonPage {
    pub name: String,
    pub total: usize,
    /// Faces by this name in the whole library, in the People view's photos or not.
    pub in_library: usize,
    pub confirmed: Arc<[Face]>,
    pub more: Vec<Face>,
    /// Recognition is on, so an empty "More" means "none yet" and not "not looking".
    pub ready: bool,
    pub pending: usize,
    pub updating: bool,
    pub matching: (usize, usize),
}

/// The faces rejected as this person during one visit to their page. The catalog holds each rejection for good, so the
/// engine no longer lists the face in their More; the page keeps its tile where it was, showing a question mark and no
/// new suggestion, until the page is left. "Left" is seen from the frame passes: a page that was not drawn in the
/// previous pass starts a new visit.
#[derive(Clone, Debug, Default)]
pub struct Rejected {
    person: Option<PersonRef>,
    pass: u64,
    /// The face and the place it had in the More list.
    faces: Vec<(Face, usize)>,
}

impl Rejected {
    /// The page of `person` is drawn in egui pass `pass`: a visit that went by in between, or another person, starts afresh.
    pub fn visit(&mut self, person: &PersonRef, pass: u64) {
        if pass > self.pass.saturating_add(1) || !self.person.as_ref().is_some_and(|was| is_same(was, person)) {
            self.faces.clear();
        }
        self.person = Some(person.clone());
        self.pass = pass;
    }

    /// Forget every rejected-in-place face.
    pub fn clear(&mut self) {
        self.faces.clear();
    }

    pub fn is_empty(&self) -> bool {
        self.faces.is_empty()
    }

    /// The face boxes `removed` went from their photos: forget those faces, and move the later ones of the same photos up
    /// (their region indexes shifted), with the places they had in the list.
    pub fn forget(&mut self, removed: &[face_tile::FaceKey]) {
        let gone: Vec<usize> = self.faces.iter().filter(|(f, _)| removed.contains(&(f.photo, f.index))).map(|(_, at)| *at).collect();
        self.faces.retain(|(f, _)| !removed.contains(&(f.photo, f.index)));
        for (face, at) in &mut self.faces {
            if let Some((_, index)) = face_tile::shift_key((face.photo, face.index), removed) {
                face.index = index;
            }
            *at = at.saturating_sub(gone.iter().filter(|g| **g < *at).count());
        }
    }

    /// Forget the faces that are not in `present` (named, removed, or gone from the People view with their photo): the
    /// later ones move up in the places they had.
    pub fn retain_present(&mut self, present: &std::collections::HashSet<(u64, usize)>) {
        let gone: Vec<usize> = self.faces.iter().filter(|(f, _)| !present.contains(&(f.photo, f.index))).map(|(_, at)| *at).collect();
        if gone.is_empty() {
            return;
        }
        self.faces.retain(|(f, _)| present.contains(&(f.photo, f.index)));
        for (_, at) in &mut self.faces {
            *at = at.saturating_sub(gone.iter().filter(|g| **g < *at).count());
        }
    }

    /// Forget the faces whose photo is not in `photos` (an edit took it out of the People view).
    pub fn retain_photos(&mut self, photos: &std::collections::HashSet<u64>) {
        let gone: Vec<usize> = self.faces.iter().filter(|(f, _)| !photos.contains(&f.photo)).map(|(_, at)| *at).collect();
        if gone.is_empty() {
            return;
        }
        self.faces.retain(|(f, _)| photos.contains(&f.photo));
        for (_, at) in &mut self.faces {
            *at = at.saturating_sub(gone.iter().filter(|g| **g < *at).count());
        }
    }

    pub fn contains(&self, key: (u64, usize)) -> bool {
        self.faces.iter().any(|(f, _)| (f.photo, f.index) == key)
    }

    /// `face`, which was tile number `at` of the More list, was rejected.
    pub fn remember(&mut self, face: &Face, at: usize) {
        if !self.contains((face.photo, face.index)) {
            self.faces.push((face.clone(), at));
        }
    }

    /// `more` as the engine lists it, with the rejected faces back in the places they had.
    pub fn put_back(&self, more: &[Face]) -> Vec<Face> {
        let mut out: Vec<Face> = more.to_vec();
        let mut kept: Vec<&(Face, usize)> =
            self.faces.iter().filter(|(f, _)| !more.iter().any(|m| (m.photo, m.index) == (f.photo, f.index))).collect();
        kept.sort_by_key(|(_, at)| *at);
        for (face, at) in kept {
            out.insert((*at).min(out.len()), face.clone());
        }
        out
    }
}

/// How many rows of tiles the Confirmed section shows until "Show all" is pressed.
pub const ROWS: usize = 3;
/// The widest window the picks of varied faces are made for (points), and the smallest tile edge: a window wider than this
/// shows fewer tiles in three rows than the picks, never more.
const WIDEST: f32 = 4096.0;
const SMALLEST_EDGE: f32 = 56.0;
/// The row under the confirmed tiles: Select all, Show all.
const FOOT_H: f32 = 34.0;

/// How many look-alikes the More section asks for: the most `faces.person` gives. The engine scores every unnamed face
/// whatever the number, so a long list costs little more than a short one, and "↑ all above" reaches further down.
const MORE: usize = 1000;

/// What the page asks `faces.person` for: the People view's photos, as many look-alikes as the engine gives, and as many
/// varied faces first as three rows of the widest window hold (so a window change never needs the engine again).
pub fn request(who: &PersonRef) -> Value {
    let params = json!({"scope": "view", "more": MORE, "varied": ROWS * super::people::columns(WIDEST, SMALLEST_EDGE)});
    with_person(params, who, "personId", "name")
}

/// How the Confirmed section is laid out during one visit to a person's page: whether it is open, how many tiles a row has,
/// and the faces confirmed during the visit, which come first. Like [`Rejected`], a page that was not drawn in the previous
/// egui pass starts a new visit, and the section is closed again.
#[derive(Clone, Debug, Default)]
pub struct ConfirmedRows {
    person: Option<PersonRef>,
    pass: u64,
    /// "Show all" was pressed.
    pub expanded: bool,
    /// Tiles in a row as of the last frame drawn (0: none yet).
    cols: usize,
    /// The confirmed faces the page has had since it was opened (`None` until the first list comes).
    known: Option<std::collections::HashSet<face_tile::FaceKey>>,
    /// Faces confirmed since, the latest first.
    fresh: Vec<face_tile::FaceKey>,
    /// The order the others had when the page was opened: each confirmation changes which faces are the most varied, and the
    /// tiles must not trade places because of it.
    opened: Vec<face_tile::FaceKey>,
}

impl ConfirmedRows {
    /// The page of `person` is drawn in egui pass `pass`. Whether that starts a new visit.
    pub fn visit(&mut self, person: &PersonRef, pass: u64) -> bool {
        let new = pass > self.pass.saturating_add(1) || !self.person.as_ref().is_some_and(|was| is_same(was, person));
        if new {
            *self = Self::default();
        }
        self.person = Some(person.clone());
        self.pass = pass;
        new
    }

    /// The engine's list of confirmed faces now: those not there before were confirmed during this visit.
    pub fn see(&mut self, faces: &[Face]) {
        let present: std::collections::HashSet<face_tile::FaceKey> = faces.iter().map(|f| (f.photo, f.index)).collect();
        if let Some(known) = self.known.as_mut() {
            let new: Vec<face_tile::FaceKey> = faces.iter().map(|f| (f.photo, f.index)).filter(|k| !known.contains(k)).collect();
            self.fresh.splice(0..0, new);
            known.retain(|k| present.contains(k));
            known.extend(present.iter().copied());
        } else {
            self.known = Some(present.clone());
            self.opened = faces.iter().map(|f| (f.photo, f.index)).collect();
        }
        self.fresh.retain(|k| present.contains(k));
        self.opened.retain(|k| present.contains(k));
    }

    /// `faces` with the ones confirmed during this visit first, the latest first, then the others in the order they had when the
    /// page was opened.
    pub fn order(&self, faces: &[Face]) -> Vec<Face> {
        let place: std::collections::HashMap<face_tile::FaceKey, usize> =
            self.fresh.iter().chain(&self.opened).enumerate().map(|(i, k)| (*k, i)).collect();
        let mut out = faces.to_vec();
        out.sort_by_key(|f| place.get(&(f.photo, f.index)).copied().unwrap_or(usize::MAX));
        out
    }

    /// What the page knows of which faces are new is no longer true (the photos it comes from changed, or an edit was undone).
    pub fn rebase(&mut self) {
        self.known = None;
        self.fresh.clear();
        self.opened.clear();
    }

    /// The face boxes `removed` went from their photos: the later ones of those photos moved up.
    pub fn forget(&mut self, removed: &[face_tile::FaceKey]) {
        let shift = |k: &face_tile::FaceKey| face_tile::shift_key(*k, removed);
        self.fresh = self.fresh.iter().filter_map(shift).collect();
        self.opened = self.opened.iter().filter_map(shift).collect();
        self.known = self.known.take().map(|k| k.iter().filter_map(shift).collect());
    }

    pub fn set_cols(&mut self, cols: usize) {
        self.cols = cols;
    }

    /// Whether `total` faces need the button: more than the rows hold.
    pub fn needs_button(&self, total: usize) -> bool {
        self.cols > 0 && total > self.cols.saturating_mul(ROWS)
    }

    /// How many of `total` faces are on screen: all when open, else what three rows hold.
    pub fn visible(&self, total: usize) -> usize {
        if self.expanded || !self.needs_button(total) { total } else { self.cols.saturating_mul(ROWS) }
    }
}

fn face_of(v: &Value) -> Option<Face> {
    let rect = |r: &Value| Some(lightcraft_geom::Rect { x0: r["x0"].as_f64()?, y0: r["y0"].as_f64()?, x1: r["x1"].as_f64()?, y1: r["y1"].as_f64()? });
    Some(Face {
        photo: v["photo"].as_u64()?,
        index: usize::try_from(v["index"].as_u64()?).ok()?,
        // shown by the detector's box when the scan has one: every face equally close
        rect: rect(&v["view"]).or_else(|| rect(&v["rect"]))?,
        score: v["score"].as_f64().unwrap_or(0.0) as f32,
    })
}

/// The engine's answer as a page (anything that does not make sense is left out).
///
/// While the engine is still matching (after a confirmation, an undo or a scan), `more` holds only the faces it has scored again,
/// and `rescoring` the faces it listed before that it has not come to yet, with the score they had: both are More faces. Read
/// as the whole list, the partial ranking alone would say that every face not scored yet had gone, and the page would drop
/// the tiles on screen ([`keep_more`]) and put the others in a new order on every confirmation.
pub fn parse(v: &Value) -> PersonPage {
    let faces = |k: &str| v[k].as_array().map(|a| a.iter().filter_map(face_of).collect::<Vec<_>>()).unwrap_or_default();
    let mut more = faces("more");
    let listed: std::collections::HashSet<face_tile::FaceKey> = more.iter().map(|f| (f.photo, f.index)).collect();
    more.extend(faces("rescoring").into_iter().filter(|f| !listed.contains(&(f.photo, f.index))));
    // (best first, as the engine lists them; a stable sort, so ties keep its order)
    more.sort_by(|a, b| b.score.total_cmp(&a.score));
    PersonPage {
        name: v["name"].as_str().unwrap_or("").to_string(),
        total: v["total"].as_u64().map_or(0, |n| usize::try_from(n).unwrap_or(0)),
        in_library: v["inLibrary"].as_u64().map_or(0, |n| usize::try_from(n).unwrap_or(0)),
        confirmed: faces("confirmed").into(),
        more,
        ready: v["ready"] == true,
        pending: v["pendingPhotos"].as_u64().map_or(0, |n| usize::try_from(n).unwrap_or(0)),
        updating: v["complete"] == false,
        matching: (
            v["matching"]["done"].as_u64().and_then(|n| usize::try_from(n).ok()).unwrap_or(0),
            v["matching"]["total"].as_u64().and_then(|n| usize::try_from(n).ok()).unwrap_or(0),
        ),
    }
}

/// What a visit to a person's page remembers of the More section on the screen, so that the tiles stay where they are while faces
/// are confirmed.
#[derive(Clone, Debug, Default)]
pub struct MoreSeen {
    /// Which of the More faces were on the screen, as last drawn.
    shown: Option<super::unnamed::Shown>,
    /// The faces that left their places, for an undo.
    left: Vec<super::unnamed::Left>,
    /// The order a click waits for, to sort the screen again by it ([`super::unnamed::settle`]).
    resort: Option<super::unnamed::Resort>,
    layout: Option<PageLayout>,
    /// The cached page is in the order of this visit, not the engine's: the next visit asks again.
    kept: bool,
}

/// How the page lay in the window in the last frame.
#[derive(Clone, Copy, Debug)]
struct PageLayout {
    cols: usize,
    /// The height of everything above the More section.
    more_top: f32,
    /// Where the More section began on the screen.
    more_y: f32,
    /// The part of the page that was in the window.
    top: f32,
    bottom: f32,
}

/// Where the More section starts on the page: below `visible` confirmed tiles, `cols` a row (or the line that says there are none).
fn more_top(visible: usize, cols: usize, row_h: f32, none_here: bool) -> f32 {
    PAD + if none_here { NOTE_H } else { visible.div_ceil(cols.max(1)) as f32 * row_h + FOOT_H } + 12.0
}

/// The More faces `new` as they are put on the screen over `old`, by the rule of the Unnamed faces
/// ([`super::unnamed::settle`]): each confirmation changes how alike every face is, and the engine's order with it; the face after
/// the one that left takes its place and the rest of its row stays, and once the engine's order is final (`complete`) every other
/// place is sorted again by it.
fn keep_more(old: &[Face], new: &[Face], complete: bool, shown: super::unnamed::Shown, cols: Option<usize>, seen: &mut MoreSeen) -> Vec<Face> {
    use super::unnamed::{Grid, Rows, Unnamed, UnnamedFace, keep_places_gone, settle};
    let list = |faces: &[Face]| Unnamed {
        faces: faces
            .iter()
            .map(|f| UnnamedFace { photo: f.photo, index: f.index, rect: f.rect, view: f.rect, suggestion: None, stack: Vec::new(), last: false })
            .collect(),
        complete,
        ..Default::default()
    };
    let by: std::collections::HashMap<face_tile::FaceKey, &Face> = new.iter().map(|f| ((f.photo, f.index), f)).collect();
    let order = list(new);
    let (placed, gone) = keep_places_gone(&list(old), order.clone(), shown, &|_| false, &mut seen.left);
    let grid = cols.map(|cols| Grid::plain(shown, cols));
    let placed = settle(placed, &order, &gone, shown, Rows { grid: grid.as_ref(), cells_of: &|_| 1 }, &mut seen.resort);
    placed.faces.iter().filter_map(|f| by.get(&(f.photo, f.index)).map(|f| (*f).clone())).collect()
}

/// The page for `who`, asked for again only when the catalog changed, or (while the scan runs) at most once a second
/// as it learns more faces. During a visit the More faces on the screen keep their places ([`keep_more`]); `new_visit` starts
/// with the engine's order.
fn page_for(app: &mut LightcraftApp, who: &PersonRef, now: f64, new_visit: bool) -> Arc<PersonPage> {
    if new_visit && std::mem::take(&mut app.caches.more_seen).kept {
        app.caches.person_page = None;
    }
    let (rev, indexed) = (app.session.catalog.revision, app.session.face_index_generation());
    if let Some((n, r, i, at, page)) = &app.caches.person_page
        && n == who
        && *r == rev
        && !page.updating
        && ((*i == indexed && page.pending == 0) || now - *at < 1.0)
    {
        return page.clone();
    }
    let previous = app.caches.person_page.as_ref().filter(|(n, r, i, _, page)| n == who && *r == rev && (page.updating || *i == indexed));
    let retained = previous.map(|(_, _, i, _, page)| (*i, page.clone()));
    let mut query = request(who);
    query["budgetMs"] = json!(4);
    query["moreOnly"] = json!(retained.is_some());
    let v = app.session.execute("faces.person", &query).unwrap_or(Value::Null);
    let mut page = parse(&v);
    let confirmed_indexed = if let Some((i, previous)) = retained {
        page.name = previous.name.clone();
        page.total = previous.total;
        page.in_library = previous.in_library;
        page.confirmed = previous.confirmed.clone();
        i
    } else {
        indexed
    };
    if let Some((n, _, _, _, old)) = &app.caches.person_page
        && n == who
        && !old.more.is_empty()
        && (!old.updating || app.caches.more_seen.kept)
        && let Some(shown) = app.caches.more_seen.shown
    {
        // (the faces rejected during the visit are tiles too, and keep their places among the others)
        let rejected = &app.ui.rejected_faces;
        let (was, now) = (rejected.put_back(&old.more), rejected.put_back(&page.more));
        let cols = app.caches.more_seen.layout.map(|l| l.cols);
        page.more = keep_more(&was, &now, !page.updating, shown, cols, &mut app.caches.more_seen);
        app.caches.more_seen.kept = true;
    }
    let page = Arc::new(page);
    app.caches.person_page = Some((who.clone(), rev, confirmed_indexed, now, page.clone()));
    page
}

/// The faces of `more`, in the order shown, through the tile of `face`, and any later one exactly as alike. The place, not the
/// score, is the boundary: tiles keep their places while faces are confirmed and the scores change, so a face further down
/// may by now be more alike than this one, and one nobody has looked at must not be named.
fn at_or_above(more: &[&Face], face: face_tile::FaceKey) -> Vec<(u64, usize)> {
    let Some((at, score)) = more.iter().enumerate().find(|(_, f)| (f.photo, f.index) == face).map(|(i, f)| (i, f.score)) else { return Vec::new() };
    more.iter().enumerate().filter(|(i, f)| *i <= at || f.score == score).map(|(_, f)| (f.photo, f.index)).collect()
}

fn confirm_above(app: &mut LightcraftApp, ctx: &egui::Context, who: &PersonRef, more: &[&Face], face: face_tile::FaceKey) {
    let faces: Vec<Value> = at_or_above(more, face).into_iter().map(|(photo, index)| json!({"photo": photo, "index": index})).collect();
    if !faces.is_empty()
        && let Err(error) = app.run("faces.nameFaces", with_person(json!({"faces": faces}), who, "personId", "name"))
    {
        app.toast_error(ctx, error);
    }
}

/// The faces of a person's two galleries as the page shows them, with the name each strip carries: the faces rejected during
/// this visit are put back where they were as a lone question mark (no name, so nothing new is offered, and a second
/// reject removes the box).
pub struct Lists {
    pub confirmed: Vec<Face>,
    pub more: Vec<Face>,
    pub confirmed_entries: Vec<Entry>,
    pub more_entries: Vec<Entry>,
    /// How many of the confirmed faces (and entries) are on screen: the first ones.
    pub visible: usize,
}

/// `page` of `person` as the galleries show it.
pub fn lists(app: &LightcraftApp, page: &PersonPage, person: &NamedPerson) -> Lists {
    let confirmed = app.ui.rejected_confirmed.put_back(&app.ui.person_rows.order(&page.confirmed));
    let more = app.ui.rejected_faces.put_back(&page.more);
    let entries = |faces: &[Face], rejected: &Rejected| -> Vec<Entry> {
        faces
            .iter()
            .map(|f| Entry {
                key: (f.photo, f.index),
                suggestion: (!rejected.contains((f.photo, f.index))).then(|| person.clone()),
                members: Vec::new(),
            })
            .collect()
    };
    Lists {
        visible: app.ui.person_rows.visible(confirmed.len()),
        confirmed_entries: entries(&confirmed, &app.ui.rejected_confirmed),
        more_entries: entries(&more, &app.ui.rejected_faces),
        confirmed,
        more,
    }
}

/// Reject on a tile (or the Delete key, with any selected face as `face`) of `gallery` of the page of `lists`: the
/// faces whose names were rejected keep their tiles, in place, until the page is left.
pub fn reject(app: &mut LightcraftApp, ctx: &egui::Context, gallery: &Gallery, lists: &Lists, face: face_tile::FaceKey, by: face_tile::By) {
    let (faces, order) = match gallery {
        Gallery::More(_) => (&lists.more, &lists.more_entries[..]),
        _ => (&lists.confirmed, lists.confirmed_entries.get(..lists.visible).unwrap_or(&lists.confirmed_entries)),
    };
    if let face_tile::Rejection::Rejected(keys) = face_tile::reject(app, ctx, gallery, order, face, by) {
        for key in keys {
            let Some(at) = faces.iter().position(|f| (f.photo, f.index) == key) else { continue };
            let Some(f) = faces.get(at) else { continue };
            match gallery {
                Gallery::More(_) => app.ui.rejected_faces.remember(f, at),
                _ => app.ui.rejected_confirmed.remember(f, at),
            }
        }
    }
}

/// The Delete key on the open page: reject the selected faces, as the reject button on one of them does. Whether it did.
pub(crate) fn reject_selected(app: &mut LightcraftApp, ctx: &egui::Context, person: &HeldPerson) -> bool {
    let Some(gallery) = app.ui.face_gallery.clone() else { return false };
    let (Gallery::Confirmed(n) | Gallery::More(n)) = &gallery else { return false };
    let Some(face) = app.ui.unnamed_selected.iter().min().copied().filter(|_| n == person.who()) else { return false };
    let Some((cached, _, _, _, page)) = &app.caches.person_page else { return false };
    if cached != person.who() {
        return false;
    }
    let lists = lists(app, &page.clone(), &person.named(&app.session.catalog));
    reject(app, ctx, &gallery, &lists, face, face_tile::By::Key);
    true
}

/// The page-scoped A key takes precedence over View ▸ Visualize Spots only for a visible More tile. Called before the
/// general shortcut dispatcher, using the previous frame's registered rectangles as the pointer's target.
pub(crate) fn handle_bulk_key(app: &mut LightcraftApp, ctx: &egui::Context) -> bool {
    if app.ui.view != crate::state::ViewMode::People || app.ui.dialog.is_some() || ctx.text_edit_focused() {
        return false;
    }
    let Some(person) = app.ui.person_page.clone() else { return false };
    if !ctx.input(|i| i.modifiers == egui::Modifiers::NONE && i.key_pressed(egui::Key::A)) {
        return false;
    }

    let Some((cached, cached_revision, _, _, page)) = &app.caches.person_page else { return false };
    if cached != person.who() || *cached_revision != app.session.catalog.revision {
        return false;
    }
    let page = page.clone();
    let pointer = ctx.pointer_hover_pos();
    let target = page
        .more
        .iter()
        .filter(|f| !app.ui.rejected_faces.contains((f.photo, f.index)))
        .find(|f| {
            let widget = format!("more-face:{}:{}", f.photo, f.index);
            app.widgets.iter().any(|(id, rect)| id == &widget && pointer.is_some_and(|p| rect.contains(p)))
        })
        .or_else(|| {
            page.more.iter().filter(|f| !app.ui.rejected_faces.contains((f.photo, f.index))).find(|f| {
                ctx.memory(|m| {
                    m.has_focus(face_tile::widget_id("more", "face", (f.photo, f.index)))
                        || m.has_focus(face_tile::widget_id("more", "above", (f.photo, f.index)))
                })
            })
        });
    let Some(target) = target else { return false };
    let more: Vec<&Face> = page.more.iter().filter(|f| !app.ui.rejected_faces.contains((f.photo, f.index))).collect();
    confirm_above(app, ctx, person.who(), &more, (target.photo, target.index));
    true
}

pub fn show(app: &mut LightcraftApp, ui: &mut egui::Ui, person: &HeldPerson) {
    let who = person.who();
    let t = Tokens::get(ui.ctx());
    let now = ui.input(|i| i.time);
    let pass = ui.ctx().cumulative_pass_nr();
    app.ui.rejected_faces.visit(who, pass);
    app.ui.rejected_confirmed.visit(who, pass);
    let new_visit = app.ui.person_rows.visit(who, pass);
    let page = page_for(app, who, now, new_visit);
    app.ui.person_rows.see(&page.confirmed);
    if page.updating {
        ui.ctx().request_repaint();
    }
    let mut shown = person.named(&app.session.catalog);
    if !page.name.is_empty() {
        shown.name = page.name.clone();
    }
    let shown_name = shown.name.clone();
    let gap = craft::ui::runtime::env::Env::of(ui).tokens.space.gap;
    ui.add_space(gap.item);
    ui.horizontal(|ui| {
        ui.add_space(PAD - 4.0);
        let back = Button::new(crate::i18n::tr("People"))
            .id_salt("person:back")
            .variant(craft::theme::Variant::GHOST)
            .icon(IconSpec::glyph(&super::detail::host::IconGlyph(crate::icons::Icon::ChevronLeft)))
            .show(ui);
        // Measurement must not publish automation targets or dispatch page actions.
        if super::detail::host::live(ui) {
            register_response("person:back", back.response.rect, &back.response);
            if back.clicked() {
                let _ = app.run("view.people", json!({}));
            }
        }
        ui.label(RichText::new(&shown_name).font(Tokens::role(ui, TypeRole::Heading)).color(t.text));
        let rename = Button::new(crate::i18n::tr("Rename Person…")).id_salt("person:rename").variant(craft::theme::Variant::GHOST).show(ui);
        // Measurement must not publish automation targets or dispatch page actions.
        let real_pass = !ui.is_sizing_pass() && !craft::ui::runtime::measure::active(ui.ctx());
        if real_pass {
            register_response("person:rename", rename.response.rect, &rename.response);
        }
        if real_pass && rename.clicked() {
            super::people::open_rename(app, &shown);
        }
        // photos, as on their card: a photo with two faces of theirs counts once
        ui.label(RichText::new(super::people::photo_count_text(page.total)).color(t.text_dim));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.add_space(PAD - 4.0);
            let photos = Button::new(crate::i18n::tr("Show photos"))
                .id_salt("person:photos")
                .variant(craft::theme::Variant::GHOST)
                .tooltip(crate::i18n::tr("Their photos in the grid"))
                .show(ui);
            let clicked = photos.clicked();
            let response = photos.response;
            let real_pass = !ui.is_sizing_pass() && !craft::ui::runtime::measure::active(ui.ctx());
            if real_pass {
                register_response("person:photos", response.rect, &response);
            }
            if real_pass && clicked {
                super::people::leave_for_photos(app, Some(person), true);
                // (from the People view, the grid toggle goes back to the grid last on show)
                let _ = app.run("view.gridToggle", json!({}));
            }
        });
    });
    ui.add_space(gap.stack);
    // (a person with faces in the library but none in the People view's photos has a page, saying so)
    if page.total == 0 && page.in_library == 0 && app.ui.rejected_confirmed.is_empty() {
        super::empty_message(
            ui,
            ui.available_rect_before_wrap(),
            "No faces by that name",
            "They may have been renamed or removed. Go back to People", // (empty_message translates both)
        );
        return;
    }
    // the faces rejected on this visit stay where they were, as question marks
    let mut lists = lists(app, &page, &shown);
    let more: Vec<&Face> = lists.more.iter().collect();
    // (what "all above" and the A key may confirm: the faces with a suggestion left)
    let suggested: Vec<&Face> = more.iter().copied().filter(|f| !app.ui.rejected_faces.contains((f.photo, f.index))).collect();
    // what the "More" section says when it has no faces to show
    let recognising = app.caches.faces_active || page.ready;
    // with a model installed the button switches recognition on; without one it opens Settings ▸ Faces
    let step = if recognising { super::faces::Setup::Running } else { super::faces::setup(app, ui.ctx()) };
    let note: Option<String> = if step == super::faces::Setup::TurnOn {
        Some(crate::i18n::tr_format!("Face recognition is off. Turn it on to find more photos of {name}.", name = shown_name))
    } else if !recognising {
        Some(crate::i18n::tr_format!("Face recognition needs a model, in Settings, to find more photos of {name}.", name = shown_name))
    } else if page.updating {
        Some(format!("{}  {} / {}", crate::i18n::tr("Finding faces"), page.matching.0, page.matching.1))
    } else if more.is_empty() && page.pending > 0 {
        Some(crate::i18n::tr_format!("Looking through your photos… {n} left", n = page.pending))
    } else if more.is_empty() {
        Some(crate::i18n::tr_format!("No other faces look like {name} yet. Faces appear here as your photos are scanned.", name = shown_name))
    } else {
        None
    };
    let ppp = ui.ctx().pixels_per_point();
    let edge = super::people::tile_edge(app.ui.thumb_size);
    let tile_h = edge + STRIP_H;
    let (confirmed_gallery, more_gallery) = (Gallery::Confirmed(who.clone()), Gallery::More(who.clone()));
    let (confirmed_entries, more_entries) = (&lists.confirmed_entries, &lists.more_entries);
    // what was selected and has since been named, hidden or removed is no longer selected
    face_tile::retain_present(app, &more_gallery, &more_entries.iter().map(|e| e.key).collect());
    let mut hit: Option<(TileEvent, Face, Gallery)> = None;
    let mut visible = lists.visible;
    let row_h = tile_h + super::people::TILE_GAP;
    let none_here = lists.confirmed.is_empty();
    let mut area = egui::ScrollArea::vertical().auto_shrink(false);
    let was = app.caches.more_seen.layout;
    if new_visit {
        area = area.vertical_scroll_offset(0.0);
    } else if let Some(was) = was {
        // a row of confirmed faces that came above the More faces moves the view by its height, so the More tile under the pointer
        // stays there (not while the pointer is on the confirmed faces: then those stay)
        let moved = more_top(visible, was.cols, row_h, none_here) - was.more_top;
        let on_more = ui.ctx().pointer_latest_pos().is_none_or(|p| p.y >= was.more_y);
        if moved != 0.0 && on_more && was.more_top + SECTION_H < was.bottom {
            area = area.vertical_scroll_offset((was.top + moved).max(0.0));
        }
    }
    area.show_viewport(ui, |ui, viewport| {
        let width = ui.available_width();
        let cols = super::people::columns(width, edge);
        // the Confirmed section shows what its rows hold, or all when opened; a selection never reaches the faces left out
        app.ui.person_rows.set_cols(cols);
        let total = lists.confirmed.len();
        visible = app.ui.person_rows.visible(total);
        let shown_ids: std::collections::HashSet<(u64, usize)> = confirmed_entries.iter().take(visible).map(|e| e.key).collect();
        face_tile::retain_present(app, &confirmed_gallery, &shown_ids);
        let confirmed_rows = visible.div_ceil(cols);
        let more_rows = more.len().div_ceil(cols);
        // no faces of theirs in these photos (`none_here`): a line says so where the faces would be
        let more_top = more_top(visible, cols, row_h, none_here);
        let total_h = more_top + SECTION_H + more_rows as f32 * row_h + PAD;
        // (a row that empties at the end of More leaves room below the last tile, it never pulls the view down)
        let total_h = if was.is_some() && !new_visit { total_h.max(viewport.bottom()) } else { total_h };
        let (area, _) = ui.allocate_exact_size(vec2(width, total_h), Sense::hover());
        // where the More faces lie on the screen: what the next list keeps in place
        let row_at = |y: f32| ((y - more_top - SECTION_H) / row_h).max(0.0);
        let above = (row_at(viewport.top()).floor() as usize).min(more_rows) * cols;
        let end = (row_at(viewport.bottom()).ceil() as usize).min(more_rows) * cols;
        let (above, end) = (above.min(more.len()), end.min(more.len()));
        app.caches.more_seen.shown = Some(super::unnamed::Shown { above, on_screen: end.saturating_sub(above) });
        app.caches.more_seen.layout =
            Some(PageLayout { cols, more_top, more_y: area.top() + more_top, top: viewport.top(), bottom: viewport.bottom() });
        // the scroll area gives the viewport relative to its content; the grids are laid out on screen, so it goes there too
        // (else the first row drawn runs ahead of the scroll offset, and far enough down no tile is drawn at all)
        let layout = Layout { name: &shown_name, viewport: viewport.translate(area.min.to_vec2()), cols, edge, ppp };
        let origin = |top: f32| area.min + vec2(PAD, top);
        let confirmed: Vec<&Face> = lists.confirmed.iter().take(visible).collect();
        let shown_entries = confirmed_entries.get(..visible).unwrap_or(confirmed_entries);
        if none_here {
            let line = crate::i18n::tr_format!("{name} has no named faces in these photos.", name = shown_name);
            ui.painter().text(pos2(area.left() + PAD, area.top() + PAD + NOTE_H / 2.0), Align2::LEFT_CENTER, line, t.font(13.0), t.text_dim);
        }
        let mut shown = draw_grid(app, ui, &Grid { gallery: &confirmed_gallery, faces: &confirmed, entries: shown_entries, origin: origin(PAD), layout: &layout }, &mut hit);
        if !none_here {
            let top = PAD + confirmed_rows as f32 * row_h;
            confirmed_foot(app, ui, &lists.confirmed_entries, &confirmed_gallery, visible, total, area.min + vec2(PAD, top));
        }
        // the "More" section
        let heading = pos2(area.left() + PAD, area.top() + more_top + 14.0);
        let title = ui.painter().text(heading, Align2::LEFT_CENTER, crate::i18n::tr("More"), Tokens::role(ui, TypeRole::Heading), t.text);
        let sub = match &note {
            Some(n) => n.clone(),
            None => crate::i18n::tr_format!(
                "Faces that look like {name}. Click one to select it, use the check to confirm, ↑ for all above or × if it is not them; click a name to give the face to someone else.",
                name = shown_name
            ),
        };
        ui.painter().text(
            pos2(area.left() + PAD, area.top() + more_top + 36.0),
            Align2::LEFT_CENTER,
            sub,
            Tokens::role(ui, TypeRole::Body),
            t.text_dim,
        );
        if !recognising {
            // beside the heading, above the line of text (which can be long)
            let r = Rect::from_min_size(pos2(title.right() + 14.0, heading.y - 12.0), vec2(120.0, 24.0));
            let label = if step == super::faces::Setup::TurnOn { "Turn on" } else { "Open Settings" };
            let b = Button::new(crate::i18n::tr(label)).id_salt("faces:setup").variant(craft::theme::Variant::GHOST).show_at(ui, r);
            if super::detail::host::live(ui) {
                register_response("faces:setup", r, &b.response);
                if b.clicked() {
                    if step == super::faces::Setup::TurnOn {
                        super::faces::take_step(app, ui.ctx(), step);
                    } else {
                        let _ = app.run("app.settings", json!({"tab": "faces"}));
                    }
                }
            }
        }
        shown += draw_grid(app, ui, &Grid { gallery: &more_gallery, faces: &more, entries: more_entries, origin: origin(more_top + SECTION_H), layout: &layout }, &mut hit);
        // the picture cache keeps every face on screen
        app.renderer.want_variants(shown);
    });
    lists.visible = visible;
    if let Some((what, f, gallery)) = hit {
        match what {
            TileEvent::Open => {
                // their photos, with the one clicked open; a More face is not named as them yet, so that filter would hide its photo
                super::people::leave_for_photos(app, Some(person), matches!(gallery, Gallery::Confirmed(_)));
                let _ = app.run("library.select", json!({"ids": [f.photo], "active": f.photo}));
                let _ = app.run("view.detail", json!({}));
                // Escape comes back to this page; the People button to everyone, with this person next to its title
                app.ui.person_from = Some((Some(person.clone()), f.photo));
                app.ui.last_person = Some(person.clone());
                app.ui.person_page = None;
            }
            TileEvent::Confirm => {
                // on a selected tile the whole selection is confirmed, each face as the person; else this face alone
                face_tile::confirm_own(app, ui.ctx(), &gallery, &lists.more_entries, (f.photo, f.index));
            }
            TileEvent::ConfirmAbove => confirm_above(app, ui.ctx(), who, &suggested, (f.photo, f.index)),
            TileEvent::Hide => reject(app, ui.ctx(), &gallery, &lists, (f.photo, f.index), face_tile::By::Cross),
            _ => {}
        }
    }
}

/// The row under the confirmed tiles: Select all (the faces on screen), and the button that opens the rest or closes it again.
fn confirmed_foot(app: &mut LightcraftApp, ui: &mut egui::Ui, entries: &[Entry], gallery: &Gallery, visible: usize, total: usize, at: Pos2) {
    let keys: Vec<face_tile::FaceKey> = entries.iter().take(visible).map(|e| e.key).collect();
    let all = !keys.is_empty() && face_tile::selection(app, gallery).len() == keys.len();
    let r = Rect::from_min_size(at + vec2(0.0, 4.0), vec2(110.0, 24.0));
    let b = ui.put(r, egui::Button::new(crate::i18n::tr(if all { "Select none" } else { "Select all" })));
    register(ui, "person:selectAll", b.rect);
    if b.clicked() {
        if all {
            face_tile::clear_selection(app);
        } else {
            face_tile::select_all(app, gallery, keys);
        }
    }
    if app.ui.person_rows.needs_button(total) {
        // (no number: the header counts photos, and a count of the faces here beside it only confuses)
        let label = crate::i18n::tr(if app.ui.person_rows.expanded { "Show fewer" } else { "Show all" }).to_string();
        let r = Rect::from_min_size(at + vec2(120.0, 4.0), vec2(130.0, 24.0));
        let b = ui.put(r, egui::Button::new(label));
        register(ui, "person:showAll", b.rect);
        if b.clicked() {
            app.ui.person_rows.expanded = !app.ui.person_rows.expanded;
            // (asked for: the button stays where it is and the More faces move)
            app.caches.more_seen.layout = None;
        }
    }
}

/// One of the page's galleries, laid out from `origin` (its top left, in the scroll area) in rows of `cols` tiles.
struct Grid<'a> {
    gallery: &'a Gallery,
    faces: &'a [&'a Face],
    /// The same faces as the shared tile's list, the name on each strip being the person's.
    entries: &'a [Entry],
    origin: Pos2,
    layout: &'a Layout<'a>,
}

/// What the page's galleries have in common.
struct Layout<'a> {
    /// The person's name.
    name: &'a str,
    viewport: Rect,
    cols: usize,
    /// A tile's picture edge, and pixels per point (for the size of the face picture).
    edge: f32,
    ppp: f32,
}

/// Draw the rows of `grid` that are on screen (only they ask for a face render); returns how many tiles that was. Faces
/// pressed on in a way the page acts on after the frame (open the photo, the hover buttons) are left in `hit`.
fn draw_grid<'a>(app: &mut LightcraftApp, ui: &mut egui::Ui, grid: &Grid<'a>, hit: &mut Option<(TileEvent, Face, Gallery)>) -> usize {
    let tile_h = grid.layout.edge + STRIP_H;
    let row_h = tile_h + super::people::TILE_GAP;
    let col_w = grid.layout.edge + super::people::TILE_GAP;
    let rows = grid.faces.len().div_ceil(grid.layout.cols);
    let cell = |i: usize| {
        Rect::from_min_size(
            grid.origin + vec2((i % grid.layout.cols) as f32 * col_w, (i / grid.layout.cols) as f32 * row_h),
            vec2(grid.layout.edge, tile_h),
        )
    };
    // Tab moved the name box to a tile that may be off screen
    if let Some(i) = app.ui.unnamed_scroll.and_then(|key| grid.entries.iter().position(|e| e.key == key)) {
        app.ui.unnamed_scroll = None;
        ui.scroll_to_rect(cell(i).expand2(vec2(0.0, super::people::TILE_GAP)), None);
    }
    let first = (((grid.layout.viewport.top() - grid.origin.y) / row_h).floor().max(0.0) as usize).min(rows);
    let last = (((grid.layout.viewport.bottom() - grid.origin.y) / row_h).ceil().max(0.0) as usize).min(rows);
    let mut shown = 0;
    for i in (first * grid.layout.cols)..(last * grid.layout.cols).min(grid.faces.len()) {
        let Some(f) = grid.faces.get(i) else { break };
        shown += 1;
        if let Some(event) = draw_tile(app, ui, grid, i, cell(i), f) {
            *hit = Some((event, (*f).clone(), grid.gallery.clone()));
        }
    }
    shown
}

/// One tile of `grid`: the event for the page to act on after the frame, if any (selecting, opening the name box and the
/// box itself are handled here).
fn draw_tile<'a>(app: &mut LightcraftApp, ui: &mut egui::Ui, grid: &Grid<'a>, i: usize, r: Rect, f: &Face) -> Option<TileEvent> {
    let key = (f.photo, f.index);
    let more = matches!(grid.gallery, Gallery::More(_));
    // a face rejected on this visit is a lone question mark: nothing to confirm, only the cross (which removes the box)
    let rejected = if more { app.ui.rejected_faces.contains(key) } else { app.ui.rejected_confirmed.contains(key) };
    // a confirmed face has the cross alone
    let hover = Some(Hover {
        confirm: more && !rejected,
        above: more && !rejected,
        hide: true,
        removes: rejected,
        person: grid.layout.name,
        score: f.score,
        above_count: grid
            .faces
            .iter()
            .enumerate()
            .filter(|(n, c)| (*n <= i || c.score == f.score) && !app.ui.rejected_faces.contains((c.photo, c.index)))
            .count(),
        positional: false,
    });
    let suggestion = (!rejected).then_some(grid.layout.name);
    let spec = FaceTile { key, view: f.rect, suggestion, named: !more, prefix: if more { "more" } else { "person" }, hover, count: 0, open: false };
    let selected = face_tile::is_selected(app, grid.gallery, key);
    let mut out = None;
    match face_tile::show(app, ui, r, &spec, selected, grid.layout.ppp) {
        TileEvent::Name => {
            if let Some(e) = grid.entries.get(i) {
                face_tile::open(app, ui.ctx(), e);
            }
        }
        TileEvent::Click { shift } => face_tile::click(app, grid.gallery, grid.entries, i, shift),
        TileEvent::None => {}
        event => out = Some(event),
    }
    if app.ui.name_edit.as_ref().is_some_and(|e| (e.photo, e.index) == key) {
        let list = Listing { gallery: grid.gallery, order: grid.entries, at: i };
        if let Some(to) = face_tile::name_box_for(app, ui.ctx(), r, &list) {
            app.ui.unnamed_scroll = Some(to);
        }
    }
    out
}

#[cfg(test)]
#[path = "tests_named_person_actions.rs"]
mod named_person_actions_tests;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_above_takes_the_tiles_through_this_one_and_later_ties_and_only_visible_faces() {
        let face = |photo, score| Face { photo, index: 0, rect: lightcraft_geom::Rect { x0: 0.0, y0: 0.0, x1: 1.0, y1: 1.0 }, score };
        // (faces 3 and 6: tiles that kept their places while the scores changed)
        let candidates = [face(1, 0.95), face(2, 0.80), face(3, 0.70), face(4, 0.80), face(5, 0.60), face(6, 0.97), face(7, 0.60)];
        let dismissed = (2_u64, 0_usize);
        let shown: Vec<&Face> = candidates.iter().filter(|f| (f.photo, f.index) != dismissed).collect();
        assert_eq!(at_or_above(&shown, (4, 0)), vec![(1, 0), (3, 0), (4, 0)], "every tile shown above it, without the dismissed face");
        assert_eq!(at_or_above(&shown, (1, 0)), vec![(1, 0)], "the first names only itself, though a face further down is more alike");
        assert_eq!(at_or_above(&shown, (5, 0)), vec![(1, 0), (3, 0), (4, 0), (5, 0), (7, 0)], "a later tie belongs to it");
        assert!(at_or_above(&shown, (2, 0)).is_empty(), "a face that is not shown names nobody");
    }

    #[test]
    fn a_rejected_face_goes_back_where_it_was_until_the_page_is_left() {
        let face = |photo| Face { photo, index: 0, rect: lightcraft_geom::Rect { x0: 0.0, y0: 0.0, x1: 1.0, y1: 1.0 }, score: 0.5 };
        let mut rejected = Rejected::default();
        rejected.visit(&"Ann".into(), 10);
        rejected.remember(&face(3), 2);
        rejected.remember(&face(3), 0);
        let engine = [face(1), face(2), face(4)];
        let shown: Vec<u64> = rejected.put_back(&engine).iter().map(|f| f.photo).collect();
        assert_eq!(shown, [1, 2, 3, 4], "in the place it had, once");
        // the engine still listing it (a page asked for before the catalog changed) is not a second tile
        assert_eq!(rejected.put_back(&[face(1), face(3)]).len(), 2);
        // a place past the end is the end
        rejected.remember(&face(9), 50);
        assert_eq!(rejected.put_back(&[]).iter().map(|f| f.photo).collect::<Vec<_>>(), [3, 9]);
        // the next pass is the same visit; one that went by without the page, or another person, starts a new one
        rejected.visit(&" ann ".into(), 11);
        assert!(rejected.contains((3, 0)));
        rejected.visit(&"Ann".into(), 14);
        assert!(!rejected.contains((3, 0)), "the page was not drawn in between");
        rejected.remember(&face(3), 0);
        rejected.visit(&"Bob".into(), 15);
        assert!(!rejected.contains((3, 0)));
    }

    #[test]
    fn the_engines_answer_becomes_a_page_and_odd_entries_are_left_out() {
        let v = json!({
            "name": "Jane Doe", "total": 2, "ready": true, "pendingPhotos": 7,
            "confirmed": [
                {"photo": 3, "index": 0, "rect": {"x0": 0.1, "y0": 0.2, "x1": 0.3, "y1": 0.5}},
                {"photo": 4, "index": 1},
                {"photo": "x", "index": 0, "rect": {"x0": 0.1, "y0": 0.2, "x1": 0.3, "y1": 0.5}},
            ],
            "more": [{"photo": 9, "index": 2, "score": 0.5, "rect": {"x0": 0.0, "y0": 0.0, "x1": 1.0, "y1": 1.0}}],
        });
        let page = parse(&v);
        assert_eq!((page.name.as_str(), page.total, page.ready, page.pending), ("Jane Doe", 2, true, 7));
        assert_eq!(page.confirmed.len(), 1, "a face without a box or a photo is dropped");
        assert_eq!((page.confirmed[0].photo, page.confirmed[0].index), (3, 0));
        assert_eq!((page.more.len(), page.more[0].score), (1, 0.5));
        // nothing, or nonsense, is an empty page and not a crash
        for bad in [Value::Null, json!([]), json!({"confirmed": "x", "more": 5, "total": -1})] {
            assert_eq!(parse(&bad), PersonPage::default(), "{bad}");
        }
    }

    #[test]
    fn forgetting_removed_faces_moves_the_later_ones_of_their_photos_up_with_their_places() {
        let face = |photo, index| Face { photo, index, rect: lightcraft_geom::Rect { x0: 0.0, y0: 0.0, x1: 1.0, y1: 1.0 }, score: 0.5 };
        let mut rejected = Rejected::default();
        rejected.visit(&"Ann".into(), 1);
        rejected.remember(&face(1, 0), 0);
        rejected.remember(&face(1, 1), 1);
        rejected.remember(&face(2, 0), 2);
        rejected.forget(&[(1, 0)]);
        assert!(!rejected.contains((1, 1)) && rejected.contains((1, 0)) && rejected.contains((2, 0)));
        let shown = rejected.put_back(&[]);
        assert_eq!(shown.iter().map(|f| (f.photo, f.index)).collect::<Vec<_>>(), [(1, 0), (2, 0)]);
        assert_eq!(
            rejected.put_back(&[face(7, 0), face(8, 0)]).iter().map(|f| f.photo).collect::<Vec<_>>(),
            [1, 2, 7, 8],
            "places moved up with the removed tile"
        );
    }
}
