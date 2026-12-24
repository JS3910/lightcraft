//! People: a card per person named on faces (read from XMP): a close-up of their face and how many photos they are in
//! (a small number on the picture). A click opens that person's page (`person.rs`): only their cropped faces, and the
//! faces that look like them. Below the people, the groups of faces that seem to be somebody nobody has named
//! (`suggested.rs`), and the faces nobody has named yet (`unnamed.rs`), to be named a group at a time.
//!
//! Everything here works from the photos the grid shows (`Session::people_view_photos`: the source chosen in the sidebar,
//! every filter, a held view, stacks with all their photos, library photos only): the cards (`faces.people`), the Unnamed
//! faces (`faces.unnamed`) and a person's page (`faces.person`) are asked for with `scope: "view"`, and the header names
//! the source. [`follow_view`] starts the faces afresh when the source or a filter changes. The face scan does those photos
//! first (`faces.pump`).
//!
//! The thumbnail-size slider in the bottom bar sizes the faces here too (with its own smaller and larger limits), and
//! every face is cut from the same kind of box (the detector's, once the scan has looked at it), so faces are shown
//! equally close. Only the rows on screen ask for a face render (the engine caches them, memory and disk).

use craft::ui::buttons::Button;
use craft::ui::contract::{Props as _, Show as _};
use craft::ui::primitives::IconSpec;
use egui::{Align2, Color32, Rect, Sense, Stroke, StrokeKind, pos2, vec2};
use lightcraft_catalog::Person;
use serde_json::json;

use crate::LightcraftApp;
use crate::held_person::{HeldPerson, NamedPerson, with_person};
use crate::theme::Tokens;
use crate::widgets::register;
use craft::theme::TypeRole;

pub(super) const GAP: f32 = 14.0;
pub(super) const PAD: f32 = 20.0;
const HEADER_H: f32 = 44.0;
/// The name under a card's picture.
pub(super) const NAME_H: f32 = 26.0;
/// The unnamed-faces heading and its hints.
const SECTION_H: f32 = 70.0;

/// The line above the boxes without a clear face.
const LAST_H: f32 = 34.0;

/// `thumb` (the thumbnail slider, 90 to 480) as a position between `low` and `high`.
fn between(thumb: f32, low: f32, high: f32) -> f32 {
    let f = (thumb - 90.0) / (480.0 - 90.0);
    low + if f.is_finite() { f.clamp(0.0, 1.0) } else { 0.4 } * (high - low)
}

/// A person card's face picture (points) for the thumbnail slider's value.
pub fn card_edge(thumb: f32) -> f32 {
    between(thumb, 84.0, 260.0)
}

/// A face tile's picture (points), for the unnamed faces and a person's page.
pub fn tile_edge(thumb: f32) -> f32 {
    between(thumb, 56.0, 180.0)
}

/// How the People view lay out in a frame: what the next frame needs to keep the faces still when the person cards above them
/// take another row.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Layout {
    /// Person cards a row.
    pub(crate) cols: usize,
    /// The height of the person cards, above the faces.
    cards: f32,
    /// The height of the suggested people, between those and the faces.
    suggested: f32,
    /// The part of the view that was in the window, from the top of the cards.
    top: f32,
    bottom: f32,
}

/// The height of `people` person cards, `cols` a row (a line of text when there are none).
fn cards_height(people: usize, cols: usize, row_h: f32) -> f32 {
    if people == 0 { 40.0 } else { PAD + people.div_ceil(cols.max(1)) as f32 * row_h }
}

/// How many `edge`-wide cells (with the gap between them) fit across `width`.
pub(super) fn columns(width: f32, edge: f32) -> usize {
    (((width - PAD * 2.0 + GAP) / (edge + GAP)).floor() as usize).max(1)
}

pub(super) const TILE_GAP: f32 = GAP;

/// `text` shortened with "…" until it is no wider than `max_w` in `font` (measured, not guessed).
/// The tooltip of a name shown as `shown`, a shortened `full` (see [`fit`]): the whole name above `tip`; just `tip` when
/// nothing was cut.
pub(super) fn full_name_tip(full: &str, shown: &str, tip: &str) -> String {
    if full == shown {
        tip.to_string()
    } else {
        format!(
            "{full}
{tip}"
        )
    }
}

pub(super) fn fit(painter: &egui::Painter, text: &str, font: egui::FontId, max_w: f32) -> String {
    let width = |s: &str| painter.layout_no_wrap(s.to_string(), font.clone(), Color32::WHITE).size().x;
    if width(text) <= max_w {
        return text.to_string();
    }
    let chars: Vec<char> = text.chars().collect();
    (1..chars.len()).rev().map(|n| chars[..n].iter().collect::<String>() + "…").find(|s| width(s) <= max_w).unwrap_or_else(|| "…".to_string())
}

/// Photos being looked at that were opened from the People view ([`leave_for_photos`]).
#[derive(Clone, Debug, PartialEq)]
pub struct PeopleTrip {
    /// The person whose page they were opened from (`None`: the Unnamed faces).
    pub person: Option<HeldPerson>,
    /// The person filter there was before.
    pub before: Option<HeldPerson>,
    /// The person filter that was set for it (`None`: none was).
    pub set: Option<HeldPerson>,
    /// The source the photos come from, as text.
    pub source: String,
}

