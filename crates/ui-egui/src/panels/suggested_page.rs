//! The page of a suggested person: all the faces gathered in one card of the People view, the most typical first. A name typed here
//! names every face it shows; the cross on a face takes that face out for good (`faces.takeOut`), and it goes back to the Unnamed
//! faces.
//!
//! The page holds the faces the card had when it was opened, in that order. A face named, taken out or no longer in the photos the
//! People view shows is left out, and is back in its place after an undo. Faces gathered later come with the next opening, so a
//! name never goes to a face that was not on the page, and a group that falls below the size of a card keeps its page.
//!
//! Widget ids: `suggestedPage:back`, `suggestedPage:name`, `suggested-face:{photo}:{index}` a face's picture,
//! `suggested-face-hide:{photo}:{index}` its cross; the open name box is the one of the face tiles.

use std::collections::HashSet;

use craft::theme::TypeRole;
use craft::ui::buttons::Button;
use craft::ui::contract::{Props as _, Show as _};
use craft::ui::primitives::IconSpec;
use egui::{Rect, RichText, Sense, pos2, vec2};
use lightcraft_catalog::PhotoId;
use lightcraft_meta::RegionKind;
use serde_json::{Value, json};

use super::detail::host;
use super::face_tile::{self, Entry, FaceKey, FaceTile, Gallery, Listing};
use super::people::{PAD, TILE_GAP, columns, tile_edge};
use super::unnamed::StackFace;
use crate::LightcraftApp;
use crate::theme::Tokens;
use crate::widgets::{register, register_response};

/// The page that is open.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Page {
    /// The faces of the card when it was opened, the most typical first.
    faces: Vec<StackFace>,
    /// Those of them the page shows, each with the index its region has now.
    shown: Vec<StackFace>,
    /// The catalog's revision and the generation of the visible photos `shown` is of.
    at: Option<(u64, u64)>,
    /// It was drawn since it was opened (else it starts at the top).
    drawn: bool,
    /// The face whose cross gets the keyboard focus, the one that had it being gone.
    focus: Option<FaceKey>,
}

impl Page {
    fn entries(&self) -> Vec<Entry> {
        self.shown.iter().map(|f| Entry { key: (f.photo, f.index), suggestion: None, members: Vec::new() }).collect()
    }
}

/// `view.suggestedPerson {photo, index}`: open the page of the card that holds the face.
pub(crate) fn open(app: &mut LightcraftApp, p: &Value) -> Result<Value, String> {
    const C: &str = "view.suggestedPerson";
    let index = p.get("index").and_then(Value::as_u64).and_then(|i| usize::try_from(i).ok());
    let (Some(photo), Some(index)) = (p.get("photo").and_then(Value::as_u64), index) else {
        return Err(format!("{C}: needs the `photo` and `index` of a face of the suggested person"));
    };
    // (the filter that opening a photo from the People view set goes first: it narrows whom the view suggests)
    super::people::come_back(app);
    let holds = |cards: &super::suggested::Suggested| cards.list.faces.iter().find(|c| c.keys().contains(&(photo, index))).map(|c| c.stack.clone());
    let mut found = holds(&app.caches.suggested.now);
    if found.is_none() {
        // (the People view was not on the screen yet)
        let v = app.session.execute("faces.suggestedPeople", &json!({"scope": "view", "wait": false})).map_err(|e| e.to_string())?;
        found = holds(&super::suggested::parse(&v));
    }
    let faces = found.ok_or_else(|| format!("{C}: no suggested person holds that face (see `faces.suggestedPeople`)"))?;
    let count = faces.len();
    close(app);
    if let Some(name) = app.ui.person_page.take() {
        app.ui.last_person = Some(name);
    }
    app.ui.person_from = None;
    app.ui.view = crate::state::ViewMode::People;
    app.ui.card_name = None;
    app.ui.name_edit = None;
    app.ui.suggested_page = Some(Page { faces, ..Page::default() });
    Ok(json!({"faces": count}))
}

/// Leave the page, if one is open. Whether one was.
pub(crate) fn close(app: &mut LightcraftApp) -> bool {
    if app.ui.suggested_page.take().is_none() {
        return false;
    }
    app.ui.name_edit = None;
    if app.ui.face_gallery == Some(Gallery::Suggested) {
        face_tile::clear_selection(app);
    }
    true
}

/// Work out which faces the page shows, when the catalog or the photos of the view changed.
fn refresh(app: &mut LightcraftApp) {
    let at = (app.session.catalog.revision, app.session.visible_shared().0);
    if app.ui.suggested_page.as_ref().is_none_or(|p| p.at == Some(at)) {
        return;
    }
    let inside: HashSet<u64> = app.session.people_view_photos().into_iter().map(|p| p.0).collect();
    let catalog = &app.session.catalog;
    let Some(page) = app.ui.suggested_page.as_mut() else { return };
    let now = |f: &StackFace| {
        let regions = &catalog.photo(PhotoId(f.photo)).filter(|_| inside.contains(&f.photo))?.meta.regions;
        let is_it = |i: &usize| regions.get(*i).is_some_and(|r| r.kind == RegionKind::Face && r.rect == f.rect);
        // (a box removed before it moves its index)
        let index = Some(f.index).filter(is_it).or_else(|| (0..regions.len()).find(is_it))?;
        regions.get(index).is_some_and(|r| r.person.is_none() && !r.taken_out).then(|| StackFace { index, ..f.clone() })
    };
    page.shown = page.faces.iter().filter_map(now).collect();
    page.at = Some(at);
    let present = page.shown.iter().map(|f| (f.photo, f.index)).collect();
    face_tile::retain_present(app, &Gallery::Suggested, &present);
}

