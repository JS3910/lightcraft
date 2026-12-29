//! What a keyword field offers for the text typed in it, and how that text is read.

use craft::ui::buttons::Button;
use craft::ui::contract::{Props as _, Show as _};
use craft::ui::display::Divider;
use craft::ui::primitives::HAlign;
use craft::ui::style::TypeRole;
use lightcraft_catalog::Catalog;
use lightcraft_catalog::keywords::{SeveralKeywords, Typed, same};

use super::edit_text::levels;
use super::model::chip_label;
use crate::theme::Tokens;
use crate::widgets::{elide_end, measuring};

/// The Add keyword box offers at most this many of the library's keywords.
const OFFERS: usize = 8;

/// What the Add keyword box offers under itself for the text typed in it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Offers {
    /// The library's keywords matching the text: the ones called so first, then those starting with
    /// it, then the most used, without the ones every selected photo has.
    pub keywords: Vec<String>,
    /// The new keyword the text can make: where it would go (inside the default parent, if there is
    /// one). `None` when the library has that very keyword.
    pub create: Option<String>,
    /// The library has a keyword called so: Return alone doesn't make the new one, and ↓ reaches it.
    pub known: bool,
}

impl Offers {
    /// What ↓ and ↑ move through: the library's keywords, and the new one when Return alone doesn't make it.
    fn lines(&self) -> Vec<&String> {
        self.keywords.iter().chain(self.create.as_ref().filter(|_| self.known)).collect()
    }

    /// ↓ / ↑ from the offer `at` (none is highlighted at first, and ↑ from the first goes back to none: Return then
    /// gives what was typed, as without offers), and whether Return takes the highlighted one. With Shift or Alt the
    /// keys are the text's own.
    pub(super) fn keys(&self, ui: &mut egui::Ui, at: Option<String>) -> (Option<String>, bool) {
        let lines = self.lines();
        let mut at = at.filter(|k| lines.contains(&k));
        if lines.is_empty() {
            return (None, false);
        }
        let pressed = |key: egui::Key| {
            ui.input_mut(|i| {
                let plain =
                    |e: &egui::Event| matches!(e, egui::Event::Key { key: k, pressed: true, modifiers, .. } if *k == key && modifiers.is_none());
                let found = i.events.iter().any(plain);
                i.events.retain(|e| !plain(e));
                found
            })
        };
        let line = at.as_ref().and_then(|k| lines.iter().position(|x| *x == k));
        if pressed(egui::Key::ArrowDown) {
            let next = line.map_or(0, |a| a.saturating_add(1)).min(lines.len().saturating_sub(1));
            at = lines.get(next).map(|k| k.to_string());
        } else if pressed(egui::Key::ArrowUp) {
            at = line.and_then(|a| a.checked_sub(1)).and_then(|a| lines.get(a)).map(|k| k.to_string());
        }
        let taken = at.is_some() && pressed(egui::Key::Enter);
        (at, taken)
    }
}

/// What a field keeps of its offers from one frame to the next.
#[derive(Clone)]
pub(super) struct OfferList {
    /// The text the highlight was for, and the keyword it was on. It is on a keyword, not a line: it stays with it when
    /// the library changes under it, and goes when the keyword does.
    typed: String,
    at: Option<String>,
    /// Where the offers were drawn, nowhere when there were none.
    pub(super) drawn: egui::Rect,
    pass: u64,
    /// The field was scrolled out of sight.
    pub(super) hidden: bool,
    /// Escape closed them; they come back when the text changes.
    pub(super) closed: bool,
}

impl OfferList {
    /// What the field that keeps its offers under `key` has of them, with `typed` in it now.
    pub(super) fn of(ui: &egui::Ui, key: egui::Id, typed: &str) -> OfferList {
        let kept: Option<OfferList> = ui.data(|d| d.get_temp(key));
        let mut list =
            kept.unwrap_or(OfferList { typed: String::new(), at: None, drawn: egui::Rect::NOTHING, pass: 0, hidden: false, closed: false });
        if list.typed != typed {
            list.at = None;
            list.closed = false;
            list.typed = typed.to_owned();
        }
        list
    }

