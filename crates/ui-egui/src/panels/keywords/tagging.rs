//! Tag Photos by Clicking: a click on a photo in the grid gives it a keyword, or takes it away. Here are its box in the
//! panel and how it starts; `tagging/bar.rs` has the bar over the grid and the hint at the pointer, `tagging/photo.rs` the
//! photos in the grid and the click.
//!
//! The keyword is [`lightcraft_engine::Session::tagging`], `None` while tagging is off. Whether tagging waits is never
//! kept: it is on, and the grid is not on show ([`clicking`]).

mod bar;
mod photo;

pub(in crate::panels) use bar::{bar, pointer_hint};
pub(in crate::panels) use photo::Target;

use craft::ui::buttons::Button;
use craft::ui::contract::{Bind, Props as _, Show as _};
use craft::ui::display::Shade;
use craft::ui::primitives::IconSpec;
use craft::ui::runtime::focus::{FocusTarget, focused_rec, request, stops_in};
use craft::ui::style::TypeRole;
use craft::ui::text::TextField;
use egui::{Rect, RichText, Stroke, pos2, vec2};
use lightcraft_catalog::Catalog;
use lightcraft_catalog::keywords::{SEP, SeveralKeywords, Typed, same};
use serde_json::{Value, json};

use super::offers::{OfferList, Offers, several, typed_levels};
use super::{boxes, note};
use crate::LightcraftApp;
use crate::icons::{Icon, paint};
use crate::panels::scroll_focus::{focus_by_keys, reveal_requested};
use crate::state::{FOCUS_KEYWORDS_PASSES, RightPanel};
use crate::theme::Tokens;
use crate::widgets::{measuring, text_button_named};

const FIELD: &str = "field:keywordPainter";
/// An icon beside a line of text.
const ICON: f32 = 16.0;

/// The keyword a click on a photo in the grid gives or takes away. `None` while tagging is off, and while it waits: with
/// a photo large, in People or on the Map, in full screen and in a slideshow. Lights Out doesn't count as leaving the grid.
pub(crate) fn clicking(app: &LightcraftApp) -> Option<&str> {
    app.session.tagging().filter(|_| app.ui.view.is_grid() && !app.ui.fullscreen)
}

/// Starts tagging with the keyword of the whole path `keyword`, in the grid.
pub(crate) fn start(app: &mut LightcraftApp, keyword: &str) {
    let keyword = app.session.catalog.keyword_path(keyword).unwrap_or_else(|| keyword.to_owned());
    if app.session.tagging() != Some(keyword.as_str()) {
        app.session.set_tagging(Some(keyword));
    }
    if app.ui.fullscreen {
        crate::panels::slideshow::end(app);
    }
    app.ui.view = app.ui.grid();
    keep_in_field(app);
}

/// The field holds the keyword being given, also when tagging was started from elsewhere or the keyword was renamed.
fn keep_in_field(app: &mut LightcraftApp) {
    if let Some(k) = app.session.tagging()
        && app.ui.keyword_painter_text != k
    {
        app.ui.keyword_painter_text = k.to_owned();
    }
    if let Some(k) = app.session.tagging()
        && app.ui.keyword_painter_started != k
    {
        app.ui.keyword_painter_started = k.to_owned();
    }
}

/// Why the text of the field names no keyword to start with.
enum Refused {
    Empty,
    /// More than one keyword: a comma that is in no name the library has.
    Comma,
    Several(SeveralKeywords),
}

/// The one keyword `text` names, by the rule of every field a keyword is typed in ([`Catalog::resolve_typed`]). `started`
/// is the path tagging last started with: read as it is, so Start after Stop goes on with that very keyword.
fn typed_keyword(catalog: &Catalog, text: &str, started: &str) -> Result<String, Refused> {
    let text = text.trim();
    if !text.is_empty() && text == started {
        return Ok(text.to_owned());
    }
    match catalog.resolve_typed(&typed_levels(catalog, text).unwrap_or_else(|| text.to_owned())) {
        Typed::New(k) if k.is_empty() => Err(Refused::Empty),
        Typed::New(k) if new_comma(catalog, &k) => Err(Refused::Comma),
        typed => typed.one().map_err(Refused::Several),
    }
}

/// Whether the library has the keyword of the whole path `keyword`.
fn known(catalog: &Catalog, keyword: &str) -> bool {
    matches!(catalog.resolve_typed(keyword), Typed::Known(k) if same(&k, keyword))
}

