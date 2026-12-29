//! Edit as Text: the selection's keywords as one text, in place of the capsules while it is open, and how that text is
//! read. The names in Made with are no part of it, so the text never takes one off.
//!
//! The box is open while [`EnterEdit`] is kept. Return, Done, Tab and a click elsewhere apply the text and close it, and
//! only Esc gives it up. [`edit_box`] does that while the box is drawn, and [`settle_text_edit`] when it is not: its panel
//! hidden or folded, or other photos selected. [`apply_text_before_leaving`] applies it before the window or the library
//! closes.

use craft::behavior::Proposal;
use craft::ui::buttons::Button;
use craft::ui::contract::{Props as _, Show as _};
use craft::ui::display::Shade;
use craft::ui::primitives::IconSpec;
use craft::ui::runtime::focus::{FocusTarget, request};
use craft::ui::runtime::overlay;
use craft::ui::style::TypeRole;
use egui::{RichText, vec2};
use lightcraft_catalog::keywords::SeveralKeywords;
use lightcraft_catalog::{Catalog, PhotoId};
use serde_json::json;

use super::model::Chip;
use super::note;
use crate::LightcraftApp;
use crate::icons::Icon;
use crate::panels::detail::host::IconGlyph;
use crate::panels::scroll_focus::{focus_by_keys, reveal_requested};
use crate::state::FOCUS_KEYWORDS_PASSES;
use crate::theme::Tokens;
use crate::widgets::{measuring, text_button};

/// The open box: its text, and the selection it was opened on. The selection-sized parts are shared, so they are not
/// copied on every frame.
#[derive(Clone)]
struct EnterEdit {
    text: String,
    /// The text was changed. Until then it follows the photos' keywords.
    edited: bool,
    /// The selection's keywords that the text started from (shared with `Caches::made_with`).
    start: std::sync::Arc<Vec<Chip>>,
    /// The photos the edit is for (`photo.setMeta` `ids`).
    ids: std::sync::Arc<[u64]>,
    /// The selection the box was opened on (`key_of`).
    selection: u64,
    /// [`LightcraftApp::selection_changes`] when it opened: the same photos selected again after others are another
    /// selection.
    changes: u64,
    /// The library it was opened in ([`lightcraft_engine::Session::library_generation`]): photo ids are a library's own,
    /// so the same ids in another library are other photos.
    library: u64,
    /// Why the text as it is was refused: the box stays open with it, to be put right.
    refused: Option<String>,
    /// Closing the window or the library was stopped once for the text as it is: the next try gives it up.
    stopped: bool,
    /// The field has had the cursor. Until then the box asks for it.
    begun: bool,
    /// The mouse was pressed elsewhere since the field was last worked in.
    left: bool,
    /// The frame that last drew the box.
    drawn: u64,
}

impl EnterEdit {
    /// Whether the box was opened on `selection` (`key_of`) in the open library, with no other selection since.
    fn is_for(&self, app: &mut LightcraftApp, selection: u64) -> bool {
        self.selection == selection && self.changes == app.selection_changes() && self.library == app.session.library_generation()
    }

    /// Applies the text to the photos the box was opened on, as one undo step. A text that changes nothing is applied, and
    /// so is one saved in memory but not written to disk, which is said. The reason for a refusal is kept too.
    fn try_apply(&mut self, app: &mut LightcraftApp, ctx: &egui::Context) -> Result<(), String> {
        let refused = match entered(&app.session.catalog, &self.start, &self.text) {
            Ok(change) if change.is_empty() => return Ok(()),
            Ok(change) => {
                let params = json!({"ids": &*self.ids, "addKeywords": change.add, "removeKeywords": change.remove});
                match app.run_typed("photo.setMeta", params) {
                    Ok(_) => return Ok(()),
                    Err(e) if e.kind == crate::ErrorKind::NotSaved => {
                        app.toast_error(ctx, e.message);
                        return Ok(());
                    }
                    Err(e) => e.message,
                }
            }
            Err(Refused::Asterisk(name)) => crate::i18n::tr_format!("A keyword name can't end with an asterisk: “{name}”", name = name),
            Err(Refused::Several(e)) => super::several(&e),
        };
        self.refused = Some(refused.clone());
        self.left = false;
        Err(refused)
    }

    /// [`Self::try_apply`], which says a refusal. Whether the text was applied.
    fn apply(&mut self, app: &mut LightcraftApp, ctx: &egui::Context) -> bool {
        self.try_apply(app, ctx).map_err(|refused| app.toast_error(ctx, refused)).is_ok()
    }
}