    /// Forgets the offers kept under `key`.
    pub(super) fn forget(ui: &egui::Ui, key: egui::Id) {
        ui.data_mut(|d| d.remove::<OfferList>(key));
    }

    /// Whether the offers show: while the field has the cursor (`focused`), and for a click on one of them, which takes
    /// the cursor away. None while the field is scrolled out of the panel: they would float over what is there.
    pub(super) fn open(&self, ui: &egui::Ui, focused: bool) -> bool {
        let last_frame = self.pass.checked_add(1) == Some(ui.ctx().cumulative_pass_nr());
        let clicking =
            || ui.input(|i| (i.pointer.any_down() || i.pointer.any_released()) && i.pointer.interact_pos().is_some_and(|p| self.drawn.contains(p)));
        !self.closed && (focused || (last_frame && clicking())) && !(last_frame && self.hidden)
    }

    /// Whether an offer is highlighted.
    pub(super) fn lit(&self) -> bool {
        self.at.is_some()
    }

    /// Reads the keys that move through `offers` ([`Offers::keys`]); the offer Return takes, if it takes one.
    pub(super) fn keys(&mut self, ui: &mut egui::Ui, offers: Option<&Offers>) -> Option<String> {
        let (at, taken) = offers.map(|o| o.keys(ui, self.at.take())).unwrap_or_default();
        self.at = at;
        self.at.clone().filter(|_| taken)
    }

    /// Draws `offers` under the field at `field`, unless that is out of sight, and keeps under `key` what the next frame
    /// needs. `create_tip` says what Return does with the new keyword. The offer clicked, if one was.
    pub(super) fn show(&mut self, ui: &egui::Ui, key: egui::Id, field: egui::Rect, offers: Option<&Offers>, create_tip: &str) -> Option<String> {
        self.hidden = !(field.is_positive() && ui.clip_rect().contains(field.center()));
        let (clicked, drawn) = match offers.filter(|_| !self.hidden) {
            Some(o) => offers_below(ui, field, o, self.at.as_deref(), create_tip),
            None => (None, egui::Rect::NOTHING),
        };
        self.drawn = drawn;
        self.pass = ui.ctx().cumulative_pass_nr();
        ui.data_mut(|d| d.insert_temp(key, self.clone()));
        clicked
    }
}

/// What a field without a list to choose from says about a name several keywords have.
pub(crate) fn several(e: &SeveralKeywords) -> String {
    crate::i18n::tr_format!("Several keywords are called “{name}”: {paths}. Type the whole path of one.", name = e.name, paths = e.listed())
}

/// The text being typed in the Add keyword box: what follows its last comma.
pub(super) fn typing(text: &str) -> &str {
    text.rsplit(',').next().unwrap_or("").trim()
}

/// The keywords typed before the last comma, read as [`typed_names`] reads them.
pub(super) fn typed_before(catalog: &Catalog, text: &str) -> Result<Vec<String>, SeveralKeywords> {
    let Some((before, _)) = text.rsplit_once(',') else { return Ok(Vec::new()) };
    typed_names(catalog, before)
}

/// The keywords typed in the Add keyword box's `text`, split at commas, each the keyword the library
/// has of that name or a new one ([`Catalog::resolve_typed`]). `>` and `<` mark a hierarchy as `|`
/// does (see `typed_levels`). The error is the first name that several keywords have.
pub(super) fn typed_names(catalog: &Catalog, text: &str) -> Result<Vec<String>, SeveralKeywords> {
    text.split(',')
        .map(|s| catalog.resolve_typed(&typed_levels(catalog, s).unwrap_or_else(|| s.to_string())).one())
        .filter(|k| !k.as_ref().is_ok_and(String::is_empty))
        .collect()
}

/// `typed` with `>` and `<` read as hierarchy marks (see `levels`), cleaned, when that changes it
/// and no keyword of the library holds the name as written as whole levels of its path (`a > b`,
/// `Inbox|a > b` or `a > b|c` for `a > b`).
pub(super) fn typed_levels(catalog: &Catalog, typed: &str) -> Option<String> {
    typed_levels_among(catalog, typed, || catalog.photos().filter(|p| p.in_library()).flat_map(|p| p.meta.keywords.iter().map(String::as_str)))
}