/// Draw the page that is open. False when there is none, or no more: its last face was named or taken out.
pub(crate) fn show(app: &mut LightcraftApp, ui: &mut egui::Ui) -> bool {
    refresh(app);
    let Some(page) = &app.ui.suggested_page else { return false };
    let (faces, entries, first_time) = (page.shown.clone(), page.entries(), !page.drawn);
    if faces.is_empty() {
        close(app);
        return false;
    }
    header(app, ui, &entries);
    let ppp = ui.ctx().pixels_per_point();
    let edge = tile_edge(app.ui.thumb_size);
    let row_h = edge + TILE_GAP;
    let mut area = egui::ScrollArea::vertical().id_salt("suggested-page").auto_shrink(false);
    if first_time {
        area = area.vertical_scroll_offset(0.0);
    }
    area.show_viewport(ui, |ui, viewport| {
        let width = ui.available_width();
        let cols = columns(width, edge);
        let rows = faces.len().div_ceil(cols);
        let (area, _) = ui.allocate_exact_size(vec2(width, 2.0 * PAD + rows as f32 * row_h), Sense::hover());
        let rect = |i: usize| {
            let at = vec2(PAD + (i % cols) as f32 * row_h, PAD + (i / cols) as f32 * row_h);
            Rect::from_min_size(area.min + at, vec2(edge, edge))
        };
        // (Tab reaches the rows beside those on the screen, and brings them there)
        let first = (((viewport.top() - PAD) / row_h).floor().max(0.0) as usize).saturating_sub(1);
        let end = ((((viewport.bottom() - PAD) / row_h).ceil().max(0.0) as usize) + 1).min(rows);
        let focus = app.ui.suggested_page.as_ref().and_then(|p| p.focus);
        if let Some(i) = focus.and_then(|key| entries.iter().position(|e| e.key == key)) {
            ui.scroll_to_rect(rect(i), None);
        }
        let on_screen = first * cols..(end * cols).min(faces.len());
        app.renderer.want_variants(on_screen.len());
        for i in on_screen {
            if let Some(face) = faces.get(i) {
                tile(app, ui, face, rect(i), &entries, i, ppp);
            }
        }
    });
    if host::live(ui)
        && let Some(page) = app.ui.suggested_page.as_mut()
    {
        page.drawn = true;
    }
    true
}

/// The way back, what the page is, the name to give, and what can be done here.
fn header(app: &mut LightcraftApp, ui: &mut egui::Ui, entries: &[Entry]) {
    let tr = crate::i18n::tr;
    let t = Tokens::get(ui.ctx());
    let gap = craft::ui::runtime::env::Env::of(ui).tokens.space.gap;
    let mut name_at = None;
    ui.add_space(gap.item);
    ui.horizontal(|ui| {
        ui.add_space(PAD - 4.0);
        let back = Button::new(tr("People"))
            .id_salt("suggestedPage:back")
            .variant(craft::theme::Variant::GHOST)
            .icon(IconSpec::glyph(&host::IconGlyph(crate::icons::Icon::ChevronLeft)))
            .show(ui);
        // Measurement must not publish automation targets or dispatch page actions.
        let live = host::live(ui);
        if live {
            register_response("suggestedPage:back", back.response.rect, &back.response);
            if back.clicked() {
                let _ = app.run("view.people", json!({}));
            }
        }
        ui.label(RichText::new(tr("Suggested person")).font(Tokens::role(ui, TypeRole::Heading)).color(t.text));
        let name = Button::new(tr("Name all faces…")).id_salt("suggestedPage:name").tooltip(tr("Give every face on this page one name")).show(ui);
        if live {
            register_response("suggestedPage:name", name.response.rect, &name.response);
            name_at = Some((name.response.rect, name.clicked()));
        }
        let count = ui.label(
            RichText::new(crate::i18n::tr_format!("{n} face{}", if entries.len() == 1 { "" } else { "s" }, n = entries.len())).color(t.text_dim),
        );
        if live {
            // (a face taken out or named elsewhere is heard)
            crate::widgets::announce_live(&count);
            register(ui, "suggestedPage:count", count.rect);
        }
    });
    ui.horizontal(|ui| {
        ui.add_space(PAD);
        let hint = tr("These faces seem to be one person nobody has named. Use × on a face that is someone else: it goes back to the Unnamed faces and is not gathered again.");
        ui.add(egui::Label::new(RichText::new(hint).font(Tokens::role(ui, TypeRole::Body)).color(t.text_dim)).truncate());
    });
    ui.add_space(gap.item);
    // one entry that holds every face shown: whatever is selected, the name is for all of them
    let (Some((at, clicked)), Some(first)) = (name_at, entries.first()) else { return };
    let all = [Entry { key: first.key, suggestion: None, members: entries.iter().map(|e| e.key).collect() }];
    if clicked && app.ui.name_edit.is_none() {
        let [entry] = &all;
        face_tile::open(app, ui.ctx(), entry);
    }
    let under = at.with_max_y(at.bottom() + face_tile::STRIP_H);
    face_tile::name_box_for(app, ui.ctx(), under, &Listing { gallery: &Gallery::Unnamed, order: &all, at: 0 });
}

