//! The nine places in the keyword set editor (`dialogs/keyword_set.rs`): a field each, which offers the library's
//! keywords as the Add keyword field does.

use craft::keymap::{Chord, Key};
use craft::ui::contract::{Bind, Props as _, Show as _};
use craft::ui::runtime::focus::{FocusTarget, focused_rec, request};
use craft::ui::runtime::keys::{capture, take_claimed};
use craft::ui::style::TypeRole;
use craft::ui::text::TextField;
use egui::{Align2, Rect, pos2, vec2};
use lightcraft_catalog::Catalog;
use lightcraft_catalog::keywords::{SeveralKeywords, clean, one_line, same};

use super::offers::{OfferList, typed_levels};
use super::set::PLACES;
use super::suggestions::own_name;
use crate::LightcraftApp;
use crate::theme::Tokens;
use crate::widgets::{measuring, register_response};

/// The width of a place: its number and its field.
const WIDTH: f32 = 400.0;
const FIELD_X: f32 = 26.0;
const HEIGHT: f32 = 24.0;
/// The focus ring of a field fits between two places.
const GAP: f32 = 6.0;
/// The number stands on a square this big, as in Your Keyword Set.
const NUMBER: f32 = 18.0;

/// The keywords in the editor's places, as they are typed.
pub(crate) struct Slots<'a> {
    pub slots: &'a mut Vec<String>,
    /// For each place the keyword it was given whole, by the edited set, an offer or Recently added. While its text is
    /// that one, it is that very keyword: it is not looked for by its name, as typed text is.
    pub given: &'a mut Vec<String>,
}

impl Slots<'_> {
    /// Shows the nine places. Whether Escape was pressed in one of them, other than to close its offers.
    pub(crate) fn show(&mut self, app: &mut LightcraftApp, ui: &mut egui::Ui) -> bool {
        self.slots.resize(PLACES, String::new());
        self.given.resize(PLACES, String::new());
        let real = !measuring(ui);
        let dismissed = real && take_claimed(ui.ctx(), escape_owner(), Chord::plain(Key::Escape));
        let all = self.slots.clone();
        let mut escaped = false;
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = GAP;
            for (i, held) in self.slots.iter_mut().zip(self.given.iter_mut()).enumerate() {
                let (_, row) = ui.allocate_space(vec2(WIDTH, HEIGHT));
                if real {
                    let others: Vec<String> = all.iter().enumerate().filter(|(at, k)| *at != i && !k.is_empty()).map(|(_, k)| k.clone()).collect();
                    escaped |= slot(app, ui, row, i.saturating_add(1), &others, held, dismissed);
                }
            }
        });
        escaped
    }

    /// Puts `fills` on their places. What is said about it, because the places are away from the focus.
    pub(crate) fn fill(&mut self, fills: &Fills) -> String {
        for (at, k) in fills {
            if let (Some(text), Some(given)) = (self.slots.get_mut(*at), self.given.get_mut(*at)) {
                text.clone_from(k);
                given.clone_from(k);
            }
        }
        let names: Vec<_> = fills.iter().map(|(_, k)| one_line(own_name(k))).collect();
        crate::i18n::tr_format!("Filled from Recently Added: {keywords}", keywords = names.join(", "))
    }
}

/// Keywords for empty places, each with the index of its place.
pub(crate) type Fills = Vec<(usize, String)>;

/// What Fill from Recently Added puts on the empty places: the keywords added last (`recent`), in their order, that are
/// on no place yet. Reading typed names can go through the whole library: a frame asks `Caches::set_fills`.
pub(crate) fn fills(catalog: &Catalog, slots: &[String], given: &[String], recent: &[String]) -> Fills {
    let empty: Vec<usize> = slots.iter().enumerate().filter(|(_, text)| clean(text).is_empty()).map(|(at, _)| at).collect();
    if empty.is_empty() || recent.is_empty() {
        return Vec::new();
    }
    let there: Vec<String> = slots.iter().zip(given).map(|(text, given)| meant(catalog, text, given).unwrap_or_else(|_| clean(text))).collect();
    let new = recent.iter().filter(|k| !there.iter().any(|t| same(t, k)));
    empty.into_iter().zip(new.cloned()).collect()
}

