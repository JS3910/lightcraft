//! The selection's keywords as text (Enter Keywords): the box, and how its text is read.

use lightcraft_catalog::keywords::SeveralKeywords;
use lightcraft_catalog::{Catalog, PhotoId};
use serde_json::json;

use super::model::Chip;
use crate::LightcraftApp;

/// An edit of the Enter Keywords box: its text, and the selection it was started on. It is made
/// only once the box is edited, and the selection-sized parts are shared, so the box's data is not
/// copied on every frame.
#[derive(Clone)]
pub(super) struct EnterEdit {
    text: String,
    /// The selection's keywords when the edit started (shared with `Caches::keyword_chips`).
    start: std::sync::Arc<Vec<Chip>>,
    /// The photos the edit is for (`photo.setMeta` `ids`).
    ids: std::sync::Arc<[u64]>,
    /// The selection the edit was started on (`key_of`).
    selection: u64,
    /// [`LightcraftApp::selection_changes`] when the edit started: the same photos selected again
    /// after others are another selection.
    changes: u64,
    /// The library the edit was started in ([`lightcraft_engine::Session::library_generation`]):
    /// photo ids are a library's own, so the same ids in another library are other photos.
    library: u64,
    /// The last try to apply it was refused: the text stays to be put right.
    pub(super) refused: bool,
}

impl EnterEdit {
    fn new(text: String, chips: std::sync::Arc<Vec<Chip>>, selection: &[PhotoId], key: u64, changes: u64, library: u64) -> Self {
        let mut seen = std::collections::HashSet::new();
        EnterEdit {
            text,
            start: chips,
            ids: selection.iter().filter(|id| seen.insert(**id)).map(|id| id.0).collect(),
            selection: key,
            changes,
            library,
            refused: false,
        }
    }

    /// Whether the edit was started on `selection` (`key_of`) in the open library, with no other
    /// selection since.
    fn is_for(&self, app: &mut LightcraftApp, selection: u64) -> bool {
        self.selection == selection && self.changes == app.selection_changes() && self.library == app.session.library_generation()
    }
}

/// The Enter Keywords box's field.
pub(super) const ENTER_FIELD: &str = "field:enterKeywords";

/// Where the Enter Keywords box keeps its edit between frames.
pub(super) fn enter_id() -> egui::Id {
    egui::Id::unique("kw-enter")
}

/// Applies the Enter Keywords `edit` to the photos it was started on, as one undo step. Returns
/// whether it was applied (an edit that changes nothing is, and so is one saved in memory but not
/// written to disk); a refusal or a failed write is said.
fn apply_enter(app: &mut LightcraftApp, ctx: &egui::Context, edit: &EnterEdit) -> bool {
    match entered(&app.session.catalog, &edit.start, &edit.text) {
        Ok(change) if change.is_empty() => true,
        Ok(change) => match app.run_typed("photo.setMeta", json!({"ids": &*edit.ids, "addKeywords": change.add, "removeKeywords": change.remove})) {
            Ok(_) => true,
            Err(e) => {
                let applied = e.kind == crate::ErrorKind::NotSaved;
                app.toast_error(ctx, e.message);
                applied
            }
        },
        Err(refused) => {
            let why = match refused {
                Refused::Asterisk(name) => crate::i18n::tr_format!("A keyword name can't end with an asterisk: “{name}”", name = name),
                Refused::Several(e) => super::several(&e),
            };
            app.toast_error(ctx, why);
            false
        }
    }
}

/// Another view chosen while the Enter Keywords box holds an edit: the edit is applied, as leaving
/// the box applies it, and the box gives up the cursor. An edit of another selection, or of another
/// library, is given up. A refused edit is kept, marked refused, and comes back when Enter Keywords
/// is chosen again.
pub(super) fn leave_enter_keywords(app: &mut LightcraftApp, ui: &mut egui::Ui, selection: &[PhotoId]) {
    let id = enter_id();
    crate::text_field::blur(ui.ctx(), ENTER_FIELD);
    let Some(mut edit) = ui.data(|d| d.get_temp::<EnterEdit>(id)) else { return };
    if edit.is_for(app, crate::key_of(selection)) && !apply_enter(app, ui.ctx(), &edit) {
        edit.refused = true;
        ui.data_mut(|d| d.insert_temp(id, edit));
    } else {
        ui.data_mut(|d| d.remove::<EnterEdit>(id));
    }
}

/// Gives up an Enter Keywords edit, applied or not, and the cursor in its box.
fn give_up_enter_keywords(ctx: &egui::Context) {
    crate::text_field::blur(ctx, ENTER_FIELD);
    ctx.data_mut(|d| d.remove::<EnterEdit>(enter_id()));
}