/// [`typed_levels`], with `on_photos` giving the in-library photos' keywords when they are needed.
fn typed_levels_among<'a, I: Iterator<Item = &'a str>>(catalog: &'a Catalog, typed: &str, on_photos: impl FnOnce() -> I) -> Option<String> {
    use lightcraft_catalog::keywords::{SEP, clean, same};
    let written = clean(typed);
    let leveled = clean(&levels(typed));
    if leveled == written {
        return None;
    }
    // whole levels of a path, anywhere in it
    let levels_of = format!("{SEP}{}{SEP}", written.to_lowercase());
    let spelled = |p: &str| same(p, &written) || format!("{SEP}{}{SEP}", p.to_lowercase()).contains(&levels_of);
    // the listed keywords, then the photos' own, stopping at the first match
    let known = catalog.listed_keywords().any(|l| spelled(&l.path)) || on_photos().any(spelled);
    (!known).then_some(leveled)
}

/// What the box offers for `typed`, for photos that all have the `current` keywords.
pub(crate) fn offers(catalog: &Catalog, current: &[String], typed: &str) -> Offers {
    use lightcraft_catalog::keywords::clean;
    // the photos' keywords, gathered from the library once for the hierarchy check and the offers
    let on_photos = std::cell::OnceCell::new();
    // `>` and `<` read as hierarchy marks, as Return reads them (see `typed_names`)
    let as_written = clean(typed);
    let leveled = typed_levels_among(catalog, typed, || on_photos.get_or_init(|| catalog.keywords()).iter().map(|(k, _)| k.as_str()));
    let name = leveled.clone().unwrap_or(as_written);
    if name.is_empty() {
        return Offers::default();
    }
    let on_photos = on_photos.into_inner().unwrap_or_else(|| catalog.keywords());
    let create = catalog.new_keyword(&name);
    // the keywords called so come first, whatever their number. One every photo has is there too when Return can't
    // say which is meant, or when the new keyword would else stand alone as if there were none
    let everywhere = |k: &String| current.iter().any(|c| same(c, k));
    let (mut keywords, known) = match catalog.resolve_typed(&name) {
        Typed::Several(several) => (several.paths, true),
        Typed::Known(k) => (Some(k).filter(|k| create.is_some() || !everywhere(k)).into_iter().collect(), true),
        Typed::New(_) => (Vec::new(), false),
    };
    let most = OFFERS.max(keywords.len());
    // (a keyword two photos spell differently is one offer, the first spelling)
    let mut seen = std::collections::HashSet::new();
    // with `>` or `<` read as levels, the keywords for that first, then those for the text as
    // written (a keyword whose own name holds `>` or `<`)
    if let Some(l) = leveled.as_deref() {
        keywords.extend(catalog.keyword_suggestions_among(on_photos.clone(), current, l, OFFERS));
    }
    keywords.extend(catalog.keyword_suggestions_among(on_photos, current, typed, OFFERS));
    keywords.retain(|k| seen.insert(k.to_lowercase()));
    keywords.truncate(most);
    Offers { keywords, create, known }
}

/// Between a keyword's own name and where it is, on one line.
const DOT: &str = "   ·   ";