/// Photos are opened from the People view, from the page of `person` (`None`: from the Unnamed faces). With `filter` the photos
/// shown are narrowed to theirs. Until the People view is shown again a strip above the photos leads back ([`back_strip`]) to the
/// same place, with the person filter there was.
pub(crate) fn leave_for_photos(app: &mut LightcraftApp, person: Option<&HeldPerson>, filter: bool) {
    let before = app.session.filter.person.clone();
    if filter && let Some(person) = person {
        let _ = app.run("library.filter", with_person(json!({}), person.who(), "personId", "person"));
    }
    let set = app.session.filter.person.clone().filter(|now| before.as_ref() != Some(now)).map(Into::into);
    app.ui.people_trip = Some(PeopleTrip { person: person.cloned(), before: before.map(Into::into), set, source: source_of(app) });
}

/// Whether the person filter that opening the photos set is still the one there is.
fn is_still_set(app: &LightcraftApp, trip: &PeopleTrip) -> bool {
    trip.set.as_ref().zip(app.session.filter.person.as_ref()).is_some_and(|(set, now)| set.is(&app.session.catalog, now))
}

/// The source the photos come from, as text: another one ends the way back.
fn source_of(app: &LightcraftApp) -> String {
    format!("{:?}|{:?}|{:?}", app.session.source, app.session.browse, app.session.library_folder)
}

/// The People view is shown again: the person filter that opening a photo set goes back to what it was (unless it was changed
/// meanwhile).
pub(crate) fn come_back(app: &mut LightcraftApp) {
    let Some(trip) = app.ui.people_trip.take() else { return };
    if is_still_set(app, &trip) {
        let before = trip.before.map_or_else(|| json!({"person": null}), |p| with_person(json!({}), p.who(), "personId", "person"));
        let _ = app.run("library.filter", before);
    }
}

/// Back to the page (or the Unnamed faces) the photos were opened from. False when there is none.
pub(crate) fn return_from_photos(app: &mut LightcraftApp) -> bool {
    let Some(person) = app.ui.people_trip.as_ref().map(|t| t.person.clone()) else { return false };
    come_back(app);
    app.ui.person_from = None;
    app.ui.view = crate::state::ViewMode::People;
    app.ui.person_page = person;
    true
}

/// The strip above photos opened from the People view: one button back to where they were opened.
pub(crate) fn back_strip(app: &mut LightcraftApp, ui: &mut egui::Ui) {
    if app.ui.fullscreen || app.ui.view == crate::state::ViewMode::People {
        return;
    }
    let Some(trip) = &app.ui.people_trip else { return };
    let label = match &trip.person {
        Some(person) => crate::i18n::tr_format!("Back to {name}", name = person.named(&app.session.catalog).name),
        None => crate::i18n::tr("Back to People").to_string(),
    };
    let t = Tokens::get(ui.ctx());
    egui::Panel::top("people_back").exact_size(34.0).frame(egui::Frame::NONE.fill(t.chrome)).show(ui, |ui| {
        let full = ui.max_rect();
        let label = fit(ui.painter(), &label, Tokens::role(ui, TypeRole::Body), (full.width() - 70.0).clamp(0.0, 320.0));
        let width = ui.painter().layout_no_wrap(label.clone(), Tokens::role(ui, TypeRole::Body), Color32::WHITE).size().x + 46.0;
        let r = Rect::from_min_size(pos2(full.left() + 12.0, full.center().y - 12.0), vec2(width.min(full.width() - 16.0), 24.0));
        let back = Button::new(label)
            .id_salt("people:return")
            .icon(IconSpec::glyph(&super::detail::host::IconGlyph(crate::icons::Icon::ChevronLeft)))
            .tooltip(crate::i18n::tr("Back to the faces this photo was opened from"))
            .show_at(ui, r);
        if super::detail::host::live(ui) {
            crate::widgets::register_response("people:return", r, &back.response);
            if back.clicked() {
                let _ = app.run("view.returnToPeople", json!({}));
            }
        }
    });
}

/// How wide the Sort menu in the header is.
const SORT_W: f32 = 150.0;

/// The Sort menu in the header: the Named People cards by the most photos or by name (`people.sort`).
fn sort_menu(app: &mut LightcraftApp, ui: &mut egui::Ui, rect: Rect) -> f32 {
    use crate::state::PeopleSort;
    use craft::ui::contract::{Bind, Entry};
    use craft::ui::pickers::Select;
    let current = app.ui.people_sort;
    let entries = [
        Entry::new(PeopleSort::Photos, crate::i18n::tr("Most photos first").to_string()),
        Entry::new(PeopleSort::Name, crate::i18n::tr("By name").to_string()),
    ];
    let t = Tokens::get(ui.ctx());
    // (the menu's name is its visible label)
    let label = crate::i18n::tr("Sort");
    let painted =
        ui.painter().text(pos2(rect.left() - 8.0, rect.center().y), Align2::RIGHT_CENTER, label, Tokens::role(ui, TypeRole::Body), t.text_dim);
    let shown = Select::new(label, Bind::given(current), &entries).id_salt("people:sort").show_at(ui, rect);
    if super::detail::host::live(ui) {
        crate::widgets::register_response("people:sort", shown.response.rect, &shown.response);
        if let Some(by) = shown.events.committed().filter(|by| **by != current) {
            let _ = app.run("people.sort", json!({"by": by.as_str()}));
        }
    }
    painted.left()
}