/// Gives up an Enter Keywords edit once the selection or the library differs from the one it was
/// started on, whether its box is drawn or not: the same photos selected again later do not bring
/// it back.
pub(crate) fn forget_stale_enter_keywords(app: &mut LightcraftApp, ctx: &egui::Context) {
    let Some(edit) = ctx.data(|d| d.get_temp::<EnterEdit>(enter_id())) else { return };
    let selection = crate::key_of(app.session.selected());
    if !edit.is_for(app, selection) {
        give_up_enter_keywords(ctx);
    }
}

/// Enter Keywords: the selection's keywords as text, separated by commas, one only some of the
/// photos have marked with an asterisk. Return, leaving the box, choosing another view or folding
/// the box applies the edit to the photos selected when it started, as one undo step; Esc gives it
/// up. An edit whose box was hidden with its panel is applied when the box is next drawn. Another
/// selection while the box is being edited, or another library opened, gives the edit up too. A
/// refused edit keeps its text and says why.
pub(super) fn enter_keywords(app: &mut LightcraftApp, ui: &mut egui::Ui, selection: &[PhotoId]) {
    let id = enter_id();
    let key = crate::key_of(selection);
    let changes = app.selection_changes();
    let library = app.session.library_generation();
    let chips = app.caches.keyword_chips(&app.session.catalog, selection);
    let fid = crate::text_field::id(ENTER_FIELD);
    // (was the box drawn in the frame before? a panel that hid it for a frame left its field's cursor behind, and
    // the framework keeps that focus record until the field is drawn again)
    let frame = ui.ctx().cumulative_frame_nr();
    let drawn_key = id.with("drawn-frame");
    let drawn_before = ui.data(|d| d.get_temp::<u64>(drawn_key)).is_some_and(|last| frame <= last.saturating_add(1));
    ui.data_mut(|d| d.insert_temp(drawn_key, frame));
    let kept: Option<EnterEdit> = ui.data(|d| d.get_temp(id));
    if !drawn_before && kept.is_some() {
        crate::text_field::blur_id(ui.ctx(), fid);
    }
    let focused = drawn_before && crate::text_field::has_focus_id(ui.ctx(), fid);
    // (an edit of another selection or library is given up, never applied to this one)
    if kept.as_ref().is_some_and(|e| !e.is_for(app, key)) && focused {
        crate::text_field::blur_id(ui.ctx(), fid);
    }
    let kept = kept.filter(|e| e.is_for(app, key));
    // (an edit kept without the cursor lost it while the box was not drawn, its panel hidden)
    let left_undrawn = !focused && kept.as_ref().is_some_and(|e| !e.refused);
    // (no edit held: only the shown text is made, and the edit itself once the box is edited)
    let (kept, mut text) = match kept {
        Some(mut e) => {
            let text = std::mem::take(&mut e.text);
            (Some(e), text)
        }
        None => (None, entered_text(&chips)),
    };
    // Return applies the edit (Shift+Return or a pasted line break separates keywords as a comma does)
    let returned = focused
        && ui.input_mut(|i| {
            let plain =
                |e: &egui::Event| matches!(e, egui::Event::Key { key: egui::Key::Enter, pressed: true, modifiers, .. } if modifiers.is_none());
            let found = i.events.iter().any(plain);
            i.events.retain(|e| !plain(e));
            found
        });
    let r = crate::text_field::TextField::multiline(ENTER_FIELD, &mut text)
        .hint(crate::i18n::tr("Keywords, separated by commas"))
        .label(crate::i18n::tr("Enter Keywords"))
        .rows(2)
        .width(f32::INFINITY)
        .show(ui);
    r.response.clone().on_hover_text(crate::i18n::tr(
        "Return applies the edit to the selected photos; Esc gives it up. An asterisk marks a keyword only some of them have.",
    ));
    if r.cancelled() {
        ui.data_mut(|d| d.remove::<EnterEdit>(id));
        return;
    }
    // (applied as leaving the box applies it)
    let apply = returned || r.committed() || (left_undrawn && !r.editing);
    if !apply && !r.editing && !returned && !kept.as_ref().is_some_and(|e| e.refused) {
        ui.data_mut(|d| d.remove::<EnterEdit>(id));
        return;
    }
    let mut edit = match kept {
        Some(mut e) => {
            e.text = text;
            e
        }
        None => EnterEdit::new(text, chips, selection, key, changes, library),
    };
    let mut done = false;
    if apply {
        let applied = apply_enter(app, ui.ctx(), &edit);
        edit.refused = !applied;
        done = applied;
        if applied && returned {
            crate::text_field::blur_id(ui.ctx(), fid);
        }
    }
    if !done && (r.editing || returned || edit.refused) {
        ui.data_mut(|d| d.insert_temp(id, edit));
    } else {
        ui.data_mut(|d| d.remove::<EnterEdit>(id));
    }
}