/// Whether the keyword `path` would bring a name with a comma into the library, which means that several were typed. The
/// name of a keyword it goes inside can have one.
fn new_comma(catalog: &Catalog, path: &str) -> bool {
    let levels: Vec<&str> = path.split(SEP).collect();
    let made = |i: usize| levels.get(..=i).is_some_and(|l| !known(catalog, &l.join("|")));
    levels.iter().enumerate().any(|(i, level)| level.contains(',') && made(i))
}

/// Starts tagging with the keyword in the box's field. When it names none, says why, opens the box and puts the cursor in
/// the field, which lists the keywords several of which have the name.
pub(crate) fn start_typed(app: &mut LightcraftApp, ctx: &egui::Context) -> Result<Value, String> {
    let refused = match typed_keyword(&app.session.catalog, &app.ui.keyword_painter_text, &app.ui.keyword_painter_started) {
        Ok(k) => return app.run("tool.keywordPainter", json!({"keyword": k})),
        Err(refused) => refused,
    };
    // the full-screen preview covers the panel
    if app.ui.fullscreen {
        crate::panels::slideshow::end(app);
    }
    app.ui.right = RightPanel::Keywords;
    boxes::open_box(&mut app.ui, boxes::TAGGING);
    put_cursor(ctx);
    match refused {
        Refused::Empty => Ok(json!({"keyword": null})),
        Refused::Comma => {
            let said = crate::i18n::tr("One keyword at a time").to_owned();
            app.toast_error(ctx, said.clone());
            Err(said)
        }
        Refused::Several(e) => {
            app.toast(ctx, crate::i18n::tr_format!("Several keywords are called “{name}”: pick one from the list", name = e.name));
            Err(several(&e))
        }
    }
}

/// `keyword` as people read it: its whole path in quotes, and that it is new when the library lacks it.
fn quoted(catalog: &Catalog, keyword: &str) -> String {
    let path = keyword.replace('|', " › ");
    if known(catalog, keyword) { format!("“{path}”") } else { crate::i18n::tr_format!("“{path}” (new keyword)", path = path) }
}

/// Tag Photos by Clicking, which needs no selected photo.
pub(super) fn show(app: &mut LightcraftApp, ui: &mut egui::Ui) {
    let ctx = ui.ctx().clone();
    let ((), stops) = stops_in(&ctx, || {
        boxes::fold_box(app, ui, boxes::TAGGING, "Tag Photos by Clicking", |app, ui| match app.session.tagging().map(str::to_owned) {
            Some(keyword) => while_on(app, ui, &keyword),
            None => while_off(app, ui),
        });
    });
    if !measuring(ui) {
        note_keyboard(&ctx, stops.focused);
    }
}

/// The box while tagging is off: what it does, the field and Start.
fn while_off(app: &mut LightcraftApp, ui: &mut egui::Ui) {
    let gap = craft::ui::runtime::env::Env::of(ui).tokens.space.gap;
    let explained =
        crate::i18n::tr("Choose a keyword and press Start. Then every photo you click gets it, and a photo that already has it loses it.");
    note(ui, explained.to_owned(), TypeRole::Body, Shade::Muted);
    ui.add_space(gap.item);
    let glyph = crate::panels::detail::host::IconGlyph(Icon::Brush);
    let button = || Button::new(crate::i18n::tr("Start").to_owned()).id(start_id()).icon(IconSpec::glyph(&glyph));
    let start_w = button().measure_in(ui, craft::behavior::Proposal::Ideal).x.ceil();
    let (_, row) = ui.allocate_space(vec2(ui.available_width(), 24.0));
    if measuring(ui) {
        return;
    }
    let at = row.right() - start_w;
    let picked = keyword_field(app, ui, Rect::from_min_max(row.min, pos2(at - gap.item, row.bottom())), row);
    let shown = button().show_at(ui, Rect::from_min_max(pos2(at, row.top()), row.max));
    crate::widgets::register_response("button:keywordPaint", shown.response.rect, &shown.response);
    let asked = ui.data_mut(|d| d.remove_temp::<u64>(stopped_key())).is_some_and(|at| recent(ui.ctx(), at));
    if asked {
        request(ui.ctx(), FocusTarget::Id(start_id()));
        reveal_requested(ui.ctx(), start_id());
    }
    match picked {
        Some(Picked::Keyword(k)) => {
            let _ = app.run("tool.keywordPainter", json!({"keyword": k}));
        }
        Some(Picked::Typed) => {
            let _ = start_typed(app, ui.ctx());
        }
        None if shown.clicked() && super::mouse::once(&shown.response) => {
            let _ = start_typed(app, ui.ctx());
        }
        None => return,
    }
    // (Stop comes where Start was: held down, the key would stop what it started)
    crate::shortcuts::use_up_held_keys(ui.ctx());
    if app.session.tagging().is_some()
        && let Some(rec) = focused_rec(ui.ctx())
    {
        // the box's controls go: the keys are for the photos now
        ui.memory_mut(|m| m.surrender_focus(rec.stop.root));
    }
}