/// The box's field.
pub(super) const ENTER_FIELD: &str = "field:enterKeywords";

/// Where the open box is kept between frames.
fn enter_id() -> egui::Id {
    egui::Id::unique("kw-enter")
}

fn button_id() -> egui::Id {
    egui::Id::unique("keyword-edit-text")
}

/// The pass in which the box closed with the focus to go to the button.
fn to_button_key() -> egui::Id {
    egui::Id::unique("keyword-edit-text-closed")
}

/// Whether the box is open, in place of the capsules.
pub(super) fn is_open(ctx: &egui::Context) -> bool {
    ctx.data(|d| d.get_temp::<EnterEdit>(enter_id())).is_some()
}

/// Closes the box, and gives up the cursor in its field.
fn close(ctx: &egui::Context) {
    crate::text_field::blur(ctx, ENTER_FIELD);
    ctx.data_mut(|d| d.remove::<EnterEdit>(enter_id()));
    ctx.request_repaint();
}

/// Closes the box after a key or Done ended it. The focus goes back to the button for someone who works with the keyboard;
/// after a click in the box the keys go to the photos.
fn close_by_hand(ctx: &egui::Context) {
    close(ctx);
    if focus_by_keys(ctx) {
        let pass = ctx.cumulative_pass_nr();
        ctx.data_mut(|d| d.insert_temp(to_button_key(), pass));
    }
}

/// The end of a pass: an open box that was not drawn (its panel hidden or folded) is left, and one whose photos are no
/// longer the selection closes, whether it is drawn or not. Either way the text is applied to the photos it was opened on.
/// A refused one waits for the box to be shown again. When its photos are no longer the selection it is tried once more, and
/// the reason it is refused is said again as the box goes. With another library open the text is given up: its photos are
/// not there.
pub(crate) fn settle_text_edit(app: &mut LightcraftApp, ctx: &egui::Context) {
    // (a pass to be drawn again may leave the panel out, and an offscreen frame has only a copy of the box)
    if app.drawing_offscreen || ctx.will_discard() {
        return;
    }
    let Some(mut edit) = ctx.data(|d| d.get_temp::<EnterEdit>(enter_id())) else { return };
    let selection = crate::key_of(app.session.selected());
    let others = !edit.is_for(app, selection);
    let hidden = edit.drawn != ctx.cumulative_frame_nr();
    if !others && (!hidden || edit.refused.is_some()) {
        return;
    }
    let gone = edit.library != app.session.library_generation();
    let done = gone || edit.apply(app, ctx);
    close(ctx);
    if !done && !others {
        ctx.data_mut(|d| d.insert_temp(enter_id(), edit));
    }
}

/// The window or the library is about to close: applies the text of an open box. A refused one is the `Err`, for the caller
/// to say and to stay open; the next try with the same text gives it up.
pub(crate) fn apply_text_before_leaving(app: &mut LightcraftApp, ctx: &egui::Context) -> Result<(), String> {
    let Some(mut edit) = ctx.data(|d| d.get_temp::<EnterEdit>(enter_id())) else { return Ok(()) };
    if edit.stopped || edit.library != app.session.library_generation() {
        return Ok(());
    }
    let applied = edit.try_apply(app, ctx);
    if applied.is_ok() {
        close(ctx);
    } else {
        edit.stopped = true;
        ctx.data_mut(|d| d.insert_temp(enter_id(), edit));
        ctx.request_repaint();
    }
    applied
}

/// Esc with the cursor in no field, while a refused text is on show: gives the edit up, as Esc in its field does. A click
/// elsewhere or Tab has taken the cursor from the field then. Whether it did.
pub(crate) fn give_up_refused_text(ctx: &egui::Context) -> bool {
    let shown = |edit: &EnterEdit| edit.refused.is_some() && edit.drawn.saturating_add(1) >= ctx.cumulative_frame_nr();
    if !ctx.data(|d| d.get_temp::<EnterEdit>(enter_id())).is_some_and(|edit| shown(&edit)) {
        return false;
    }
    crate::shortcuts::use_up_held_keys(ctx);
    close_by_hand(ctx);
    true
}