/// The Enter Keywords text of the selection's keywords `chips`: each keyword's path, with commas
/// between them and an asterisk after a keyword only some of the selected photos have. A keyword
/// whose name holds a comma, a new line, a double quote, `>` or `<` is written in double quotes
/// (before its asterisk), each double quote inside written twice, so that it reads as one name as
/// written, in this selection or another one. A keyword every
/// photo has whose name ends in an asterisk is also written in double quotes, so that it reads
/// differently from a partial keyword marked with the asterisk.
fn entered_text(chips: &[Chip]) -> String {
    chips
        .iter()
        .map(|c| {
            let in_quotes = || format!("\"{}\"", c.path.replace('"', "\"\""));
            let held = c.path.contains([',', '\n', '"', '>', '<']);
            if !c.on_all() && held {
                format!("{}*", in_quotes())
            } else if !c.on_all() {
                format!("{}*", c.path)
            } else if held || c.path.ends_with('*') {
                in_quotes()
            } else {
                c.path.clone()
            }
        })
        .collect::<Vec<_>>()
        .join(", ")
}

/// The name inside `token` when it is in double quotes, each double quote inside it written twice
/// (a single one inside means it is not).
fn quoted(token: &str) -> Option<String> {
    let inside = token.strip_prefix('"')?.strip_suffix('"')?;
    let mut name = String::with_capacity(inside.len());
    let mut chars = inside.chars();
    while let Some(ch) = chars.next() {
        if ch == '"' && chars.next() != Some('"') {
            return None;
        }
        name.push(ch);
    }
    Some(name)
}

/// What an edit of the Enter Keywords text gives to and takes off the selected photos.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct Entered {
    /// Keywords for every selected photo.
    pub add: Vec<String>,
    /// Keywords taken off every selected photo.
    pub remove: Vec<String>,
}

impl Entered {
    /// The edit changes no photo.
    pub fn is_empty(&self) -> bool {
        self.add.is_empty() && self.remove.is_empty()
    }
}

/// Why an Enter Keywords text is refused.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Refused {
    /// An asterisk after a name that is no keyword only some of the photos have: the name as typed.
    Asterisk(String),
    /// A name several keywords have.
    Several(SeveralKeywords),
}

/// The names in the Enter Keywords `text`, trimmed: the text split at commas and new lines, except
/// where a name opened with a double quote closes with one (the next piece holding a double quote
/// not written twice ends with it, or with it and an asterisk), only commas lie between or the
/// name spells a keyword of `start` the text has not named yet, and each double quote inside is
/// written twice; or where pieces joined by their separators spell a keyword of `start` whose name
/// holds a comma or a new line (with or without its asterisk or its quotes) that the text has not
/// named yet, unless each of those pieces is a keyword of `start` by itself. Either stays one name.
fn entered_names<'a>(start: &[Chip], text: &'a str) -> Vec<&'a str> {
    use lightcraft_catalog::keywords::{clean, same};
    let is_separator = |ch: char| ch == ',' || ch == '\n';
    let spells = |s: &str, c: &Chip| {
        let marked = s.strip_suffix('*');
        let inside = [quoted(s), marked.and_then(quoted)];
        // as written, and with `>` and `<` read as hierarchy marks (a name without them reads the same)
        let leveled: Vec<String> = [Some(s), marked].into_iter().flatten().filter(|n| n.contains(['>', '<'])).map(levels).collect();
        [Some(s), marked]
            .into_iter()
            .flatten()
            .chain(inside.iter().flatten().map(String::as_str))
            .chain(leveled.iter().map(String::as_str))
            .any(|n| same(&clean(n), &c.path))
    };
    // a piece holding a double quote that is not one written twice
    let unpaired = |s: &str| s.split(|ch| ch != '"').any(|run| run.len() % 2 == 1);
    // a piece that closes a name in double quotes: it ends with one (before an asterisk or not)
    // that is not one written twice
    let closes = |s: &str| s.strip_suffix('*').unwrap_or(s).chars().rev().take_while(|&ch| ch == '"').count() % 2 == 1;
    // the keywords of `start` the text has named so far
    let mut named = vec![false; start.len()];
    let unnamed = |s: &str, named: &[bool]| start.iter().zip(named).position(|(c, n)| !n && spells(s, c));
    // each piece's byte range in the text
    let mut pieces: Vec<std::ops::Range<usize>> = Vec::new();
    let mut from = 0;
    for piece in text.split(is_separator) {
        pieces.push(from..from + piece.len());
        from += piece.len() + 1;
    }
    let piece = |p: &std::ops::Range<usize>| text.get(p.clone()).unwrap_or_default().trim();
    // how many separators the names of `start` hold, each count once, the most first
    let mut counts: Vec<usize> = start.iter().map(|c| c.path.matches(is_separator).count()).filter(|&n| n > 0).collect();
    counts.sort_unstable_by(|a, b| b.cmp(a));
    counts.dedup();
    let mut names = Vec::new();
    let mut i = 0;
    while let Some(first) = pieces.get(i) {
        // a name in double quotes, up to the piece that closes it (an unclosed one is plain pieces)
        let opened = piece(first).strip_prefix('"').is_some_and(|rest| !closes(rest));
        let quoted_run = opened
            .then(|| {
                pieces
                    .iter()
                    .enumerate()
                    .skip(i + 1)
                    .find(|(_, p)| unpaired(piece(p)))
                    .filter(|(_, p)| closes(piece(p)))
                    .and_then(|(j, p)| Some((j - i, text.get(first.start..p.end)?.trim())))
                    .filter(|&(_, s)| quoted(s.strip_suffix('*').unwrap_or(s)).is_some())
                    .filter(|&(_, s)| !s.contains('\n') || unnamed(s, &named).is_some())
            })
            .flatten();
        // else the most pieces that spell a keyword with separators not named yet, unless each
        // piece is a keyword by itself
        let one_each =
            |from: usize, to: usize| pieces.get(from..=to).is_some_and(|run| run.iter().all(|p| start.iter().any(|c| spells(piece(p), c))));
        let joined = quoted_run.or_else(|| {
            counts.iter().find_map(|&separators| {
                let last = pieces.get(i + separators)?;
                let s = text.get(first.start..last.end)?.trim();
                unnamed(s, &named).filter(|_| !one_each(i, i + separators)).map(|_| (separators, s))
            })
        });
        let (separators, name) = joined.unwrap_or((0, text.get(first.clone()).unwrap_or_default().trim()));
        if let Some(n) = unnamed(name, &named) {
            named[n] = true;
        }
        if !name.is_empty() {
            names.push(name);
        }
        i += separators + 1;
    }
    names
}

