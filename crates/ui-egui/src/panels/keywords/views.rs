//! The Keywording box's view switch, and its two read-only views.

use craft::ui::contract::{Props as _, Show as _};
use craft::ui::display::{Badge, Shade};
use craft::ui::style::TypeRole;
use lightcraft_catalog::{Catalog, PhotoId};

use super::model::{Chip, chip_label, distinct};
use super::note;
use crate::LightcraftApp;
use crate::theme::Tokens;
use crate::widgets::measuring;

/// The Keywording box's view: the keywords as text (Enter Keywords), the keywords (chips), them
/// with the keywords containing them, or what exported files will carry.
pub(super) fn view_switch(app: &mut LightcraftApp, ui: &mut egui::Ui) {
    use crate::state::KeywordingView as V;
    ui.horizontal_wrapped(|ui| {
        let gap = craft::ui::runtime::env::Env::of(ui).tokens.space.gap;
        ui.spacing_mut().item_spacing = egui::vec2(gap.inline, gap.row);
        for (view, id, label) in [
            (V::Enter, "enter", "Enter Keywords"),
            (V::Keywords, "keywords", "Keywords"),
            (V::Containing, "containing", "& Containing"),
            (V::WillExport, "willExport", "Will Export"),
        ] {
            let key = format!("keywordView:{id}");
            // (a toggle button: the chosen view stays pressed, in the framework's own on look)
            let shown = craft::ui::buttons::ToggleButton::new(
                crate::i18n::tr(label).to_owned(),
                craft::ui::contract::Bind::given(app.ui.keywording_view == view),
            )
            .id_salt(&key)
            .size(craft::theme::ControlSize::Sm)
            .show(ui);
            if measuring(ui) {
                continue;
            }
            crate::widgets::register_response(key, shown.response.rect, &shown.response);
            if ui.is_enabled() && shown.events.committed().is_some() {
                app.ui.keywording_view = view;
            }
        }
    });
}

/// A read-only view of the selection's keywords: with the keywords containing them, or what
/// exported files will carry. One only some of the photos have is marked with an asterisk.
pub(super) fn names_row(app: &mut LightcraftApp, ui: &mut egui::Ui) {
    let selection = app.session.selected();
    let export = app.ui.keywording_view == crate::state::KeywordingView::WillExport;
    let names = app.caches.keyword_names(&app.session.catalog, &selection, export);
    if names.is_empty() {
        note(ui, crate::i18n::tr(if export { "No keywords are exported" } else { "No keywords yet" }).to_owned(), TypeRole::Body, Shade::Muted);
        return;
    }
    let prefix = if export { "keywordExport" } else { "keywordContaining" };
    ui.horizontal_wrapped(|ui| {
        for n in names.iter() {
            let tip = if n.on_all() {
                n.path.clone()
            } else {
                let count = crate::i18n::tr_format!("On {have} of {of} selected photos", have = n.have, of = n.of);
                format!("{}\n{count}", n.path)
            };
            let drawn = badge(ui, n, ui.max_rect().width(), tip);
            if !measuring(ui) {
                crate::widgets::register_response(format!("{prefix}:{}", n.path), drawn.rect, &drawn);
            }
        }
    });
}

/// One name of a read-only view, cut short to fit a row `row_w` wide.
fn badge(ui: &mut egui::Ui, n: &Chip, row_w: f32, tip: String) -> egui::Response {
    const PAD: f32 = 8.0;
    let font = Tokens::role(ui, TypeRole::Body);
    let measure = |s: &str| ui.painter().layout_no_wrap(s.to_string(), font.clone(), egui::Color32::WHITE).size().x;
    let shown = chip_label(&n.path, !n.on_all(), (row_w - 2.0 * PAD).max(24.0), measure);
    let (_, rect) = ui.allocate_space(egui::vec2(measure(&shown) + 2.0 * PAD, 22.0));
    let id = egui::Id::unique(("keyword-chip", n.path.to_lowercase(), false));
    Badge::new(shown).id(id).variant(craft::theme::Variant::SECONDARY).tooltip(tip).show_at(ui, rect)
}

/// "Will Export" (Lightroom Classic's Keyword Tags ▸ Will Export): the names exported files carry
/// for the selected `photos`, as the keyword tag options say, each with how many of them carry it;
/// by name.
pub(crate) fn will_export(catalog: &Catalog, photos: &[PhotoId]) -> Vec<Chip> {
    let photos = distinct(catalog, photos);
    let mut have: std::collections::BTreeMap<String, (String, usize)> = Default::default();
    for p in &photos {
        for name in catalog.export_keywords(&p.meta.keywords).flat {
            have.entry(name.to_lowercase()).or_insert_with(|| (name.clone(), 0)).1 += 1;
        }
    }
    have.into_values().map(|(path, have)| Chip { path, have, of: photos.len() }).collect()
}

/// "Keywords & Containing Keywords": the names of the selection's keywords and of the keywords
/// containing them, each with how many of the selected photos have it (itself or below it); by
/// name.
pub(crate) fn with_containing(catalog: &Catalog, photos: &[PhotoId]) -> Vec<Chip> {
    use lightcraft_catalog::keywords::{SEP, clean};
    let photos = distinct(catalog, photos);
    let mut have: std::collections::BTreeMap<String, (String, usize)> = Default::default();
    let mut seen = std::collections::HashSet::new();
    for p in &photos {
        seen.clear();
        for k in &p.meta.keywords {
            for name in clean(k).split(SEP) {
                if !name.is_empty() && seen.insert(name.to_lowercase()) {
                    have.entry(name.to_lowercase()).or_insert_with(|| (name.to_string(), 0)).1 += 1;
                }
            }
        }
    }
    have.into_values().map(|(path, have)| Chip { path, have, of: photos.len() }).collect()
}

#[cfg(test)]
mod tests {
    use lightcraft_catalog::Op;

    use super::super::tests_library::{library, shown};
    use super::*;

    /// "Will Export": the names exported files carry for the selection, as the keyword tag options
    /// say (a keyword left out goes, its parents and synonyms come), each with how many of the
    /// selected photos carry it.
    #[test]
    fn will_export_shows_what_exported_files_carry() {
        use lightcraft_catalog::keywords::KeywordInfo;
        let (mut c, ids) = library(&[&["Places|Lisbon", "draft"], &["Places|Lisbon"]]);
        let out = KeywordInfo { include_on_export: false, ..KeywordInfo::default() };
        c.apply(Op::SetKeyword { path: "Places".into(), info: Some(out.clone()) }).unwrap();
        c.apply(Op::SetKeyword { path: "draft".into(), info: Some(out) }).unwrap();
        c.apply(Op::SetKeyword {
            path: "Places|Lisbon".into(),
            info: Some(KeywordInfo { synonyms: vec!["Lisboa".into()], ..KeywordInfo::default() }),
        })
        .unwrap();
        assert_eq!(shown(&will_export(&c, &ids)), [("Lisboa", 2, 2), ("Lisbon", 2, 2)]);
        assert!(will_export(&c, &[]).is_empty());
    }

    /// "Keywords & Containing Keywords": every level of the selection's keywords, flat, each
    /// counted once per photo.
    #[test]
    fn containing_keywords_are_every_level() {
        let (c, ids) = library(&[&["travel|Italy|Rome", "travel|Spain"], &["travel|Italy"]]);
        assert_eq!(shown(&with_containing(&c, &ids)), [("Italy", 2, 2), ("Rome", 1, 2), ("Spain", 1, 2), ("travel", 2, 2)]);
    }
}