/// The line of the offer `k` within `room` (as `measure` measures text): its own name, then the keywords it is
/// inside. A name too long by itself is cut at its end, and the place from the front, so the level nearest the keyword
/// stays. Among `offers` of the same name the place is what tells them apart: it keeps at least half the room, and where
/// the ends left are the same too, the levels they share are cut from the end.
fn offer_line(k: &str, offers: &[String], room: f32, measure: impl Fn(&str) -> f32) -> String {
    use lightcraft_catalog::keywords::SEP;
    let split = |k: &str| k.rsplit_once(SEP).map_or((String::new(), k.to_owned()), |(place, name)| (place.to_owned(), name.to_owned()));
    let (place, name) = split(k);
    if place.is_empty() {
        return elide_end(&name, |s| measure(s) <= room);
    }
    let rivals: Vec<String> = offers.iter().filter(|o| !same(o, k)).map(|o| split(o)).filter(|(_, n)| same(n, &name)).map(|(p, _)| p).collect();
    let after = |place: &str| measure(&format!("{DOT}{place}"));
    let kept = if rivals.is_empty() { 0.0 } else { after(&place.replace(SEP, " › ")).min(room / 2.0) };
    let name = elide_end(&name, |s| measure(s) <= room - kept);
    let left = room - measure(&name);
    let mut shown = chip_label(&place, left, after);
    if let Some(end) = shown.strip_prefix('…').map(str::to_lowercase) {
        // how many levels it shares at the end with the ones whose end reads the same
        let alike = rivals.iter().filter(|r| r.replace(SEP, " › ").to_lowercase().ends_with(&end));
        let shared = alike.map(|r| place.rsplit(SEP).zip(r.rsplit(SEP)).take_while(|(a, b)| same(a, b)).count()).max().unwrap_or(0);
        let differs: Vec<&str> = place.split(SEP).collect();
        let differs = differs.get(..differs.len().saturating_sub(shared)).unwrap_or_default().join("|");
        if shared > 0 && !differs.is_empty() {
            let head = chip_label(&differs, left, |s| after(&format!("{s} › …")));
            if head != "…" {
                shown = format!("{head} › …");
            }
        }
    }
    // (no room for any of it: the name alone)
    if shown == "…" { name } else { format!("{name}{DOT}{shown}") }
}