/// `name` with `>` and `<` read as hierarchy marks, as `|` is: `animal > dog` and `dog < animal`
/// are both `animal|dog`. The parts between `>` go in order, and the parts between `<` inside each
/// of them go from the last.
pub(super) fn levels(name: &str) -> String {
    name.split('>').flat_map(|part| part.rsplit('<')).collect::<Vec<_>>().join("|")
}

/// Reads the Enter Keywords `text` against `start`, the selection's keywords when the edit began.
/// Keywords are separated by commas or new lines; a name in double quotes holding commas (or new
/// lines, when it is a keyword of `start`), and a keyword of `start` whose name holds a comma
/// written without its quotes, are each read as one name (see `entered_names`). A keyword of
/// `start` left out of the text is taken off every selected photo. A name without an asterisk goes
/// to every selected photo (a keyword of `start` keeps its spelling, and any other name is the
/// keyword `Catalog::resolve_typed` finds or makes; one several keywords have is refused). A keyword only some photos have, still marked with its
/// asterisk, stays on those photos only, the name in double quotes before the asterisk included. A
/// name in double quotes is read as written, an asterisk at its end included, and a double quote
/// written twice inside it is one double quote. A keyword every photo has whose own name ends in an
/// asterisk is also kept when written without its quotes, unless a keyword only some photos have
/// reads the same. An asterisk after any other name is refused.
/// Outside double quotes, `>` and `<` mark a hierarchy as `|` does (see `levels`), unless the name
/// as written is a keyword of `start`.
fn entered(catalog: &Catalog, start: &[Chip], text: &str) -> Result<Entered, Refused> {
    use lightcraft_catalog::keywords::{clean, same};
    let mut kept: Vec<String> = Vec::new();
    let mut add: Vec<String> = Vec::new();
    for token in entered_names(start, text) {
        let literal = quoted(token);
        if let Some(marked) = token.strip_suffix('*').filter(|_| literal.is_none()) {
            let (whole, name) = (clean(token), clean(marked));
            // the name inside the quotes of a marked name in double quotes
            let inner = quoted(marked).map(|n| clean(&n));
            // a marked name without quotes, with `>` and `<` read as hierarchy marks
            let leveled = inner.is_none().then(|| clean(&levels(marked)));
            // a partial keyword marked (as written, else inside its quotes, else as a hierarchy),
            // or else a keyword on every photo named with the asterisk; one not named yet first
            let on_all = |c: &Chip| c.on_all() && same(&c.path, &whole);
            let partial = |c: &Chip, name: &str| !c.on_all() && same(&c.path, name);
            let either = |c: &Chip| [Some(name.as_str()), inner.as_deref(), leveled.as_deref()].into_iter().flatten().any(|n| partial(c, n));
            let fresh = |c: &Chip| !kept.iter().any(|k| same(k, &c.path));
            let found = start
                .iter()
                .find(|c| fresh(c) && partial(c, &name))
                .or_else(|| inner.as_deref().and_then(|n| start.iter().find(|c| fresh(c) && partial(c, n))))
                .or_else(|| leveled.as_deref().and_then(|n| start.iter().find(|c| fresh(c) && partial(c, n))))
                .or_else(|| start.iter().find(|c| fresh(c) && on_all(c)))
                .or_else(|| start.iter().find(|c| either(c) || on_all(c)))
                .ok_or_else(|| Refused::Asterisk(token.to_string()))?;
            kept.push(found.path.clone());
            continue;
        }
        let written = literal.as_deref().unwrap_or(token);
        let typed = clean(written);
        // a name without quotes, with `>` and `<` read as hierarchy marks
        let path = if literal.is_some() { written.to_string() } else { levels(written) };
        let leveled = clean(&path);
        let (name, on_all) = match start.iter().find(|c| same(&c.path, &typed)).or_else(|| start.iter().find(|c| same(&c.path, &leveled))) {
            Some(c) => (c.path.clone(), c.on_all()),
            None if typed.ends_with('*') => return Err(Refused::Asterisk(token.to_string())),
            None => {
                let k = catalog.resolve_typed(&path).one().map_err(Refused::Several)?;
                // (it can be one the photos have, typed by its own name)
                start.iter().find(|c| same(&c.path, &k)).map_or((k, false), |c| (c.path.clone(), c.on_all()))
            }
        };
        if name.is_empty() {
            continue;
        }
        if !on_all && !add.iter().any(|a| same(a, &name)) {
            add.push(name.clone());
        }
        kept.push(name);
    }
    let remove = start.iter().filter(|c| !kept.iter().any(|k| same(k, &c.path))).map(|c| c.path.clone()).collect();
    Ok(Entered { add, remove })
}