/// The button Edit as Text, which opens the box on the keywords of `selection`.
pub(super) fn open_button(app: &mut LightcraftApp, ui: &mut egui::Ui, selection: &[PhotoId]) {
    let glyph = IconGlyph(Icon::Pencil);
    let button = || Button::new(crate::i18n::tr("Edit as Text").to_owned()).id(button_id()).icon(IconSpec::glyph(&glyph));
    let width = button().measure_in(ui, Proposal::Ideal).x.ceil().min(ui.available_width());
    let (_, rect) = ui.allocate_space(vec2(width, 24.0));
    if measuring(ui) {
        return;
    }
    let shown = button().show_at(ui, rect);
    crate::widgets::register_response("button:keywordEditText", rect, &shown.response);
    let ctx = ui.ctx();
    let pass = ctx.cumulative_pass_nr();
    let closed = ctx.data_mut(|d| d.remove_temp::<u64>(to_button_key()));
    if closed.is_some_and(|at| pass <= at.saturating_add(FOCUS_KEYWORDS_PASSES)) {
        request(ctx, FocusTarget::Id(button_id()));
        reveal_requested(ctx, button_id());
    }
    if !shown.clicked() || !super::mouse::once(&shown.response) {
        return;
    }
    let start = std::sync::Arc::clone(&app.caches.made_with(&app.session.catalog, selection).own);
    let mut seen = std::collections::HashSet::new();
    let edit = EnterEdit {
        text: entered_text(&start),
        edited: false,
        start,
        ids: selection.iter().filter(|id| seen.insert(**id)).map(|id| id.0).collect(),
        selection: crate::key_of(selection),
        changes: app.selection_changes(),
        library: app.session.library_generation(),
        refused: None,
        stopped: false,
        begun: false,
        left: false,
        drawn: ctx.cumulative_frame_nr(),
    };
    // (held, the key that pressed the button would go on to type in the field, or apply it)
    crate::shortcuts::use_up_held_keys(ctx);
    ctx.data_mut(|d| d.insert_temp(enter_id(), edit));
    ctx.request_repaint();
}

/// Return with the cursor in the field, taken out of its input: it applies the text. Shift+Return and a pasted line break
/// stay, and separate keywords as a comma does.
fn take_return(ui: &egui::Ui) -> bool {
    let plain = |e: &egui::Event| matches!(e, egui::Event::Key { key: egui::Key::Enter, pressed: true, modifiers, .. } if modifiers.is_none());
    crate::text_field::focused(ui.ctx(), ENTER_FIELD)
        && ui.input_mut(|i| {
            let found = i.events.iter().any(plain);
            i.events.retain(|e| !plain(e));
            found
        })
}

/// What was done in the box in this pass.
struct Did {
    returned: bool,
    done: bool,
    cancelled: bool,
    /// Tab went on from the field.
    tabbed: bool,
    editing: bool,
}

/// The box: the keywords of `selection` as text, separated by commas, one only some of the photos have marked with an
/// asterisk; what the marks mean; why the text was refused; and Done.
///
/// A click elsewhere applies the text once the click has reached its target and can no longer become a double-click.
/// Closing the box moves what is under it, and applying the text changes what the rows there do, so neither happens under
/// a pressed button or between the two presses of a double-click.
pub(super) fn edit_box(app: &mut LightcraftApp, ui: &mut egui::Ui, selection: &[PhotoId]) {
    let Some(mut edit) = ui.data(|d| d.get_temp::<EnterEdit>(enter_id())) else { return };
    // (a box of other photos is only drawn: the end of the pass closes it; so is the copy in an offscreen frame, which has
    // no cursor in it)
    let live = !measuring(ui) && !app.drawing_offscreen && edit.is_for(app, crate::key_of(selection));
    if live && !edit.edited {
        let now = std::sync::Arc::clone(&app.caches.made_with(&app.session.catalog, selection).own);
        if !std::sync::Arc::ptr_eq(&now, &edit.start) {
            edit.text = entered_text(&now);
            edit.start = now;
        }
    }
    let photos = app.caches.selected_photos(&app.session.catalog, selection);
    let did = draw(ui, &mut edit, photos, live);
    if !live {
        return;
    }
    let ctx = ui.ctx().clone();
    if did.cancelled {
        crate::shortcuts::use_up_held_keys(&ctx);
        close_by_hand(&ctx);
        return;
    }
    edit.begun |= did.editing;
    let by_hand = did.returned || did.done;
    if by_hand || (edit.refused.is_none() && edit.begun && (edit.left || !did.editing) && mouse_is_done(&ctx, edit.left)) {
        let applied = edit.apply(app, &ctx);
        if by_hand {
            crate::shortcuts::use_up_held_keys(&ctx);
        } else {
            // (the click elsewhere closes the box, or shows why not, only now)
            super::hold::still_clicked(&ctx);
        }
        if applied && (by_hand || did.tabbed) {
            // (Tab went to Done, which closes with the box: it goes on from the button in its place)
            close_by_hand(&ctx);
            return;
        } else if applied {
            close(&ctx);
            return;
        } else if by_hand {
            crate::text_field::focus(&ctx, ENTER_FIELD);
        }
        ctx.request_repaint();
    }
    edit.drawn = ctx.cumulative_frame_nr();
    ctx.data_mut(|d| d.insert_temp(enter_id(), edit));
}