pub fn show(app: &mut LightcraftApp, ui: &mut egui::Ui) {
    come_back(app);
    follow_view(app);
    if let Some(person) = app.ui.person_page.clone() {
        return super::person::show(app, ui, &person);
    }
    let t = Tokens::get(ui.ctx());
    let now = ui.input(|i| i.time);
    let thumb = app.ui.thumb_size;
    let cards = app.caches.people(&mut app.session, app.ui.people_sort);
    let people = &cards.people;
    let (head, _) = ui.allocate_exact_size(vec2(ui.available_width(), HEADER_H), Sense::hover());
    let body = Tokens::role(ui, TypeRole::Body);
    let title = ui.painter().text(
        pos2(head.left() + PAD, head.center().y),
        Align2::LEFT_CENTER,
        crate::i18n::tr("Named People"),
        Tokens::role(ui, TypeRole::Heading),
        t.text,
    );
    // (nothing here may reach the count at the right: the source name gives way first, then the chip's label)
    let count = people.len().to_string();
    let count_w = ui.painter().layout_no_wrap(count.clone(), body.clone(), Color32::WHITE).size().x;
    // the Sort menu, left of the count (`people.sort`)
    let sort_rect = Rect::from_min_size(pos2(head.right() - PAD - count_w - 12.0 - SORT_W, head.center().y - 12.0), vec2(SORT_W, 24.0));
    let limit = sort_menu(app, ui, sort_rect) - 12.0;
    let is_here = |held: &&HeldPerson| people.iter().any(|p| p.id.is_some() && p.id == held.who().id());
    let last = app.ui.last_person.as_ref().filter(is_here).map(|held| held.named(&app.session.catalog));
    // (the back chip keeps room for its arrow at least)
    let chip_room = if last.is_some() { 44.0 + 14.0 } else { 0.0 };
    // the source they come from, when the view shows a part of the library (an album, a folder, Picks…)
    let narrowed = app.session.people_follow_source();
    let title = if narrowed {
        let source_max = (limit - (title.right() + 8.0) - chip_room).clamp(0.0, 260.0);
        let source = fit(ui.painter(), &format!("· {}", crate::i18n::source_title(&app.session)), body.clone(), source_max);
        let r = ui.painter().text(pos2(title.right() + 8.0, head.center().y), Align2::LEFT_CENTER, source, body.clone(), t.text_dim);
        register(ui, "people:source", r);
        ui.interact(r, egui::Id::unique("people-source"), Sense::hover())
            .on_hover_text(crate::i18n::tr("The people in the photos this view shows. Choose All Photos to see everyone."));
        title.union(r)
    } else {
        title
    };
    // the person page last left (a face opened from it, or its back button): one click returns to it
    let room = limit - (title.right() + 14.0);
    if let Some(last) = last {
        let label_room = (room - 44.0).clamp(0.0, 224.0);
        let label = if label_room < 24.0 { String::new() } else { fit(ui.painter(), &last, body.clone(), label_room) };
        let width = ui.painter().layout_no_wrap(label.clone(), body.clone(), Color32::WHITE).size().x + 44.0;
        let r = Rect::from_min_size(pos2(title.right() + 14.0, head.center().y - 12.0), vec2(width, 24.0));
        let back = Button::new(label)
            .id_salt("people:last")
            .variant(craft::theme::Variant::GHOST)
            .trailing_icon(IconSpec::glyph(&super::detail::host::IconGlyph(crate::icons::Icon::ChevronRight)))
            .tooltip(crate::i18n::tr("Back to this person"))
            .show_at(ui, r);
        if super::detail::host::live(ui) {
            crate::widgets::register_response("people:last", r, &back.response);
            if back.clicked() {
                let _ = app.run("view.person", with_person(json!({}), &last.who(), "personId", "name"));
            }
        }
    }
    ui.painter().text(pos2(head.right() - PAD, head.center().y), Align2::RIGHT_CENTER, count, body, t.text_dim);
    // until face recognition is set up: what it takes, and a button that does the next step
    super::faces::setup_banner(app, ui);
    // the filters narrowing the list (a date, a keyword…), removable here
    let chips = lightcraft_engine::filter_chips(&app.session.filter, &app.session.catalog);
    // Esc with no name box open drops the selection
    clear_selection_on_escape(app, ui.ctx());
    let unnamed = super::unnamed::faces(app, now);
    if unnamed.ordering || app.caches.suggested.now.list.ordering {
        // the order is being worked out on a thread of its own: look again soon, whatever else is (not) happening
        ui.ctx().request_repaint_after(std::time::Duration::from_millis(50));
    }
    app.ui.rejected_unnamed.visit(&"".into(), ui.ctx().cumulative_pass_nr());
    if people.is_empty() && unnamed.faces.is_empty() && !unnamed.is_waiting() && !app.caches.suggested.now.is_shown() {
        empty_view(app, ui, &chips, cards.hidden, narrowed);
        return;
    }
    super::chips::show(app, ui, &chips);
    let ppp = ui.ctx().pixels_per_point();
    let active = app.session.filter.person.as_ref().and_then(|who| app.session.catalog.person_meant(who));
    let (edge, tile) = (card_edge(thumb), tile_edge(thumb));
    let row_h = edge + NAME_H + GAP;
    // While the Unnamed faces keep their places (not sorted afresh), the faces stay still on the screen: the face that moves into
    // a place freed is drawn where the face that left was, under the pointer that clicked.
    let holding = app.caches.unnamed_shown.is_some();
    let mut area = egui::ScrollArea::vertical().auto_shrink(false);
    // a row of person cards that came or went above the faces (a name nobody had) moves the view by its height, while the faces
    // were in view
    if let Some(was) = app.caches.people_layout.filter(|_| holding) {
        let named = cards_height(people.len(), was.cols, row_h) - was.cards;
        let named = if was.cards + 6.0 + SECTION_H < was.bottom { named } else { 0.0 };
        // (the suggested people only once they are scrolled past: a card named is replaced by the next one, under the pointer)
        let suggested = app.caches.suggested.height(was.cols, row_h) - was.suggested;
        let moved = named + if was.top >= was.cards + was.suggested { suggested } else { 0.0 };
        if moved != 0.0 {
            area = area.vertical_scroll_offset((was.top + moved).max(0.0));
        }
    }
    area.show_viewport(ui, |ui, viewport| {
        let width = ui.available_width();
        let cols = columns(width, edge);
        let rows = people.len().div_ceil(cols);
        let named_h = cards_height(people.len(), cols, row_h);
        let suggested_h = app.caches.suggested.height(cols, row_h);
        app.caches.people_layout = Some(Layout { cols, cards: named_h, suggested: suggested_h, top: viewport.top(), bottom: viewport.bottom() });
        let (tile_cols, tile_row) = (columns(width, tile), tile + super::face_tile::STRIP_H + GAP);
        // one cell per entry, and after a stack that was opened one per face of it
        let cells = super::unnamed::cells(&unnamed, &app.ui.unnamed_open);
        let rowed = super::unnamed::Rowed::new(&unnamed, &cells, tile_cols);
        let tile_rows = rowed.rows(cells.len());
        // the rows of the boxes without a clear face lie lower by the line above them
        let last_row = rowed.split_row().unwrap_or(usize::MAX);
        let row_y = |row: usize| row as f32 * tile_row + if row >= last_row { LAST_H } else { 0.0 };
        let section_top = named_h + suggested_h + 6.0;
        let height = section_top + SECTION_H + row_y(tile_rows) + PAD;
        // (a row that empties at the end of the list leaves room below the last tile, never pulls the view down: the room goes as
        // the view is scrolled up)
        let height = if holding { height.max(viewport.bottom()) } else { height };
        let (area, _) = ui.allocate_exact_size(vec2(width, height), Sense::hover());
        let visible = |top: f32, rows: usize, row_h: f32| {
            let first = ((viewport.top() - top) / row_h).floor().max(0.0) as usize;
            let last = (((viewport.bottom() - top) / row_h).ceil().max(0.0) as usize).min(rows);
            first..last
        };
        if people.is_empty() {
            let none = if narrowed {
                "No one in these photos is named yet. Name the faces below."
            } else {
                "No named people yet. Name the faces below to start."
            };
            ui.painter().text(
                pos2(area.left() + PAD, area.top() + 24.0),
                Align2::LEFT_CENTER,
                crate::i18n::tr(none),
                Tokens::role(ui, TypeRole::Body),
                t.text_dim,
            );
        }
        let mut shown = 0;
        for row in visible(PAD, rows, row_h) {
            for col in 0..cols {
                let Some(person) = people.get(row * cols + col) else { break };
                shown += 1;
                let min = area.min + vec2(PAD + col as f32 * (edge + GAP), PAD + row as f32 * row_h);
                let selected = active.is_some() && active == person.id;
                card(app, ui, person, Rect::from_min_size(min, vec2(edge, edge + NAME_H)), edge, ppp, selected);
            }
        }
        // the people who may be in them, nobody having named them
        let at = area.min + vec2(0.0, named_h);
        shown += super::suggested::show(app, ui, &super::suggested::Place { at, width, cols, edge, row_h, ppp });
        // the faces nobody has named
        let top = area.top() + section_top;
        ui.painter().line_segment([pos2(area.left() + PAD, top), pos2(area.right() - PAD, top)], Stroke::new(1.0, t.button_border));
        super::unnamed::section_header(app, ui, &unnamed, pos2(area.left() + PAD, top + 14.0), area.right() - PAD);
        let grid_top = section_top + SECTION_H;
        // Tab moved the name box to a tile that may be off screen
        if let Some(key) = app.ui.unnamed_scroll.take()
            && let Some(i) = super::unnamed::cell_of(&unnamed, &cells, key)
        {
            let (row, col) = rowed.place(i);
            let min = area.min + vec2(PAD + col as f32 * (tile + GAP), grid_top + row_y(row));
            ui.scroll_to_rect(Rect::from_min_size(min, vec2(tile, tile_row)), None);
        }
        // where the list lies on the screen: what a new list keeps in place
        let (upper, lower) = (visible(grid_top, tile_rows, tile_row), visible(grid_top + LAST_H, tile_rows, tile_row));
        let first = if upper.start < last_row { upper.start } else { lower.start.max(last_row) };
        let rows_on = first..if lower.end > last_row { lower.end } else { upper.end.min(last_row) };
        let above = rowed.first(rows_on.start).min(cells.len());
        let end = rowed.first(rows_on.end).min(cells.len()).max(above);
        let shown_now = super::unnamed::shown_cells(&cells, above, end);
        app.caches.unnamed_shown = Some(shown_now);
        app.caches.unnamed_grid = Some(super::unnamed::Grid::of_cells(&cells, shown_now, rowed));
        // (drawn between the rows it is between, which is where a screen reader comes to it)
        let last_header = |ui: &mut egui::Ui| {
            let at = area.min + vec2(PAD, grid_top + row_y(last_row) - LAST_H);
            let r = Rect::from_min_size(at, vec2(width - 2.0 * PAD, LAST_H - GAP / 2.0));
            if ui.clip_rect().intersects(r) {
                super::unnamed::last_header(ui, r);
            }
        };
        let below = rows_on.end;
        for row in rows_on {
            if row == last_row {
                last_header(ui);
            }
            for (col, i) in (rowed.first(row)..rowed.first(row + 1)).enumerate() {
                let Some(cell) = cells.get(i).copied() else { break };
                shown += 1;
                let min = area.min + vec2(PAD + col as f32 * (tile + GAP), grid_top + row_y(row));
                let r = Rect::from_min_size(min, vec2(tile, tile + super::face_tile::STRIP_H));
                // an open stack and its faces sit on a tint
                let (entry, member) = match cell {
                    super::unnamed::Cell::Entry(e) => (e, None),
                    super::unnamed::Cell::Member { entry, face } => (entry, Some(face)),
                };
                let Some(face) = unnamed.faces.get(entry) else { break };
                if super::unnamed::is_open(face, &app.ui.unnamed_open) {
                    let band = r.expand(GAP / 2.0);
                    ui.painter().rect_filled(band, 4.0, Color32::from_rgba_unmultiplied(110, 160, 255, 34));
                    let id = match member.and_then(|at| face.stack.get(at)) {
                        Some(m) => format!("unnamed-tint-member:{}:{}", m.photo, m.index),
                        None => format!("unnamed-tint-stack:{}:{}", face.photo, face.index),
                    };
                    register(ui, id, band);
                }
                let moved_to = match member {
                    Some(at) => super::unnamed::member_tile(app, ui, (entry, at), &unnamed, r, ppp),
                    None => super::unnamed::tile(app, ui, &unnamed, r, face, ppp),
                };
                if let Some(to) = moved_to {
                    app.ui.unnamed_scroll = Some(to);
                }
            }
        }
        if below == last_row {
            last_header(ui);
        }
        // the picture cache keeps all of them (a fixed budget would evict and re-request the same few every frame)
        app.renderer.want_variants(shown);
    });
}