#[cfg(test)]
mod tests {
    use lightcraft_catalog::Op;

    use super::super::model::chips;
    use super::super::tests_library::library;
    use super::*;

    fn edit(add: &[&str], remove: &[&str]) -> Entered {
        Entered { add: add.iter().map(|s| s.to_string()).collect(), remove: remove.iter().map(|s| s.to_string()).collect() }
    }

    /// The Enter Keywords text is the selection's keywords with their paths, commas between them, and
    /// an asterisk after one only some of the selected photos have; left as it is, it changes nothing.
    #[test]
    fn the_entered_text_is_the_selections_keywords() {
        let (c, ids) = library(&[&["Places|Lisbon", "beach"], &["beach"]]);
        let start = chips(&c, &ids);
        let text = entered_text(&start);
        assert_eq!(text, "beach, Places|Lisbon*");
        assert_eq!(entered(&c, &start, &text), Ok(Entered::default()));
        assert_eq!(entered(&c, &start, " beach ,\nPlaces | Lisbon * "), Ok(Entered::default()), "spaces and new lines");
        assert_eq!(entered(&c, &start, "BEACH, places|lisbon*"), Ok(Entered::default()), "another case is the same keyword");
        assert_eq!(entered_text(&[]), "");
    }

    /// A keyword left out of the text is taken off every selected photo; a name typed goes to every
    /// one of them; a partial keyword without its asterisk goes to all of them.
    #[test]
    fn an_edit_adds_and_removes_for_every_selected_photo() {
        let (c, ids) = library(&[&["Places|Lisbon", "beach"], &["beach", "sea"]]);
        let start = chips(&c, &ids);
        assert_eq!(entered(&c, &start, "Places|Lisbon*, sea*"), Ok(edit(&[], &["beach"])));
        assert_eq!(entered(&c, &start, "beach, Places|Lisbon*, sea*, harbor, Places|Porto"), Ok(edit(&["harbor", "Places|Porto"], &[])));
        assert_eq!(entered(&c, &start, "beach, Places|Lisbon, sea*"), Ok(edit(&["Places|Lisbon"], &[])), "made common");
        assert_eq!(entered(&c, &start, "beach, harbor, HARBOR"), Ok(edit(&["harbor"], &["Places|Lisbon", "sea"])), "named once");
        assert_eq!(entered(&c, &start, ""), Ok(edit(&[], &["beach", "Places|Lisbon", "sea"])), "an empty box clears them");
        assert_eq!(entered(&c, &start, " , | ,"), Ok(edit(&[], &["beach", "Places|Lisbon", "sea"])), "nothing but separators");
    }

    /// Containing keywords and synonyms are not part of the text: they stay derived, and an edit
    /// never assigns them.
    #[test]
    fn containing_keywords_and_synonyms_stay_out_of_the_text() {
        use lightcraft_catalog::keywords::KeywordInfo;
        let (mut c, ids) = library(&[&["Places|Lisbon"]]);
        c.apply(Op::SetKeyword {
            path: "Places|Lisbon".into(),
            info: Some(KeywordInfo { synonyms: vec!["Lisboa".into()], ..KeywordInfo::default() }),
        })
        .unwrap();
        let start = chips(&c, &ids);
        assert_eq!(entered_text(&start), "Places|Lisbon");
        assert_eq!(entered(&c, &start, &entered_text(&start)), Ok(Entered::default()));
    }

