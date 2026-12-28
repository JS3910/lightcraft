//! What a keyword field offers for the text typed in it, and how that text is read.

use craft::ui::buttons::Button;
use craft::ui::contract::{Props as _, Show as _};
use craft::ui::display::Divider;
use craft::ui::primitives::HAlign;
use craft::ui::style::TypeRole;
use lightcraft_catalog::Catalog;

use super::edit_text::levels;
use super::model::chip_label;
use crate::theme::Tokens;
use crate::widgets::measuring;

/// The Add keyword box offers at most this many of the library's keywords.
const OFFERS: usize = 8;

/// What the Add keyword box offers under itself for the text typed in it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Offers {
    /// The library's keywords matching the text (those starting with it first, then the most
    /// used), without the ones every selected photo has.
    pub keywords: Vec<String>,
    /// The keyword Return would create, when the library has none of that name: where it would go
    /// (inside the default parent, if there is one).
    pub create: Option<String>,
}

/// The text being typed in the Add keyword box: what follows its last comma.
pub(super) fn typing(text: &str) -> &str {
    text.rsplit(',').next().unwrap_or("").trim()
}

/// The keywords typed before the last comma, each where the library would put it.
pub(super) fn typed_before(catalog: &Catalog, text: &str) -> Vec<String> {
    let Some((before, _)) = text.rsplit_once(',') else { return Vec::new() };
    typed_names(catalog, before)
}

/// The keywords typed in the Add keyword box's `text`, split at commas, each where the library
/// would put it. `>` and `<` mark a hierarchy as `|` does (see `typed_levels`).
pub(super) fn typed_names(catalog: &Catalog, text: &str) -> Vec<String> {
    text.split(',').map(|s| catalog.typed_keyword(&typed_levels(catalog, s).unwrap_or_else(|| s.to_string()))).filter(|s| !s.is_empty()).collect()
}

/// `typed` with `>` and `<` read as hierarchy marks (see `levels`), cleaned, when that changes it
/// and no keyword of the library holds the name as written as whole levels of its path (`a > b`,
/// `Inbox|a > b` or `a > b|c` for `a > b`).
fn typed_levels(catalog: &Catalog, typed: &str) -> Option<String> {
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
    use lightcraft_catalog::keywords::{SEP, clean};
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
    // (a keyword two photos spell differently is one offer, the first spelling)
    let mut seen = std::collections::HashSet::new();
    // with `>` or `<` read as levels, the keywords for that first, then those for the text as
    // written (a keyword whose own name holds `>` or `<`)
    let mut keywords = leveled.as_deref().map(|l| catalog.keyword_suggestions_among(on_photos.clone(), current, l, OFFERS)).unwrap_or_default();
    keywords.extend(catalog.keyword_suggestions_among(on_photos, current, typed, OFFERS));
    keywords.retain(|k| seen.insert(k.to_lowercase()));
    keywords.truncate(OFFERS);
    // where Return would put a name the library lacks, as `Catalog::typed_keyword` does, without
    // looking through the library a second time
    let create = (!catalog.has_keyword(&name)).then(|| match catalog.default_keyword_parent() {
        Some(parent) if !name.contains(SEP) => format!("{parent}{SEP}{name}"),
        _ => name,
    });
    Offers { keywords, create }
}

/// What was chosen from the offers under the Add keyword box.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Picked {
    /// One of the library's keywords.
    Keyword(String),
    /// The new keyword, as typed.
    Typed,
}