/// Keep what the view holds by face (the selection, the faces rejected in place, an open name box, the faces lists) true to the
/// photos the grid shows now. Called every frame the People view is drawn.
/// - A different question (another source, or any filter changed): nothing of the previous set may act on the new one, so
///   the selection, the faces rejected in place and an open name box are cleared and the lists are asked for afresh
///   (sorted afresh). An open person's page stays open.
/// - The same question with different photos (an edit took some out, or let some in): only the faces of the photos that left
///   are dropped from those; everything else stays.
///   Both lists (the Unnamed faces and an open person's page) are also asked again whenever the photos change without a catalog
///   revision (View ▸ Refresh View, Hold View Until Refreshed turned on or off, a clock-driven filter), as the cards are; the
///   Unnamed faces then keep the tiles on screen in their places ([`super::unnamed::keep_places`]).
/// - The People view was not drawn since the last time (it is opened again): the Unnamed faces are sorted afresh; that is done
///   by [`left`], which the central panel calls in every frame that draws another view.
pub(crate) fn follow_view(app: &mut LightcraftApp) {
    let ask = app.session.view_question();
    let generation = app.session.visible_shared().0;
    let revision = app.session.catalog.revision;
    if let Some((was, seen, seen_revision)) = app.caches.people_seen.clone() {
        if was != ask {
            super::face_tile::forget_positions(app);
            app.ui.unnamed_open.clear();
            app.caches.unnamed = None;
            app.caches.unnamed_shown = None;
            app.caches.unnamed_left.clear();
            app.caches.unnamed_grid = None;
            app.caches.unnamed_resort = None;
            app.caches.suggested = Default::default();
            app.caches.person_page = None;
        } else if seen != generation {
            // (a new catalog revision asks the lists again by itself: only photos that changed without one need this)
            if seen_revision == revision {
                if let Some(page) = app.caches.person_page.as_mut() {
                    // (out of date, as the list below)
                    page.1 = u64::MAX;
                }
                if let Some(cached) = app.caches.unnamed.as_mut() {
                    // out of date, but still what the tiles on screen are kept against
                    cached.0.expire();
                }
            }
            drop_left_photos(app);
        }
    }
    app.caches.people_seen = Some((ask, generation, revision));
}