    /// An asterisk marks a keyword only some photos have; after any other name it is refused, and the
    /// error names what was typed.
    #[test]
    fn an_asterisk_after_another_name_is_refused() {
        let (c, ids) = library(&[&["beach", "sea"], &["beach"]]);
        let start = chips(&c, &ids);
        assert_eq!(entered(&c, &start, "beach*, sea*"), Err(Refused::Asterisk("beach*".to_string())), "every photo has beach");
        assert_eq!(entered(&c, &start, "beach, sea*, harbor*"), Err(Refused::Asterisk("harbor*".to_string())), "a new name");
        assert_eq!(entered(&c, &start, "beach, *"), Err(Refused::Asterisk("*".to_string())));
    }

    /// A keyword whose name holds a comma is one name in the text: left as it is, it changes
    /// nothing, and it can be marked, made common or taken off like any other.
    #[test]
    fn a_keyword_with_a_comma_is_one_name() {
        let (c, ids) = library(&[&["Places|Paris, France", "beach", "Lyon, Rhône, France"], &["beach"]]);
        let start = chips(&c, &ids);
        let text = entered_text(&start);
        assert_eq!(text, "beach, \"Lyon, Rhône, France\"*, \"Places|Paris, France\"*");
        assert_eq!(entered(&c, &start, &text), Ok(Entered::default()));
        assert_eq!(entered(&c, &start, "beach, \"Places|Paris, France\""), Ok(edit(&["Places|Paris, France"], &["Lyon, Rhône, France"])));
        assert_eq!(entered(&c, &start, "beach,\nPlaces | Paris, France * , Lyon, Rhône, France*"), Ok(Entered::default()));
        assert_eq!(entered(&c, &start, "beach, Places|Paris, France"), Ok(edit(&["Places|Paris, France"], &["Lyon, Rhône, France"])));
        assert_eq!(entered(&c, &start, "Paris, France"), Ok(edit(&["Paris", "France"], &["beach", "Lyon, Rhône, France", "Places|Paris, France"])));
        let (c, ids) = library(&[&["Paris, France"]]);
        let start = chips(&c, &ids);
        assert_eq!(entered(&c, &start, &entered_text(&start)), Ok(Entered::default()), "on every photo");
        // beside keywords named by its pieces, a name with a comma is the quoted one only
        let (c, ids) = library(&[&["a", "b", "a, b"]]);
        let start = chips(&c, &ids);
        assert_eq!(entered_text(&start), "a, \"a, b\", b");
        assert_eq!(entered(&c, &start, &entered_text(&start)), Ok(Entered::default()));
        assert_eq!(entered(&c, &start, "b, \"a, b\", a"), Ok(Entered::default()), "reordered");
        assert_eq!(entered(&c, &start, "a, b"), Ok(edit(&[], &["a, b"])), "its entry deleted");
        assert_eq!(entered(&c, &start, "a, b, a, b"), Ok(edit(&[], &["a, b"])));
        assert_eq!(entered(&c, &start, "\"a, b\", a"), Ok(edit(&[], &["b"])));
        // the same when it is a partial keyword
        let (c, ids) = library(&[&["a", "b", "a, b"], &["a", "b"]]);
        let start = chips(&c, &ids);
        assert_eq!(entered_text(&start), "a, \"a, b\"*, b");
        assert_eq!(entered(&c, &start, &entered_text(&start)), Ok(Entered::default()));
        assert_eq!(entered(&c, &start, "a, b"), Ok(edit(&[], &["a, b"])), "its entry deleted");
        assert_eq!(entered(&c, &start, "a, b, \"a, b\""), Ok(edit(&["a, b"], &[])), "made common");
    }

    /// A name in double quotes holding a comma is read as one name, whether the selection, the
    /// library or neither has it; an unclosed quote leaves the pieces apart.
    #[test]
    fn a_quoted_name_with_a_comma_is_one_name() {
        let (c, ids) = library(&[&["beach"], &["beach"], &["Places|Rome, Italy"]]);
        let start = chips(&c, &ids[..2]);
        assert_eq!(entered(&c, &start, "beach, \"Paris, France\""), Ok(edit(&["Paris, France"], &[])), "a new name");
        assert_eq!(entered(&c, &start, " \"Places|Rome, Italy\" ,beach"), Ok(edit(&["Places|Rome, Italy"], &[])), "in the library");
        assert_eq!(entered(&c, &start, "\"a, b, c\""), Ok(edit(&["a, b, c"], &["beach"])));
        assert_eq!(entered(&c, &start, "beach, \"Paris, France"), Ok(edit(&["\"Paris", "France"], &[])), "unclosed");
        assert_eq!(entered(&c, &start, "\"Paris\nFrance\", beach"), Ok(edit(&["\"Paris", "France\""], &[])), "not across a new line");
    }