/// The offers under the Add keyword box (`below` is the box): the library's keywords matching
/// what is typed, each by its own name with the keyword it is inside after it, the one at `at`
/// highlighted (↑ / ↓); then, for a name the library doesn't have, the keyword Return creates.
/// They go above the box where the window has no room for them under it. Returns the offer
/// clicked and where the offers were drawn.
pub(super) fn offers_below(ui: &egui::Ui, below: egui::Rect, offers: &Offers, at: Option<&str>) -> (Option<Picked>, egui::Rect) {
    use egui::emath::GuiRounding as _;
    use egui::{Align2, Sense, vec2};
    use lightcraft_catalog::keywords::SEP;
    const ROW_HEIGHT: f32 = 24.0;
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
    let height = |rows: usize| {
        // Create shares a divider with the matching keywords only when both are shown.
        let separator = if create == 1 && rows > 1 { divider_height + 2.0 * divider_gap } else { 0.0 };
        frame_margin.y + rows as f32 * ROW_HEIGHT + separator
    };
    let fits = |room: f32| (1..=wanted).rev().find(|&rows| height(rows) + field_gap <= room).unwrap_or(0);
    if wanted == 0 {
        return (None, egui::Rect::NOTHING);
    }
    let (room_under, room_above) = (window.bottom() - below.bottom(), below.top() - window.top());
    let (under, above) = (fits(room_under), fits(room_above));
    // where no side fits a row, one row goes on the side with more room
    let (over, rows) = if above == 0 && under == 0 { (room_above > room_under, 1) } else { (above > under, above.max(under)) };
    let lit = at.and_then(|k| offers.keywords.iter().position(|x| x == k));
    // one row alone is what Return gives: the highlighted keyword, else the one it creates
    let new = offers.create.as_ref().filter(|_| rows > 1 || lit.is_none());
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
    let shown = area.show(ui.ctx(), |ui| {
        frame.show(ui, |ui| {
            ui.set_width(width);
            ui.spacing_mut().item_spacing.y = 0.0;
            // a line: the keyword's own name, then (dimmer, cut from the front) where it is; the framework's
            // push button, as wide as the offers, whose text starts at its edge
            let line = |ui: &mut egui::Ui, id: egui::Id, name: &str, place: &str, said: &str, lit: bool, tip: Option<String>| {
                let (r, _) = ui.allocate_exact_size(vec2(width, ROW_HEIGHT), Sense::hover());
                let shown_name = chip_label(name, false, width - 16.0, |s| {
                    ui.painter().layout_no_wrap(s.to_string(), Tokens::role(ui, TypeRole::Body), t.text).size().x
                });
                let text = if place.is_empty() { shown_name } else { format!("{shown_name}   ·   {}", place.replace(SEP, " › ")) };
                let mut button =
                    Button::new(said.to_owned()).painted(text).id(id).variant(craft::theme::Variant::GHOST).align(HAlign::Start).selected(lit);
                if let Some(tip) = tip {
                    button = button.tooltip(tip);
                }
                let shown = button.show_at(ui, r);
                (r, shown)
            };
            for k in listed {
                let (place, name) = k.rsplit_once(SEP).unwrap_or(("", k));
                let whole = k.replace(SEP, " › ");
                let lit = at == Some(k.as_str());
                let (_, shown) = line(ui, egui::Id::unique(("keyword-offer", k.to_lowercase())), name, place, &whole, lit, None);
                if !measuring(ui) {
                    crate::widgets::register_response(format!("kwComplete:{k}"), shown.response.rect, &shown.response);
                    if lit {
                        crate::widgets::register_response(format!("kwCompleteAt:{k}"), shown.response.rect, &shown.response);
                    }
                    if shown.clicked() {
                        picked = Some(Picked::Keyword(k.clone()));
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
                let (place, name) = new.rsplit_once(SEP).unwrap_or(("", new));
                let whole = new.replace(SEP, " › ");
                // (its place is said in words: not a path to cut from the front)
                let (place, said) = if place.is_empty() {
                    (crate::i18n::tr("new keyword").to_string(), crate::i18n::tr_format!("Create the keyword “{name}”", name = whole))
                } else {
                    let inside = place.replace(SEP, " › ");
                    (
                        crate::i18n::tr_format!("new, inside {parent}", parent = inside),
                        crate::i18n::tr_format!("Create the keyword “{name}”", name = whole),
                    )
                };
                // (Return gives the highlighted offer instead, while there is one)
                let tip = at.is_none().then(|| crate::i18n::tr("Return creates this keyword and gives it to the selected photos").to_owned());
                let (_, shown) = line(ui, egui::Id::unique("keyword-offer-create"), name, &place, &said, false, tip);
                if !measuring(ui) {
                    crate::widgets::register_response("kwCompleteCreate", shown.response.rect, &shown.response);
                    if shown.clicked() {
                        picked = Some(Picked::Typed);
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
        let offers = Offers { keywords, create: Some("Harbour".to_owned()) };
        let mut popup = egui::Rect::NOTHING;
        for _ in 0..2 {
            let mut out = ctx.run_ui(egui::RawInput { screen_rect: Some(window), ..Default::default() }, |ui| {
                popup = offers_below(ui, field, &offers, None).1;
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
        let offers = Offers { keywords: vec!["Harbour lights".to_owned(), "Old harbour".to_owned()], create: Some("Harbour".to_owned()) };
        let field = egui::Rect::from_min_size(egui::pos2(24.0, 0.0), egui::vec2(160.0, 12.0));
        // whether the highlighted keyword and the new one are drawn in a window this high
        let drawn = |height: f32, at: Option<&str>| {
            let ctx = egui::Context::default();
            let window = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(320.0, height));
            for _ in 0..2 {
                let mut out = ctx.run_ui(egui::RawInput { screen_rect: Some(window), ..Default::default() }, |ui| {
                    offers_below(ui, field, &offers, at);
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

    /// A keyword two photos spell differently is offered once.
    #[test]
    fn a_keyword_spelled_two_ways_is_one_offer() {
        let (c, _) = library(&[&["Lisbon"], &["lisbon"], &["LISBON", "Lisboa"]]);
        let got = offers(&c, &[], "lis").keywords;
        assert_eq!(got.len(), 2, "{got:?}");
        assert!(got.iter().any(|k| k.eq_ignore_ascii_case("lisbon")) && got.contains(&"Lisboa".to_string()));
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
        assert_eq!(typed_before(&c, "sea, , beach ,lis"), ["sea", "beach"]);
        assert!(typed_before(&c, "lis").is_empty());
    }

    /// In the Add keyword box, `>` and `<` mark a hierarchy as `|` does, unless the name as written
    /// is a keyword the library has.
    #[test]
    fn the_add_keyword_box_reads_greater_and_less_than_as_levels() {
        let (c, _) = library(&[&["sea", "a > b"]]);
        assert_eq!(typed_names(&c, "animal > dog, cat < animal, x|y"), ["animal|dog", "animal|cat", "x|y"]);
        assert_eq!(typed_names(&c, "a > b, sea"), ["a > b", "sea"], "a keyword the library has is read as written");
        assert_eq!(typed_before(&c, "animal > dog, lis"), ["animal|dog"]);
        // the offers say what Return gives
        assert_eq!(offers(&c, &[], "animal > dog").create.as_deref(), Some("animal|dog"));
        assert_eq!(offers(&c, &[], "a > b").create, None, "the library has `a > b`");
        let (c, _) = library(&[&["animal|dog"]]);
        let got = offers(&c, &[], "dog < animal");
        assert_eq!((got.keywords, got.create), (vec!["animal|dog".to_string()], None), "the library has animal|dog");
        // a keyword inside another whose own name holds `>` is read as written too
        let (c, _) = library(&[&["Inbox|a > b"]]);
        assert_eq!(typed_names(&c, "a > b, x > y"), ["a > b", "x|y"]);
        assert_eq!(offers(&c, &[], "a > b").keywords, ["Inbox|a > b"]);
        // a part of such a name still offers it, after the keywords for the levels
        let (c, _) = library(&[&["a > boat", "a|bow"]]);
        assert_eq!(offers(&c, &[], "a > bo").keywords, ["a|bow", "a > boat"]);
    }
}