/// Another view than the People view is drawn in egui pass `pass`: opening the People view again sorts the Unnamed faces afresh.
/// While photos opened from it are looked at ([`leave_for_photos`]) the visit goes on instead: everything stays as it was left.
pub(crate) fn left(app: &mut LightcraftApp, pass: u64) {
    use crate::state::ViewMode;
    // (Escape goes back from the photo, not from the grid or the map)
    if matches!(app.ui.view, ViewMode::PhotoGrid | ViewMode::SquareGrid | ViewMode::Map) {
        app.ui.person_from = None;
    }
    let source = source_of(app);
    // another source, or the person filter taken off: these are no longer the photos that were opened from there
    if app.ui.people_trip.as_ref().is_some_and(|t| t.source != source || (t.set.is_some() && !is_still_set(app, t))) {
        app.ui.people_trip = None;
        app.ui.person_from = None;
    }
    let Some(trip) = &app.ui.people_trip else {
        app.caches.suggested = Default::default();
        return sort_unnamed_afresh(app);
    };
    app.ui.rejected_unnamed.visit(&"".into(), pass);
    if let Some(who) = trip.person.as_ref().map(HeldPerson::who) {
        app.ui.rejected_faces.visit(who, pass);
        app.ui.rejected_confirmed.visit(who, pass);
        app.ui.person_rows.visit(who, pass);
    }
}