    /// A keyword whose name holds a new line is read as one name, as one holding a comma is.
    #[test]
    fn a_keyword_with_a_line_break_is_one_name() {
        let (c, ids) = library(&[&["a\nb", "beach", "x,\ny"], &["beach"]]);
        let start = chips(&c, &ids);
        let text = entered_text(&start);
        assert_eq!(text, "\"a\nb\"*, beach, \"x,\ny\"*");
        assert_eq!(entered(&c, &start, &text), Ok(Entered::default()));
        assert_eq!(entered(&c, &start, "beach, a\nb"), Ok(edit(&["a\nb"], &["x,\ny"])));
        assert_eq!(entered(&c, &start, "beach\na"), Ok(edit(&["a"], &["a\nb", "x,\ny"])));
        let (c, ids) = library(&[&["a\nb"]]);
        let start = chips(&c, &ids);
        assert_eq!(entered(&c, &start, &entered_text(&start)), Ok(Entered::default()), "on every photo");
    }

    /// A keyword on every photo whose own name ends in an asterisk is written in quotes and kept when
    /// the text is left as it is; one only some photos have is marked with a second asterisk.
    #[test]
    fn a_keyword_ending_in_an_asterisk_is_kept() {
        let (c, ids) = library(&[&["star*", "beach", "sea*"], &["star*", "beach"]]);
        let start = chips(&c, &ids);
        let text = entered_text(&start);
        assert_eq!(text, "beach, sea**, \"star*\"");
        assert_eq!(entered(&c, &start, &text), Ok(Entered::default()));
        assert_eq!(entered(&c, &start, "beach, star*"), Ok(edit(&[], &["sea*"])), "without its quotes");
        assert_eq!(entered(&c, &start, "beach, \"sea*\", \"star*\""), Ok(edit(&["sea*"], &[])), "a quoted partial goes to all");
        assert_eq!(entered(&c, &start, "beach, \"harbor*\""), Err(Refused::Asterisk("\"harbor*\"".to_string())), "a new name with an asterisk");
        // a partial `star` beside a common `star*`: each reads differently, and either can go
        let (c, ids) = library(&[&["star*", "star"], &["star*"]]);
        let start = chips(&c, &ids);
        assert_eq!(entered_text(&start), "star*, \"star*\"");
        assert_eq!(entered(&c, &start, &entered_text(&start)), Ok(Entered::default()));
        assert_eq!(entered(&c, &start, "\"star*\""), Ok(edit(&[], &["star"])));
        assert_eq!(entered(&c, &start, "star*"), Ok(edit(&[], &["star*"])));
        // a keyword every photo has that is itself in quotes keeps them
        let (c, ids) = library(&[&["\"quoted\""]]);
        let start = chips(&c, &ids);
        assert_eq!(entered_text(&start), "\"\"\"quoted\"\"\"");
        assert_eq!(entered(&c, &start, &entered_text(&start)), Ok(Entered::default()));
    }

    /// A keyword whose name holds a double quote is written in double quotes with that one written
    /// twice, so that the text left as it is changes nothing, beside keywords spelled like its pieces
    /// too.
    #[test]
    fn a_keyword_with_a_double_quote_reads_back() {
        let sets: [&[&str]; 6] = [
            &["a", "b\"", "a\", b"],
            &["a", "b\"", "a\"", "b"],
            &["a\", b"],
            &["\"b", "c\""],
            &["\"quoted\"", "say \"hi\", there", "\"a, b"],
            &["x", "a\"\"b"],
        ];
        for set in sets {
            let (c, ids) = library(&[set]);
            let start = chips(&c, &ids);
            assert_eq!(entered(&c, &start, &entered_text(&start)), Ok(Entered::default()), "{set:?} on every photo: {}", entered_text(&start));
            // each one only some photos have
            let (c, ids) = library(&[set, &["x"]]);
            let start = chips(&c, &ids);
            assert_eq!(entered(&c, &start, &entered_text(&start)), Ok(Entered::default()), "{set:?} partial: {}", entered_text(&start));
        }
        let (c, ids) = library(&[&["a", "b\"", "a\", b"]]);
        let start = chips(&c, &ids);
        assert_eq!(entered_text(&start), "a, \"a\"\", b\", \"b\"\"\"");
        assert_eq!(entered(&c, &start, "a, \"b\"\"\""), Ok(edit(&[], &["a\", b"])), "its entry deleted");
        assert_eq!(entered(&c, &start, "a, b\""), Ok(edit(&[], &["a\", b"])), "written without its quotes");
    }