/// The offers under the Add keyword box (`below` is the box): the library's keywords matching
/// what is typed, each by its own name with the keyword it is inside after it, the one at `at`
/// highlighted (↑ / ↓); then the new keyword the name can make, with where it would go under it
/// when one line has no room for both. They go above the box where the window has no room for them
/// under it. `create_tip` is the new keyword's tooltip while Return makes it. Returns the keyword clicked and where the
/// offers were drawn.
fn offers_below(ui: &egui::Ui, below: egui::Rect, offers: &Offers, at: Option<&str>, create_tip: &str) -> (Option<String>, egui::Rect) {
    use egui::emath::GuiRounding as _;
    use egui::{Align2, Sense, vec2};
    use lightcraft_catalog::keywords::SEP;
    const ROW_HEIGHT: f32 = 24.0;
    // a line with a second, smaller one under it
    const TWO_LINES: f32 = 42.0;
    // what a line's button keeps free beside its text
    const ROW_SIDES: f32 = 32.0;
    let t = Tokens::get(ui.ctx());
    let mut picked = None;
    let width = (below.width() - 10.0).max(60.0);
    let space = craft::ui::runtime::env::Env::of(ui).tokens.space;
    let frame = egui::Frame::popup(ui.style()).inner_margin(space.pad.chip);
    let frame_margin = frame.total_margin().sum();
    let field_gap = space.gap.tight;
    let divider_gap = space.gap.inline.round_ui();
    let divider_height = Divider::horizontal().measure_in(ui, craft::behavior::Proposal::Width(width)).y;
    let window = ui.ctx().content_rect();
    let create = usize::from(offers.create.is_some());
    let wanted = offers.keywords.len() + create;
    let wide = |s: &str, role| ui.painter().layout_no_wrap(s.to_string(), Tokens::role(ui, role), t.text).size().x;
    // (a point less than there is: rounding must not have the button cut the line again)
    let room = width - ROW_SIDES - 1.0;
    let titled = |name: &str| crate::i18n::tr_format!("New keyword “{name}”", name = name);
    let inside = |parent: &str| crate::i18n::tr_format!("inside {parent}", parent = parent);
    // the new keyword's title, where it goes, and whether that takes a line of its own
    let (title, parent) = offers.create.as_deref().map_or_else(Default::default, |new| {
        let (parent, name) = new.rsplit_once(SEP).unwrap_or(("", new));
        (titled(name), parent.replace(SEP, " › "))
    });
    let one_line = if parent.is_empty() { title.clone() } else { format!("{title}{DOT}{}", inside(&parent)) };
    let two_lines = !parent.is_empty() && wide(&one_line, TypeRole::Label) > room;
    let new_height = if two_lines { TWO_LINES } else { ROW_HEIGHT };
    // one row alone is what Return gives: the highlighted keyword, else the one it creates or the one called so
    let new_lit = at.is_some() && at == offers.create.as_deref();
    let lit = at.and_then(|k| offers.keywords.iter().position(|x| x == k));
    let new_alone = new_lit || (lit.is_none() && !offers.known);
    let height = |rows: usize| {
        // Create shares a divider with the matching keywords only when both are shown.
        let separator = if create == 1 && rows > 1 { divider_height + 2.0 * divider_gap } else { 0.0 };
        let taller = if create == 1 && (rows > 1 || new_alone) { new_height - ROW_HEIGHT } else { 0.0 };
        frame_margin.y + rows as f32 * ROW_HEIGHT + taller + separator
    };
    let fits = |room: f32| (1..=wanted).rev().find(|&rows| height(rows) + field_gap <= room).unwrap_or(0);
    if wanted == 0 {
        return (None, egui::Rect::NOTHING);
    }
    let (room_under, room_above) = (window.bottom() - below.bottom(), below.top() - window.top());
    let (under, above) = (fits(room_under), fits(room_above));
    // where no side fits a row, one row goes on the side with more room
    let (over, rows) = if above == 0 && under == 0 { (room_above > room_under, 1) } else { (above > under, above.max(under)) };
    let new = offers.create.as_ref().filter(|_| rows > 1 || new_alone);
    // the keywords shown: those up to the highlighted one when not all fit
    let count = rows - usize::from(new.is_some());
    let first = lit.map_or(0, |a| a.saturating_add(1).saturating_sub(count)).min(offers.keywords.len().saturating_sub(count));
    let listed = offers.keywords.iter().skip(first).take(count);
    let area = egui::Area::new(egui::Id::unique("keyword-offers"))
        .order(egui::Order::Foreground)
        .default_size(vec2(width + frame_margin.x, height(rows)))
        .max_height_from_constrain(true);
    let area = if over {
        area.pivot(Align2::LEFT_BOTTOM).fixed_pos(below.left_top() - vec2(0.0, field_gap))
    } else {
        area.fixed_pos(below.left_bottom() + vec2(0.0, field_gap))
    };
    let layer = area.layer();
    if ui.layer_id().order == layer.order {
        // (a field in a dialog: egui keeps them over it)
        ui.ctx().set_sublayer(ui.layer_id(), layer);
    }
    let shown = area.show(ui.ctx(), |ui| {
        frame.show(ui, |ui| {
            ui.set_width(width);
            ui.spacing_mut().item_spacing.y = 0.0;
            // a line, with `under` in smaller letters under it; the framework's push button, as wide
            // as the offers, whose text starts at its edge
            let line = |ui: &mut egui::Ui, id: egui::Id, text: String, under: Option<String>, said: &str, lit: bool, tip: Option<String>| {
                let high = if under.is_some() { TWO_LINES } else { ROW_HEIGHT };
                let (r, _) = ui.allocate_exact_size(vec2(width, high), Sense::hover());
                if lit {
                    // (a ghost button looks the same selected or not)
                    ui.painter().rect(r, 4.0, t.hover, egui::Stroke::new(1.0, t.focus), egui::StrokeKind::Inside);
                }
                let mut button =
                    Button::new(said.to_owned()).painted(text).id(id).variant(craft::theme::Variant::GHOST).align(HAlign::Start).selected(lit);
                if let Some(under) = under {
                    button = button.detail(under);
                }
                if let Some(tip) = tip {
                    button = button.tooltip(tip);
                }
                button.show_at(ui, r)
            };
            for k in listed {
                let whole = k.replace(SEP, " › ");
                let lit = at == Some(k.as_str());
                let text = offer_line(k, &offers.keywords, room, |s| wide(s, TypeRole::Label));
                // (the whole path, where the line cuts it)
                let tip = text.contains('…').then(|| whole.clone());
                let shown = line(ui, egui::Id::unique(("keyword-offer", k.to_lowercase())), text, None, &whole, lit, tip);
                if !measuring(ui) {
                    crate::widgets::register_response(format!("kwComplete:{k}"), shown.response.rect, &shown.response);
                    if lit {
                        crate::widgets::register_response(format!("kwCompleteAt:{k}"), shown.response.rect, &shown.response);
                    }
                    if shown.clicked() {
                        picked = Some(k.clone());
                    }
                }
            }
            if let Some(new) = new {
                if count > 0 {
                    ui.add_space(divider_gap);
                    let (divider, _) = ui.allocate_exact_size(vec2(width, divider_height), Sense::hover());
                    Divider::horizontal().show_at(ui, divider);
                    ui.add_space(divider_gap);
                }
                let said = if parent.is_empty() { title.clone() } else { format!("{title}, {}", inside(&parent)) };
                // (Return gives the highlighted offer, or the keyword called so, while there is one)
                let tip = if at.is_none() && !offers.known {
                    Some(create_tip.to_owned())
                } else {
                    // (the whole place, which a narrow panel cuts)
                    (!parent.is_empty()).then(|| said.clone())
                };
                let (text, under) = if two_lines {
                    (title, Some(inside(&chip_label(&parent, room, |s| wide(&inside(s), TypeRole::Caption)))))
                } else {
                    (one_line, None)
                };
                let shown = line(ui, egui::Id::unique("keyword-offer-create"), text, under, &said, new_lit, tip);
                if !measuring(ui) {
                    crate::widgets::register_response("kwCompleteCreate", shown.response.rect, &shown.response);
                    if new_lit {
                        crate::widgets::register_response(format!("kwCompleteAt:{new}"), shown.response.rect, &shown.response);
                    }
                    if shown.clicked() {
                        picked = Some(new.clone());
                    }
                }
            }
        })
    });
    (picked, shown.inner.response.rect)
}