/// The keywords of the editor's places, each the one its text means. The error is the first name several keywords have.
pub(crate) fn typed_slots(catalog: &Catalog, slots: &[String], given: &[String]) -> Result<Vec<String>, SeveralKeywords> {
    slots.iter().enumerate().map(|(i, text)| meant(catalog, text, given.get(i).map_or("", String::as_str))).collect()
}

/// The keyword `text` means on a place that was given the keyword `given`: that one while it is unchanged, else by the
/// rule of every field a keyword is typed in ([`Catalog::resolve_typed`]).
fn meant(catalog: &Catalog, text: &str, given: &str) -> Result<String, SeveralKeywords> {
    if text == given {
        return Ok(text.to_owned());
    }
    catalog.resolve_typed(&typed_levels(catalog, text).unwrap_or_else(|| text.to_owned())).one()
}

fn number(ui: &egui::Ui, row: Rect, n: usize) {
    let t = Tokens::get(ui.ctx());
    let square = Rect::from_center_size(pos2(row.left() + NUMBER / 2.0, row.center().y), vec2(NUMBER, NUMBER));
    ui.painter().rect_filled(square, 3.0, t.pressed);
    ui.painter().text(square.center(), Align2::CENTER_CENTER, n, Tokens::role(ui, TypeRole::Caption), t.text);
}

/// Place `n` in `row`: its number and the field for its text and the keyword given to it (`held`). `others` are the
/// keywords on the other places, which it doesn't offer. Whether Escape was pressed in it.
fn slot(
    app: &mut LightcraftApp,
    ui: &mut egui::Ui,
    row: Rect,
    n: usize,
    others: &[String],
    held: (&mut String, &mut String),
    dismissed: bool,
) -> bool {
    let (text, given) = held;
    number(ui, row, n);
    let id = egui::Id::unique(("keyword-set-slot", n));
    let key = id.with("offers");
    let typed = text.trim().to_owned();
    let mut list = OfferList::of(ui, key, &typed);
    if dismissed && list.drawn.is_positive() {
        list.closed = true;
        // (the field keeps the cursor)
        request(ui.ctx(), FocusTarget::Id(id));
    }
    let focused = focused_rec(ui.ctx()).is_some_and(|rec| rec.stop.id == id);
    // (a place that holds a whole keyword has nothing to choose)
    let choosing = ui.is_enabled() && *text != *given;
    let offers = (choosing && list.open(ui, focused))
        .then(|| app.caches.completions(&app.session.catalog, others, &typed))
        .filter(|o| !o.keywords.is_empty() || o.create.is_some());
    let taken = list.keys(ui, offers.as_deref());
    let rect = Rect::from_min_max(pos2(row.left() + FIELD_X, row.top()), row.max);
    let mut field =
        TextField::new(crate::i18n::tr_format!("Place {n}", n = n), Bind::bound(text)).id(id).placeholder(crate::i18n::tr("Empty")).limit(None);
    if list.lit() {
        // Return takes the highlighted offer; without one it saves the set
        field = field.submits();
    }
    let shown = field.show_at(ui, rect);
    register_response(format!("field:keywordSetSlot:{n}"), shown.response.rect, &shown.response);
    let tip = crate::i18n::tr("Your library doesn't have this keyword. The first click on its place in the set makes it.");
    let clicked = list.show(ui, key, rect, offers.as_deref(), tip);
    if let Some(k) = taken.filter(|_| !list.hidden).or(clicked) {
        given.clone_from(&k);
        *text = k;
        request(ui.ctx(), FocusTarget::Id(id));
        return false;
    }
    if *text != *given {
        given.clear();
    }
    if list.drawn.is_positive() {
        let pass = ui.ctx().cumulative_pass_nr();
        ui.data_mut(|d| d.insert_temp(offering_key(), pass));
        // one Escape closes the offers, the next is the dialog's
        capture(ui.ctx(), escape_owner(), Chord::plain(Key::Escape));
    }
    shown.escaped
}

fn escape_owner() -> egui::Id {
    egui::Id::unique("keyword-set-offers-escape")
}

fn offering_key() -> egui::Id {
    egui::Id::unique("keyword-set-offering")
}

/// Whether a place showed its offers in the last pass: they can reach out of the dialog, and a click on them is not one
/// beside it.
pub(crate) fn offering(ctx: &egui::Context) -> bool {
    ctx.data(|d| d.get_temp::<u64>(offering_key())).is_some_and(|at| ctx.cumulative_pass_nr() <= at.saturating_add(1))
}