/// The box while tagging is on: an amber card with the keyword and Stop.
fn while_on(app: &mut LightcraftApp, ui: &mut egui::Ui, keyword: &str) {
    let t = Tokens::get(ui.ctx());
    let gap = craft::ui::runtime::env::Env::of(ui).tokens.space.gap;
    let body = Tokens::role(ui, TypeRole::Body);
    let said = crate::i18n::tr_format!(
        "Tagging with {keyword}. Click photos in the grid. Your selection stays as it is.",
        keyword = quoted(&app.session.catalog, keyword)
    );
    let in_grid = clicking(app).is_some();
    let line = |text: String| egui::Label::new(RichText::new(text).color(t.tagging_text).font(body.clone()));
    let card = egui::Frame::NONE.fill(t.tagging).stroke(Stroke::new(1.0, t.tagging_border)).corner_radius(4.0).inner_margin(8.0);
    card.show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.spacing_mut().item_spacing = vec2(gap.item, gap.item);
        ui.horizontal_top(|ui| {
            let (icon, _) = ui.allocate_exact_size(vec2(ICON, ICON), egui::Sense::hover());
            paint(ui.painter(), icon, Icon::Brush, t.tagging_text);
            ui.add(line(said).wrap());
        });
        ui.horizontal(|ui| {
            stop_button(app, ui, "keywordPaint");
            if in_grid {
                ui.add(line(crate::i18n::tr("or press Esc").to_owned()));
            }
        });
    });
}

/// The Stop button of the box and of the bar.
fn stop_button(app: &mut LightcraftApp, ui: &mut egui::Ui, id: &str) {
    let stop = text_button_named(ui, id, "Stop", crate::i18n::tr("Stop tagging photos"), false);
    if stop.clicked() && super::mouse::once(&stop.response) {
        // (the focus goes to Start: held down, the key would start again)
        crate::shortcuts::use_up_held_keys(ui.ctx());
        let _ = app.run("tool.keywordPainter", json!({"keyword": null}));
    }
}

fn start_id() -> egui::Id {
    egui::Id::unique("keyword-tagging-start")
}

fn stopped_key() -> egui::Id {
    egui::Id::unique("keyword-tagging-stopped")
}

fn cursor_key() -> egui::Id {
    egui::Id::unique("keyword-tagging-cursor")
}

/// Asks for the cursor in the box's field, which is drawn in this pass or the next.
fn put_cursor(ctx: &egui::Context) {
    let pass = ctx.cumulative_pass_nr();
    ctx.data_mut(|d| d.insert_temp(cursor_key(), pass));
    ctx.request_repaint();
}

/// Whether something noted in the pass `at` still holds.
fn recent(ctx: &egui::Context, at: u64) -> bool {
    ctx.cumulative_pass_nr() <= at.saturating_add(FOCUS_KEYWORDS_PASSES)
}

/// What the field gave this frame.
enum Picked {
    /// One of the offers.
    Keyword(String),
    /// Return, for the text as typed.
    Typed,
}