#[cfg(test)]
mod tests {
    use lightcraft_catalog::Op;

    use super::super::tests_library::library;
    use super::*;

    /// Given a library with Places › Lisbon, the box offers it for "lis" (not for photos that all
    /// have it), says a name the library lacks would be created (inside the default parent when
    /// there is one), and offers nothing for nothing.
    #[test]
    fn the_box_offers_what_matches_and_says_what_is_new() {
        use lightcraft_catalog::keywords::KeywordInfo;
        let (mut c, _) = library(&[&["Places|Lisbon", "sea"], &["Places|Porto"]]);
        let got = offers(&c, &[], "lis");
        assert_eq!(got.keywords, ["Places|Lisbon"]);
        assert_eq!(got.create.as_deref(), Some("lis"), "“lis” itself is no keyword");
        assert!(offers(&c, &["Places|Lisbon".into()], "lis").keywords.is_empty(), "they all have it");
        assert_eq!(offers(&c, &[], " SEA ").create, None, "the library has sea");
        assert_eq!(offers(&c, &[], "places").create, None, "and Places, which holds keywords");
        assert_eq!(offers(&c, &[], "  "), Offers::default());
        assert_eq!(offers(&c, &[], " | "), Offers::default());
        c.apply(Op::SetKeyword { path: "Inbox".into(), info: Some(KeywordInfo { new_keywords_inside: true, ..KeywordInfo::default() }) }).unwrap();
        assert_eq!(offers(&c, &[], "harbour").create.as_deref(), Some("Inbox|harbour"));
        assert_eq!(offers(&c, &[], "a|b").create.as_deref(), Some("a|b"), "a path typed whole goes where it says");
        assert!(offers(&c, &[], "p").keywords.len() <= OFFERS);
    }

    #[test]
    fn keyword_popup_moves_above_when_its_frame_or_divider_does_not_fit_below() {
        check_popup_above(Vec::new(), 36.0);
        check_popup_above(vec!["Harbour lights".to_owned()], 82.0);
    }