/// Face `i` of the page, in `r`: its picture, and on it the cross that takes it out.
fn tile(app: &mut LightcraftApp, ui: &mut egui::Ui, face: &StackFace, r: Rect, entries: &[Entry], i: usize, ppp: f32) {
    let key = (face.photo, face.index);
    let selected = face_tile::is_selected(app, &Gallery::Suggested, key);
    let (nth, of) = (i + 1, entries.len());
    let picture = host::target(
        ui,
        ("suggested-face", key),
        r,
        host::Target::new(crate::i18n::tr_format!("Face {i} of {n}", i = nth, n = of)).selected(selected).list_item(),
    );
    // (after the picture, so that it wins where they overlap)
    let many = if selected { face_tile::selection(app, &Gallery::Suggested).len() } else { 1 };
    let (says, tip) = if many > 1 {
        let text = crate::i18n::tr_format!("Take the {n} selected faces out: they are not this person", n = many);
        (text.clone(), text)
    } else {
        (
            crate::i18n::tr_format!("Take out face {i} of {n}", i = nth, n = of),
            crate::i18n::tr("Take this face out: it is not this person").to_string(),
        )
    };
    let at = Rect::from_min_size(pos2(r.right() - 24.0, r.top() + 4.0), vec2(20.0, 20.0));
    let cross = host::target(ui, ("suggested-face-hide", key), at, host::Target::new(says).tooltip(tip));
    let tile = FaceTile { key, view: face.view, suggestion: None, named: false, prefix: "suggested", hover: None, count: 0, open: false };
    face_tile::paint_picture(app, ui, &tile, r, ppp);
    let near = picture.hovered() || cross.hovered();
    face_tile::paint_selection(ui, r, selected, near);
    if near || picture.has_focus() || cross.has_focus() {
        face_tile::paint_cross(ui, at);
    }
    if !host::live(ui) {
        return;
    }
    register_response(format!("suggested-face:{}:{}", face.photo, face.index), r, &picture);
    register_response(format!("suggested-face-hide:{}:{}", face.photo, face.index), at, &cross);
    if let Some(page) = app.ui.suggested_page.as_mut().filter(|p| p.focus == Some(key)) {
        page.focus = None;
        cross.request_focus();
    }
    if cross.clicked() {
        let had_focus = cross.has_focus();
        take_out(app, ui.ctx(), entries, key, had_focus);
    } else if picture.double_clicked() {
        super::people::leave_for_photos(app, None, false);
        let _ = app.run("library.select", json!({"ids": [face.photo], "active": face.photo}));
        let _ = app.run("view.detail", json!({}));
        // Escape comes back to the page
        app.ui.person_from = Some((None, face.photo));
    } else if picture.clicked() {
        face_tile::click(app, &Gallery::Suggested, entries, i, ui.input(|i| i.modifiers.shift));
    }
}

/// Take `face` out, or the whole selection when it is selected. With `keyboard` the focus goes on to the next face that stays.
fn take_out(app: &mut LightcraftApp, ctx: &egui::Context, entries: &[Entry], face: FaceKey, keyboard: bool) {
    let out = face_tile::apply_to(&face_tile::selection(app, &Gallery::Suggested), entries, face);
    let list: Vec<Value> = out.iter().map(|(photo, index)| json!({"photo": photo, "index": index})).collect();
    if let Err(error) = app.run("faces.takeOut", json!({"faces": list})) {
        app.toast_error(ctx, error);
        return;
    }
    app.ui.name_edit = None;
    app.ui.unnamed_anchor = None;
    if keyboard && let Some(page) = app.ui.suggested_page.as_mut() {
        let at = entries.iter().position(|e| e.key == face).unwrap_or(0);
        let (before, after) = entries.split_at(at);
        page.focus = after.iter().chain(before.iter().rev()).map(|e| e.key).find(|k| !out.contains(k));
    }
}

/// The Delete key on the page: take the selected faces out. Whether any was selected.
pub(crate) fn take_selected_out(app: &mut LightcraftApp, ctx: &egui::Context) -> bool {
    refresh(app);
    let entries = app.ui.suggested_page.as_ref().map(Page::entries).unwrap_or_default();
    let Some(e) = entries.iter().find(|e| face_tile::is_selected(app, &Gallery::Suggested, e.key)) else { return false };
    take_out(app, ctx, &entries, e.key, false);
    true
}