/// The field, which offers the library's keywords as the Add keyword field does. Taking an offer starts tagging with it:
/// the New keyword row can mean a keyword the typed text alone would not. The offers are as wide as the whole `row`.
fn keyword_field(app: &mut LightcraftApp, ui: &mut egui::Ui, rect: Rect, row: Rect) -> Option<Picked> {
    let id = crate::text_field::id(FIELD);
    let key = id.with("offers");
    let typed = app.ui.keyword_painter_text.trim().to_owned();
    let mut list = OfferList::of(ui, key, &typed);
    let focused = focused_rec(ui.ctx()).is_some_and(|rec| rec.stop.id == id);
    let offers = list
        .open(ui, focused)
        .then(|| {
            let offers = app.caches.completions(&app.session.catalog, &[], &typed);
            // (one keyword at a time: a comma makes no new one)
            let several = offers.create.as_deref().is_some_and(|new| new_comma(&app.session.catalog, new));
            if several { std::sync::Arc::new(Offers { create: None, ..(*offers).clone() }) } else { offers }
        })
        .filter(|o| !o.keywords.is_empty() || o.create.is_some());
    let taken = list.keys(ui, offers.as_deref());
    let asked = ui.data_mut(|d| d.remove_temp::<u64>(cursor_key())).is_some_and(|at| recent(ui.ctx(), at));
    let text = &mut app.ui.keyword_painter_text;
    let (shown, record) = craft::ui::runtime::inspect::record(ui, id.with("inspect"), |ui| {
        TextField::new(crate::i18n::tr("Keyword"), Bind::bound(text))
            .id(id)
            .placeholder(crate::i18n::tr("Keyword"))
            .limit(None)
            .select_on_focus()
            .submits()
            .show_at(ui, rect)
    });
    crate::text_field::register_field(ui, FIELD, &shown.response, record.as_deref());
    if asked {
        request(ui.ctx(), FocusTarget::Id(id));
        ui.scroll_to_rect(rect, None);
    }
    let tip = crate::i18n::tr("Return starts tagging with this keyword. The first photo you click makes it.");
    let clicked = list.show(ui, key, row, offers.as_deref(), tip);
    if (shown.submitted || shown.escaped)
        && let Some(rec) = focused_rec(ui.ctx()).filter(|rec| rec.stop.id == id)
    {
        ui.memory_mut(|m| m.surrender_focus(rec.stop.root));
    }
    // (what isn't drawn can't be taken)
    match taken.filter(|_| !list.hidden).or(clicked) {
        Some(k) => Some(Picked::Keyword(k)),
        None => shown.submitted.then_some(Picked::Typed),
    }
}

/// The pass that last drew the box or the bar with the keyboard on one of its controls.
fn keyboard_key() -> egui::Id {
    egui::Id::unique("keyword-tagging-keyboard")
}

/// Notes whether the keyboard, not a click, put the focus on a control of the box or the bar just drawn.
fn note_keyboard(ctx: &egui::Context, focused: bool) {
    if focused && focus_by_keys(ctx) {
        let pass = ctx.cumulative_pass_nr();
        ctx.data_mut(|d| d.insert_temp(keyboard_key(), pass));
    }
}

/// What is read out about tagging.
#[derive(Clone, Default)]
struct Said {
    keyword: Option<String>,
    text: String,
    until: f64,
    /// Counts the announcements: each is a node of its own, or the same words twice would be read once.
    count: u64,
}

/// An announcement stays in the accessibility tree this many seconds.
const SAID_SECONDS: f64 = 4.0;

/// Once a frame, after the panels: reads out that tagging started or ended, whatever did it, and then gives the focus to
/// Start if the keyboard was in the box or the bar. Nothing shows: the bar does.
pub(crate) fn read_out(app: &mut LightcraftApp, ctx: &egui::Context) {
    keep_in_field(app);
    let key = egui::Id::unique("keyword-tagging-said");
    let now = app.tick_now();
    let mut said = ctx.data(|d| d.get_temp::<Said>(key)).unwrap_or_default();
    if said.keyword.as_deref() != app.session.tagging() {
        said.keyword = app.session.tagging().map(str::to_owned);
        said.text = match &said.keyword {
            Some(k) => bar::sentence(&quoted(&app.session.catalog, k)),
            None => crate::i18n::tr("Tagging stopped").to_owned(),
        };
        said.until = now + SAID_SECONDS;
        said.count = said.count.wrapping_add(1);
        if said.keyword.is_none() && ctx.data(|d| d.get_temp::<u64>(keyboard_key())).is_some_and(|at| recent(ctx, at)) {
            let pass = ctx.cumulative_pass_nr();
            ctx.data_mut(|d| d.insert_temp(stopped_key(), pass));
        }
        ctx.data_mut(|d| d.insert_temp(key, said.clone()));
        ctx.request_repaint();
    }
    if now >= said.until {
        return;
    }
    ctx.accesskit_node_builder(key.with(said.count), |node| {
        node.set_role(egui::accesskit::Role::Label);
        node.set_value(said.text);
        node.set_live(egui::accesskit::Live::Polite);
    });
    ctx.request_repaint_after(std::time::Duration::from_secs_f64(said.until - now));
}