/// Whether no mouse button is down, nor went up in this pass; one that did gets another pass. After a click elsewhere
/// (`clicked`) also whether the time for the second press of a double-click is over.
fn mouse_is_done(ctx: &egui::Context, clicked: bool) -> bool {
    let (down, moved) = ctx.input(|i| (i.pointer.any_down(), i.pointer.any_pressed() || i.pointer.any_released()));
    if moved {
        ctx.request_repaint();
    }
    if down || moved {
        return false;
    }
    let double = ctx.options(|o| o.input_options.max_double_click_delay);
    let left = double - f64::from(ctx.input(|i| i.pointer.time_since_last_click()));
    if clicked && left > 0.0 {
        ctx.request_repaint_after(std::time::Duration::try_from_secs_f64(left).unwrap_or_default());
        return false;
    }
    true
}

/// Draws the box of `edit`, which is for so many `photos`, and takes its keys when it is `live`.
fn draw(ui: &mut egui::Ui, edit: &mut EnterEdit, photos: usize, live: bool) -> Did {
    let gap = craft::ui::runtime::env::Env::of(ui).tokens.space.gap;
    let label = match photos {
        1 => crate::i18n::tr("Keywords on this photo, as text").to_owned(),
        n => crate::i18n::tr_format!("Keywords on {n} selected photos, as text", n = n),
    };
    note(ui, label.clone(), TypeRole::Body, Shade::Muted);
    ui.add_space(gap.row);
    let returned = live && take_return(ui);
    let before = edit.text.clone();
    let r = crate::text_field::TextField::multiline(ENTER_FIELD, &mut edit.text)
        .label(label)
        .rows(4)
        .width(f32::INFINITY)
        .begin_edit(live && !edit.begun)
        .show(ui);
    // (an Esc with nothing typed is one the field leaves)
    let cancelled = live
        && (r.cancelled() || {
            let field = crate::text_field::id(ENTER_FIELD);
            crate::shortcuts::take_focused_cancel(ui.ctx(), |rec| rec.stop.id == field || rec.stop.root == field)
        });
    if live {
        if edit.text != before {
            edit.edited = true;
            edit.refused = None;
            edit.stopped = false;
        }
        // (a press on the field's own Cut / Copy / Paste menu is not elsewhere)
        let menu = overlay::any_open(ui.ctx(), overlay::OpenFilter::Keys);
        let pressed = ui.input(|i| i.pointer.any_pressed().then(|| i.pointer.interact_pos()).flatten());
        if let Some(at) = pressed.filter(|_| !menu) {
            edit.left = !r.response.rect.contains(at);
        }
    }
    ui.add_space(gap.row);
    if let Some(why) = &edit.refused {
        let color = Tokens::get(ui.ctx()).caution;
        let font = Tokens::role(ui, TypeRole::Body);
        let shown = ui.add(egui::Label::new(RichText::new(why).color(color).font(font)).wrap());
        if !measuring(ui) {
            crate::widgets::register(ui, "keywordEditTextRefused", shown.rect);
        }
        ui.add_space(gap.row);
    }
    let marks = crate::i18n::tr(
        "Commas separate keywords, | separates levels. A * means only some of the photos have it. Return or Done applies, Esc gives the edit up.",
    );
    note(ui, marks.to_owned(), TypeRole::Caption, Shade::Muted);
    ui.add_space(gap.item);
    let done = text_button(ui, "keywordEditTextDone", "Done", false);
    let done = done.clicked() && super::mouse::once(&done.response);
    Did { returned, done: live && done, cancelled, tabbed: r.tab_forward == Some(true), editing: r.editing }
}

/// The box's text of the selection's keywords `chips`: each keyword's path, with commas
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

/// What an edit of the text gives to and takes off the selected photos.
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

/// Why a text is refused.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Refused {
    /// An asterisk after a name that is no keyword only some of the photos have: the name as typed.
    Asterisk(String),
    /// A name several keywords have.
    Several(SeveralKeywords),
}

/// The names in the box's `text`, trimmed: the text split at commas and new lines, except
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

/// Reads the box's `text` against `start`, the selection's keywords when the edit began.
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

    /// The box's text is the selection's keywords with their paths, commas between them, and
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