/// The Unnamed faces are asked for again and sorted afresh, keeping no tile in its place (open stacks close): what opening the
/// People view and changing the Stacks first switch do.
pub(crate) fn sort_unnamed_afresh(app: &mut LightcraftApp) {
    app.ui.unnamed_open.clear();
    app.caches.unnamed = None;
    app.caches.unnamed_shown = None;
    app.caches.unnamed_left.clear();
    app.caches.unnamed_grid = None;
    app.caches.unnamed_resort = None;
}

/// An edit took photos out of the People view: their faces leave the selection, the faces rejected in place and an open name
/// box, which are otherwise left as they were.
pub(crate) fn drop_left_photos(app: &mut LightcraftApp) {
    let mut inside: std::collections::HashSet<u64> = app.session.people_view_photos().into_iter().map(|p| p.0).collect();
    // on a person's page More looks at the photos outside a person filter naming them: their faces are in the view too
    if let Some(person) = app.ui.person_page.clone() {
        inside.extend(app.session.people_view_photos_for_more(person.who().clone()).into_iter().map(|p| p.0));
    }
    app.ui.unnamed_selected.retain(|(photo, _)| inside.contains(photo));
    for set in [&mut app.ui.rejected_faces, &mut app.ui.rejected_unnamed, &mut app.ui.rejected_confirmed] {
        set.retain_photos(&inside);
    }
    if app.ui.name_edit.as_ref().is_some_and(|e| !inside.contains(&e.photo)) {
        app.ui.name_edit = None;
    }
}

/// The People view with nothing to show. With no faces in the library at all: "No people yet" and where people come from.
/// Else the source leaves none (an album, a folder, Picks… and no filter): "No people in these photos" and where everyone is;
/// or the filters do: how many faces they hide, and then the filter chips, which are removable.
fn empty_view(app: &mut LightcraftApp, ui: &mut egui::Ui, chips: &[lightcraft_engine::FilterChip], hidden: usize, narrowed: bool) {
    let t = Tokens::get(ui.ctx());
    let (title, body) = if hidden == 0 {
        (
            crate::i18n::tr("No people yet"),
            crate::i18n::tr("Face names written to XMP by Lightroom and other apps show up here, and faces found in your photos can be named.")
                .to_string(),
        )
    } else if chips.is_empty() && narrowed {
        // (no filter hides them: the source does)
        (crate::i18n::tr("No people in these photos"), crate::i18n::tr("Choose All Photos in the sidebar to see everyone").to_string())
    } else if hidden == 1 {
        (crate::i18n::tr("No people in these photos"), crate::i18n::tr("1 face is hidden by the current filters").to_string())
    } else {
        (crate::i18n::tr("No people in these photos"), crate::i18n::tr_format!("{n} faces are hidden by the current filters", n = hidden))
    };
    let reserve = if chips.is_empty() { 0.0 } else { 44.0 };
    let avail = ui.available_rect_before_wrap();
    let (rect, _) = ui.allocate_exact_size(vec2(avail.width(), (avail.height() - reserve).max(120.0)), Sense::hover());
    ui.painter().text(rect.center() - vec2(0.0, 12.0), Align2::CENTER_CENTER, title, Tokens::role(ui, TypeRole::Heading), t.text_label);
    ui.painter().text(rect.center() + vec2(0.0, 14.0), Align2::CENTER_CENTER, body, Tokens::role(ui, TypeRole::Body), t.text_dim);
    super::chips::show(app, ui, chips);
}