    /// A name typed alone is the keyword called so, one the photos have included; a name several keywords have is
    /// refused, with their paths.
    #[test]
    fn a_name_typed_alone_is_the_keyword_called_so() {
        let (c, ids) = library(&[&["Places|Italy|Rome", "beach"], &["beach"], &["Trips|Oslo", "Food|Ostia", "Trips|Ostia"]]);
        let start = chips(&c, &ids[..2]);
        assert_eq!(entered(&c, &start, "beach, Places|Italy|Rome*, OSLO"), Ok(edit(&["Trips|Oslo"], &[])));
        assert_eq!(entered(&c, &start, "beach, rome"), Ok(edit(&["Places|Italy|Rome"], &[])), "made common");
        assert_eq!(entered(&c, &chips(&c, &ids[..1]), "beach, rome"), Ok(Entered::default()), "neither taken off nor given again");
        let Err(Refused::Several(e)) = entered(&c, &start, "beach, ostia") else { panic!("refused") };
        assert_eq!(e.paths, ["Food|Ostia", "Trips|Ostia"]);
    }

    /// A new name goes inside the default parent, as one typed in the Add keyword box does.
    #[test]
    fn a_new_name_goes_inside_the_default_parent() {
        use lightcraft_catalog::keywords::KeywordInfo;
        let (mut c, ids) = library(&[&["beach"]]);
        c.apply(Op::SetKeyword { path: "Inbox".into(), info: Some(KeywordInfo { new_keywords_inside: true, ..KeywordInfo::default() }) }).unwrap();
        let start = chips(&c, &ids);
        assert_eq!(entered(&c, &start, "beach, harbor"), Ok(edit(&["Inbox|harbor"], &[])));
    }

    /// `>` and `<` mark a hierarchy as `|` does: `animal > dog` and `dog < animal` are both
    /// `animal|dog`, for a new name, a keyword of the selection and one marked with its asterisk. A
    /// keyword whose own name holds one of them, and a name in double quotes, are read as written.
    #[test]
    fn a_hierarchy_is_written_with_greater_or_less_than() {
        let (c, ids) = library(&[&["beach", "Places|Lisbon"], &["beach"]]);
        let start = chips(&c, &ids);
        assert_eq!(entered(&c, &start, "beach, Places|Lisbon*, animal > dog, cat < animal"), Ok(edit(&["animal|dog", "animal|cat"], &[])));
        assert_eq!(entered(&c, &start, "beach, Places > Lisbon*"), Ok(Entered::default()), "a partial keyword marked");
        assert_eq!(entered(&c, &start, "beach, Lisbon < Places*"), Ok(Entered::default()));
        assert_eq!(entered(&c, &start, "beach, Places > Lisbon"), Ok(edit(&["Places|Lisbon"], &[])), "made common");
        assert_eq!(entered(&c, &start, "beach, a > b > c, z < y < x"), Ok(edit(&["a|b|c", "x|y|z"], &["Places|Lisbon"])), "deeper levels");
        assert_eq!(entered(&c, &start, "beach, \"a > b\""), Ok(edit(&["a > b"], &["Places|Lisbon"])), "in quotes, as written");
        assert_eq!(entered(&c, &start, "beach, Places|Lisbon*, animal >"), Ok(edit(&["animal"], &[])), "an empty level after a mark");
        assert_eq!(entered(&c, &start, "beach, Places|Lisbon*, < animal"), Ok(edit(&["animal"], &[])), "an empty level before a mark");
        // a keyword whose name holds a comma is one name written with `>` too
        let (c, ids) = library(&[&["Places|Paris, France", "beach"], &["beach"]]);
        let start = chips(&c, &ids);
        assert_eq!(entered(&c, &start, "beach, Places > Paris, France*"), Ok(Entered::default()));
        assert_eq!(entered(&c, &start, "beach, Places > Paris, France"), Ok(edit(&["Places|Paris, France"], &[])));
        let (c, ids) = library(&[&["x>y"], &["beach"]]);
        let start = chips(&c, &ids);
        assert_eq!(entered(&c, &start, &entered_text(&start)), Ok(Entered::default()), "a name holding > reads back");
        assert_eq!(entered(&c, &start, "x>y, beach*"), Ok(edit(&["x>y"], &[])), "made common as written");
        // the text of a keyword holding `>` or `<`, pasted into the box of photos without it
        let (c, ids) = library(&[&["x>y", "y<z"], &["beach"]]);
        let text = entered_text(&chips(&c, &ids[..1]));
        assert_eq!(text, "\"x>y\", \"y<z\"");
        let other = chips(&c, &ids[1..]);
        assert_eq!(entered(&c, &other, &format!("beach, {text}")), Ok(edit(&["x>y", "y<z"], &[])), "read as written in another selection");
    }
}