    fn check_popup_above(keywords: Vec<String>, below: f32) {
        let ctx = egui::Context::default();
        ctx.global_style_mut(|style| style.visuals.window_stroke.width = 12.0);
        let window = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(320.0, 132.0 + below));
        let field = egui::Rect::from_min_size(egui::pos2(24.0, 120.0), egui::vec2(160.0, 12.0));
        let offers = Offers { keywords, create: Some("Harbour".to_owned()), known: false };
        let mut popup = egui::Rect::NOTHING;
        for _ in 0..2 {
            let mut out = ctx.run_ui(egui::RawInput { screen_rect: Some(window), ..Default::default() }, |ui| {
                popup = offers_below(ui, field, &offers, None, "").1;
            });
            out.textures_delta.clear();
        }
        assert!(popup.is_positive() && window.contains_rect(popup), "{popup:?}");
        assert!(popup.bottom() <= field.top(), "{popup:?} overlaps or is below {field:?}");
    }

    /// Return gives the highlighted keyword, so it is on screen however little room there is: a single row shows it
    /// and not the keyword Return would create without a highlight (issue #6456).
    #[test]
    fn the_highlighted_offer_shows_at_every_height() {
        let offers =
            Offers { keywords: vec!["Harbour lights".to_owned(), "Old harbour".to_owned()], create: Some("Harbour".to_owned()), known: false };
        let field = egui::Rect::from_min_size(egui::pos2(24.0, 0.0), egui::vec2(160.0, 12.0));
        // whether the highlighted keyword and the new one are drawn in a window this high
        let drawn = |height: f32, at: Option<&str>| {
            let ctx = egui::Context::default();
            let window = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(320.0, height));
            for _ in 0..2 {
                let mut out = ctx.run_ui(egui::RawInput { screen_rect: Some(window), ..Default::default() }, |ui| {
                    offers_below(ui, field, &offers, at, "");
                });
                out.textures_delta.clear();
            }
            let shown = |id| ctx.read_response(id).is_some();
            (shown(egui::Id::unique(("keyword-offer", "old harbour"))), shown(egui::Id::unique("keyword-offer-create")))
        };
        let heights = || (30..=200).step_by(5).map(|h| h as f32);
        for h in heights() {
            assert!(drawn(h, Some("Old harbour")).0, "the highlighted keyword is hidden in a window {h} high");
        }
        assert!(heights().any(|h| !drawn(h, Some("Old harbour")).1), "no height had room for one row only");
        assert_eq!(drawn(200.0, Some("Old harbour")), (true, true), "both where there is room");
        assert!(heights().all(|h| drawn(h, None).1), "without a highlight Return creates the new one: it shows");
    }

    /// Keywords of one name read differently however little room there is for where they are: the levels that differ
    /// stay, the ones they share go.
    #[test]
    fn offers_of_one_name_read_differently_when_cut() {
        let chars = |s: &str| s.chars().count() as f32;
        for (paths, tells) in [
            (["Travel|Europe|2024 Summer|Rome", "Travel|Europe|2024 Winter|Rome"], ["Summer", "Winter"]),
            (["Trip 1|Southern Europe|Italy|Rome", "Trip 2|Southern Europe|Italy|Rome"], ["Trip 1", "Trip 2"]),
            (["Summer|A place of a very long name", "Winter|A place of a very long name"], ["Summer", "Winter"]),
        ] {
            let paths = paths.map(str::to_owned);
            for (k, tell) in paths.iter().zip(tells) {
                let line = offer_line(k, &paths, 26.0, chars);
                assert!(line.contains(tell) && chars(&line) <= 26.0, "{line:?} for {k}");
            }
        }
        let alone = ["Places|Italy|Rome".to_owned()];
        assert_eq!(offer_line(&alone[0], &alone, 40.0, chars), "Rome   ·   Places › Italy", "whole where it fits");
    }

    /// The offer Return takes looks different from the others.
    #[test]
    fn the_highlight_is_painted() {
        let offers = Offers { keywords: vec!["Places|Rome".to_owned(), "Trips|Rome".to_owned()], create: Some("rome".to_owned()), known: true };
        let field = egui::Rect::from_min_size(egui::pos2(24.0, 0.0), egui::vec2(200.0, 12.0));
        let painted = |at: Option<&str>| {
            let ctx = egui::Context::default();
            let mut shapes = String::new();
            for _ in 0..3 {
                let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
                    offers_below(ui, field, &offers, at, "");
                });
                out.textures_delta.clear();
                shapes = format!("{:?}", out.shapes);
            }
            shapes
        };
        let looks = [None, Some("Places|Rome"), Some("Trips|Rome"), Some("rome")].map(painted);
        assert_eq!(looks[0], painted(None), "the same offers look the same");
        for (i, a) in looks.iter().enumerate() {
            assert!(looks.iter().skip(i + 1).all(|b| a != b), "look {i} is shared");
        }
    }

    /// A keyword two photos spell differently is offered once.
    #[test]
    fn a_keyword_spelled_two_ways_is_one_offer() {
        let (c, _) = library(&[&["Lisbon"], &["lisbon"], &["LISBON", "Lisboa"]]);
        let got = offers(&c, &[], "lis").keywords;
        assert_eq!(got.len(), 2, "{got:?}");
        assert!(got.iter().any(|k| k.eq_ignore_ascii_case("lisbon")) && got.contains(&"Lisboa".to_string()));
    }

    /// The keywords called what is typed come first and are all there, one every photo has included, and the new
    /// keyword is offered beside them unless the library has that very one.
    #[test]
    fn the_keywords_called_so_come_first_and_the_new_one_last() {
        let (c, _) = library(&[&["Places|Italy|Rome", "Romeo", "Romeo and more"], &["Romeo", "Romeo and more"]]);
        let got = offers(&c, &[], "rome");
        assert_eq!((got.keywords[0].as_str(), got.create.as_deref(), got.known), ("Places|Italy|Rome", Some("rome"), true));
        let got = offers(&c, &["Places|Italy|Rome".into()], "rome");
        assert_eq!(got.keywords[0], "Places|Italy|Rome", "the new one does not stand alone as if there were none");
        assert!(offers(&c, &[], "italy").keywords.contains(&"Places|Italy".to_string()), "a level above other keywords");
        let many: Vec<String> = (0..OFFERS + 3).map(|i| format!("Trip {i:02}|Rome")).collect();
        let many: Vec<&str> = many.iter().map(String::as_str).collect();
        let (c, _) = library(&[&many]);
        assert_eq!(offers(&c, &[], "rome").keywords, many, "each can be chosen");
        assert!(typed_names(&c, "sea, rome").is_err());
    }

    /// What is typed is what follows the last comma; what came before it goes along when an offer
    /// is taken.
    #[test]
    fn typing_is_what_follows_the_last_comma() {
        let (c, _) = library(&[&["sea"]]);
        assert_eq!(typing("sea, lis "), "lis");
        assert_eq!(typing("lis"), "lis");
        assert_eq!(typing("sea,"), "");
        assert_eq!(typing(""), "");
        assert_eq!(typed_before(&c, "sea, , beach ,lis").unwrap(), ["sea", "beach"]);
        assert!(typed_before(&c, "lis").unwrap().is_empty());
    }

    /// In the Add keyword box, `>` and `<` mark a hierarchy as `|` does, unless the name as written
    /// is a keyword the library has.
    #[test]
    fn the_add_keyword_box_reads_greater_and_less_than_as_levels() {
        let (c, _) = library(&[&["sea", "a > b"]]);
        assert_eq!(typed_names(&c, "animal > dog, cat < animal, x|y").unwrap(), ["animal|dog", "animal|cat", "x|y"]);
        assert_eq!(typed_names(&c, "a > b, sea").unwrap(), ["a > b", "sea"], "a keyword the library has is read as written");
        assert_eq!(typed_before(&c, "animal > dog, lis").unwrap(), ["animal|dog"]);
        // the offers say what Return gives
        assert_eq!(offers(&c, &[], "animal > dog").create.as_deref(), Some("animal|dog"));
        assert_eq!(offers(&c, &[], "a > b").create, None, "the library has `a > b`");
        let (c, _) = library(&[&["animal|dog"]]);
        let got = offers(&c, &[], "dog < animal");
        assert_eq!((got.keywords, got.create), (vec!["animal|dog".to_string()], None), "the library has animal|dog");
        // a keyword inside another whose own name holds `>` is read as written too
        let (c, _) = library(&[&["Inbox|a > b"]]);
        assert_eq!(typed_names(&c, "a > b, x > y").unwrap(), ["Inbox|a > b", "x|y"]);
        assert_eq!(offers(&c, &[], "a > b").keywords, ["Inbox|a > b"]);
        // a part of such a name still offers it, after the keywords for the levels
        let (c, _) = library(&[&["a > boat", "a|bow"]]);
        assert_eq!(offers(&c, &[], "a > bo").keywords, ["a|bow", "a > boat"]);
    }
}