/// The Delete key (or the key labelled Backspace) in the People view rejects the selected faces, as the reject button on one
/// of them does: their names first, then their face boxes. It waits while a text field, a name box or a dialog has the
/// keyboard. The key is used up in the People view, selection or not.
pub(crate) fn handle_delete_key(app: &mut LightcraftApp, ctx: &egui::Context) -> bool {
    use egui::Key;
    if app.ui.view != crate::state::ViewMode::People || app.ui.dialog.is_some() || app.ui.name_edit.is_some() || app.ui.card_name.is_some() {
        return false;
    }
    if ctx.egui_wants_keyboard_input()
        || !ctx.input(|i| i.modifiers == egui::Modifiers::NONE && (i.key_pressed(Key::Delete) || i.key_pressed(Key::Backspace)))
    {
        return false;
    }
    let _ = match app.ui.person_page.clone() {
        Some(person) => super::person::reject_selected(app, ctx, &person),
        None => super::unnamed::reject_selected(app, ctx),
    };
    // with nothing selected the key does nothing here: it must not reach the photo delete behind the view
    true
}

/// Esc with no name box open (on a tile or a card) drops the selected unnamed faces (with a box open, Esc only closes the box).
fn clear_selection_on_escape(app: &mut LightcraftApp, ctx: &egui::Context) {
    // (the framework takes an Escape out of the input and only says that it did)
    let escape = ctx.input(|i| i.key_pressed(egui::Key::Escape)) || craft::ui::runtime::keys::escape_mods(ctx).is_some();
    if app.ui.name_edit.is_none() && app.ui.card_name.is_none() && app.ui.dialog.is_none() && escape {
        super::face_tile::clear_selection(app);
    }
}

/// The badge on a person's picture: the full number of photos (the app has no digit-grouping helper, so counts elsewhere are plain too).
fn badge_count(count: usize) -> String {
    count.to_string()
}

/// "6110 photos": a person's count, for what assistive tools announce on their card and on their page's header.
pub(super) fn photo_count_text(count: usize) -> String {
    crate::i18n::tr_format!("{n} photo{}", if count == 1 { "" } else { "s" }, n = count)
}

/// A number on a card's picture `face`, at the bottom right.
pub(super) fn count_pill(ui: &egui::Ui, face: Rect, count: usize) {
    let (t, p) = (Tokens::get(ui.ctx()), ui.painter());
    let g = p.layout_no_wrap(badge_count(count), Tokens::role(ui, TypeRole::Caption), t.photo_mark);
    let pill = Rect::from_min_size(
        pos2((face.right() - g.size().x - 14.0).max(face.left() + 2.0), face.bottom() - g.size().y - 11.0),
        g.size() + vec2(10.0, 6.0),
    );
    p.rect_filled(pill, 4.0, t.shade(175));
    p.galley(pill.min + vec2(5.0, 3.0), g, t.photo_mark);
}

fn card(app: &mut LightcraftApp, ui: &mut egui::Ui, person: &Person, r: Rect, edge: f32, ppp: f32, selected: bool) {
    let t = Tokens::get(ui.ctx());
    let face = Rect::from_min_size(r.min, vec2(edge, edge));
    let name_rect = Rect::from_min_max(pos2(r.left(), face.bottom()), r.max);
    let resp = super::detail::host::target(
        ui,
        ("person-card", &person.name),
        face,
        super::detail::host::Target::new(format!("{}, {}", person.name, photo_count_text(person.count)))
            .tooltip(crate::i18n::tr_format!("{} — show their photos", person.name)),
    );
    // the name under the picture: a click edits it in place
    let shown = fit(ui.painter(), &person.name, Tokens::role(ui, TypeRole::BodyStrong), edge);
    let name_resp = super::detail::host::target(
        ui,
        ("person-card-name", &person.name),
        name_rect,
        super::detail::host::Target::new(format!("{}, {}", person.name, crate::i18n::tr("Rename"))).tooltip(full_name_tip(
            &person.name,
            &shown,
            crate::i18n::tr("Rename"),
        )),
    );
    if super::detail::host::live(ui) {
        crate::widgets::register_response(format!("person:{}", person.name), face, &resp);
        crate::widgets::register_response(format!("personName:{}", person.name), name_rect, &name_resp);
    }
    let view = app.session.face_view(person.photo, person.face);
    let p = ui.painter();
    p.rect_filled(face, 3.0, t.canvas);
    if let Some(job) = app.session.face_job(person.photo, view, (edge * ppp).ceil() as usize)
        && let Some(tex) = app.renderer.variant(job)
    {
        p.image(tex.id(), super::layout_overlay::fit(face, tex.size), Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
    }
    // how many photos they are in, on the picture
    count_pill(ui, face, person.count);
    if selected {
        super::grid::selection_ring(p, &t, face, lightcraft_engine::SelectionState::Active);
    } else if resp.hovered() {
        p.rect_stroke(face, 3.0, Stroke::new(1.0, t.text_dim), StrokeKind::Outside);
    }
    // a long name must not run past the card
    p.text(pos2(r.left() + 2.0, face.bottom() + 14.0), Align2::LEFT_CENTER, &shown, Tokens::role(ui, TypeRole::BodyStrong), t.text);
    let who = NamedPerson::from(person).who();
    let (mut rename, mut editing) = (false, app.ui.card_name.as_ref().is_some_and(|e| *e.person.who() == who));
    for r in [&resp, &name_resp] {
        super::detail::host::context_menu(ui, r, crate::i18n::tr("Person"), |ui| {
            let row = craft::ui::menu::MenuItem::new(crate::i18n::tr("Rename Person…")).id_salt("personMenu:rename").show(ui);
            if super::detail::host::live(ui) {
                crate::widgets::register_response("personMenu:rename", row.response.rect, &row.response);
                rename |= row.ran;
            }
        });
    }
    if rename {
        open_rename(app, &person.into());
    }
    if name_resp.clicked() && !editing {
        // one name box at a time: a box open on an unnamed tile closes
        app.ui.name_edit = None;
        let input = crate::name_box::NameBoxState::open(person.name.clone(), ui.ctx().cumulative_pass_nr());
        app.ui.card_name = Some(crate::state::CardNameEdit { person: who.clone().into(), input });
        editing = true;
    }
    if editing {
        name_box(app, ui, person, pos2(r.left(), name_rect.bottom() + 2.0));
    }
    if resp.clicked() {
        let _ = app.run("view.person", with_person(json!({}), &who, "personId", "name"));
    }
}

/// The name box under a card being renamed. It offers the people's names only: a card has no face to rank them by.
fn name_box(app: &mut LightcraftApp, ui: &egui::Ui, person: &Person, at: egui::Pos2) {
    let people = app.caches.person_names(&app.session.catalog);
    let Some(edit) = app.ui.card_name.as_mut() else { return };
    let spec = crate::name_box::NameBox {
        id: "cardName",
        candidates: &[],
        people: &people,
        current: Some(&person.name),
        rejected: &[],
        setup: super::faces::Setup::Running,
    };
    use crate::name_box::Outcome;
    match crate::name_box::show(ui.ctx(), at, &mut edit.input, &spec) {
        Outcome::Open => {}
        Outcome::Save(name) => {
            app.ui.card_name = None;
            rename_to(app, ui.ctx(), person, &name);
        }
        Outcome::Move { save, .. } => {
            app.ui.card_name = None;
            if let Some(name) = save {
                rename_to(app, ui.ctx(), person, &name);
            }
        }
        Outcome::Cancel | Outcome::Untouched | Outcome::Setup => app.ui.card_name = None,
    }
}

/// A name typed for a person: a new name renames every face; another person's asks before combining. An empty name or
/// the name the card shows changes nothing.
fn rename_to(app: &mut LightcraftApp, ctx: &egui::Context, person: &Person, to: &str) {
    let to = to.trim();
    if to.is_empty() || to == person.name {
        return;
    }
    let cat = &app.session.catalog;
    let into = cat.person_named(to).filter(|id| Some(*id) != person.id && crate::dialogs::person_photos(cat, *id) > 0);
    let who = NamedPerson::from(person).who();
    if into.is_some() {
        app.ui.dialog = Some(crate::state::Dialog::CombinePeople { person: person.id, from: person.name.clone(), into, to: to.to_string() });
    } else if let Err(error) = app.run("faces.renamePerson", with_person(json!({"to": to}), &who, "fromId", "from")) {
        app.toast_error(ctx, error);
    }
}

/// The Rename Person dialog, prefilled with the name the card shows.
pub(crate) fn open_rename(app: &mut LightcraftApp, person: &NamedPerson) {
    let name = &person.name;
    app.ui.dialog = Some(crate::state::Dialog::RenamePerson { person: person.id, from: name.clone(), to: name.clone(), merge: false });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_badge_shows_the_full_count_not_a_capped_one() {
        assert_eq!((badge_count(6110), badge_count(1), badge_count(999_999)), ("6110".to_string(), "1".to_string(), "999999".to_string()));
        assert_eq!(photo_count_text(6110), "6110 photos");
        assert_eq!(photo_count_text(1), "1 photo");
    }

    #[test]
    fn a_shortened_name_gets_the_whole_name_in_its_tooltip() {
        assert_eq!(full_name_tip("Ann", "Ann", "Rename"), "Rename");
        assert_eq!(
            full_name_tip("Ann-Marie Longname", "Ann-M…", "Rename"),
            "Ann-Marie Longname
Rename"
        );
    }

    #[test]
    fn faces_follow_the_thumbnail_slider_within_their_own_limits() {
        assert_eq!((card_edge(90.0), card_edge(480.0)), (84.0, 260.0));
        assert_eq!((tile_edge(90.0), tile_edge(480.0)), (56.0, 180.0));
        // between, growing with the slider; beyond its ends, held at the limits; nonsense, a middle size
        assert!(card_edge(220.0) > card_edge(150.0) && tile_edge(300.0) > tile_edge(220.0));
        assert_eq!((card_edge(-5.0), card_edge(10_000.0)), (84.0, 260.0));
        assert!(card_edge(f32::NAN) > 84.0 && card_edge(f32::NAN) < 260.0);
        // there is always at least one column, whatever the width
        assert_eq!((columns(0.0, 260.0), columns(-50.0, 260.0), columns(f32::NAN, 100.0)), (1, 1, 1));
        assert!(columns(1400.0, 84.0) > columns(1400.0, 260.0));
    }
}
