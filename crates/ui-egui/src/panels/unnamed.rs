//! The unnamed faces in the People view: every face nobody has named, as cropped pictures, the likeliest names first, then
//! look-alikes next to each other (once recognition has looked at them), each a tile (`face_tile.rs`) with a name strip below the picture. Click
//! faces to select them (Shift-click selects a range); a click on a strip opens the name box on that tile, which names the
//! selected faces together when the tile is selected, else just that face. A face the named ones recognise carries the
//! name they suggest on its strip.
//!
//! The engine does the looking (`faces.unnamed`) and the naming (`faces.nameFaces`); this draws and selects.

use std::sync::Arc;

use craft::ui::buttons::Button;
use craft::ui::contract::{Props, Show};

use egui::{Align2, Rect, pos2, vec2};
use serde_json::{Value, json};

use super::face_tile::{self, Entry, FaceKey, FaceTile, Gallery, Hover, Listing, TileEvent};
use crate::LightcraftApp;
use crate::held_person::NamedPerson;
use crate::theme::Tokens;
use crate::widgets::register;
use craft::theme::TypeRole;

/// One face of a stack: which photo and region, and its own box.
#[derive(Clone, Debug, PartialEq)]
pub struct StackFace {
    pub photo: u64,
    pub index: usize,
    pub rect: lightcraft_geom::Rect,
    /// The box to show it by (as for a single face: the detector's, when the scan embedded the face).
    pub view: lightcraft_geom::Rect,
}

/// One entry of the list, one tile: an unnamed face (which photo and region, the box to show it by, and a suggested name), or a
/// stack of faces that are virtually certain to be the same person, shown by its representative face (the face fields
/// are the representative's).
#[derive(Clone, Debug, PartialEq)]
pub struct UnnamedFace {
    pub photo: u64,
    pub index: usize,
    /// The face's own box, which only an edit changes: a tile is told apart by it, since `view` changes when the scan
    /// embeds the face.
    pub rect: lightcraft_geom::Rect,
    pub view: lightcraft_geom::Rect,
    pub suggestion: Option<NamedPerson>,
    /// A stack: all its faces, the most typical first (the representative is the first), at least two. Empty for a single face.
    pub stack: Vec<StackFace>,
    /// There is hardly a recognisable face in the box (for a stack, in that of its most typical face): it comes after all others.
    pub last: bool,
}

impl UnnamedFace {
    /// Whether the entry is a stack.
    pub fn is_stack(&self) -> bool {
        !self.stack.is_empty()
    }

    /// How many faces the entry holds: those of the stack, or one.
    pub fn count(&self) -> usize {
        self.stack.len().max(1)
    }

    /// Every face the entry holds, each with its own box and the box to show it by: the faces of the stack, or the face itself.
    pub fn members(&self) -> Vec<StackFace> {
        if self.is_stack() { self.stack.clone() } else { vec![StackFace { photo: self.photo, index: self.index, rect: self.rect, view: self.view }] }
    }

    /// Every face the entry holds, as photo and region.
    pub fn keys(&self) -> Vec<FaceKey> {
        self.members().iter().map(|m| (m.photo, m.index)).collect()
    }
}

/// What `faces.unnamed` said.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Unnamed {
    /// Unnamed faces in the photos the view shows (more than are listed when the list was cut).
    pub total: usize,
    pub faces: Vec<UnnamedFace>,
    /// Some of the faces that suggest nothing were put next to the ones they look like.
    pub look_alike: bool,
    /// Recognition is running.
    pub ready: bool,
    /// The engine is still putting the faces in order (on a thread of its own): the list is the best order it has now.
    pub ordering: bool,
    /// The bar two faces had to reach to stack, as the last finished run had it (none before the first).
    pub stack_bar: Option<f32>,
    /// The list is the final order.
    pub complete: bool,
    /// The order is not final and nothing is working on it: the run was cancelled, died or could not be started.
    pub stopped: bool,
    /// Every stack comes before any single face (the Stacks first switch).
    pub stacks_first: bool,
}

impl Unnamed {
    /// A list that is only a status: its order is not complete (still being worked out, or stopped) and no list was on screen
    /// to keep places in, so the section says so instead of showing tiles that would jump when the order comes in.
    pub fn is_waiting(&self) -> bool {
        !self.complete && self.faces.is_empty() && self.total > 0
    }

    /// The entry the boxes without a clear face start at (`None`: the list has none): from there on every entry is one. An entry
    /// that turned out to be one while it was on the screen keeps its place, so one can lie before that.
    pub fn last_from(&self) -> Option<usize> {
        let from = self.faces.iter().rposition(|f| !f.last).map_or(0, |i| i + 1);
        (from < self.faces.len()).then_some(from)
    }

    /// How many faces the list shows: those in stacks count too.
    pub fn face_count(&self) -> usize {
        self.faces.iter().map(UnnamedFace::count).sum()
    }

    /// Every face of the list, in stacks too.
    pub fn all_keys(&self) -> impl Iterator<Item = FaceKey> + '_ {
        self.faces.iter().flat_map(UnnamedFace::keys)
    }
}

fn rect_of(v: &Value) -> Option<lightcraft_geom::Rect> {
    Some(lightcraft_geom::Rect { x0: v["x0"].as_f64()?, y0: v["y0"].as_f64()?, x1: v["x1"].as_f64()?, y1: v["y1"].as_f64()? })
}

fn face_of(v: &Value) -> Option<UnnamedFace> {
    Some(UnnamedFace {
        photo: v["photo"].as_u64()?,
        index: usize::try_from(v["index"].as_u64()?).ok()?,
        rect: rect_of(&v["rect"]).or_else(|| rect_of(&v["view"]))?,
        view: rect_of(&v["view"]).or_else(|| rect_of(&v["rect"]))?,
        suggestion: NamedPerson::of_answer(&v["suggestion"]),
        stack: stack_faces(&v["stack"]["faces"]),
        last: v["last"] == true,
    })
}

/// The faces of the stack an entry stands for, `faces` as the engine lists them (none when it is a single face, or its stack has fewer
/// than two faces we can read).
pub(super) fn stack_faces(faces: &Value) -> Vec<StackFace> {
    let faces: Vec<StackFace> = faces
        .as_array()
        .map(|a| {
            a.iter()
                .filter_map(|f| {
                    // `[photo, index, x0, y0, x1, y1, view x0, y0, x1, y1]` (the view box is the box when the engine says none)
                    let n = f.as_array()?;
                    let num = |i: usize| n.get(i).and_then(Value::as_f64);
                    let rect = lightcraft_geom::Rect { x0: num(2)?, y0: num(3)?, x1: num(4)?, y1: num(5)? };
                    let view = match (num(6), num(7), num(8), num(9)) {
                        (Some(x0), Some(y0), Some(x1), Some(y1)) => lightcraft_geom::Rect { x0, y0, x1, y1 },
                        _ => rect,
                    };
                    Some(StackFace { photo: n.first()?.as_u64()?, index: usize::try_from(n.get(1)?.as_u64()?).ok()?, rect, view })
                })
                .collect()
        })
        .unwrap_or_default();
    if faces.len() >= 2 { faces } else { Vec::new() }
}

/// The engine's answer as a list (anything that does not make sense is left out).
pub fn parse(v: &Value) -> Unnamed {
    Unnamed {
        total: v["total"].as_u64().map_or(0, |n| usize::try_from(n).unwrap_or(0)),
        faces: v["faces"].as_array().map(|a| a.iter().filter_map(face_of).collect()).unwrap_or_default(),
        look_alike: v["lookAlike"] == true,
        ready: v["ready"] == true,
        ordering: v["ordering"] == true,
        stack_bar: v["stackBar"].as_f64().filter(|b| b.is_finite()).map(|b| b as f32),
        complete: v["complete"] == true,
        stopped: v["stopped"] == true,
        stacks_first: v["stacksFirst"] == true,
    }
}

/// While the scan runs, the list is asked for again at most this often (seconds): every answer starts putting the faces in
/// order again.
const SCAN_REFRESH: f64 = 10.0;

/// What there was to know when the list was asked for.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Asked {
    /// The catalog's revision, and the part of it that was not the scan adding the faces it found.
    revision: u64,
    edits: u64,
    /// How many faces the scan has learned, and whether it is still at it.
    indexed: u64,
    scanning: bool,
    /// Moves when the scan measured how clear a face is.
    qualities: u64,
    /// How many times the engine finished putting the faces in order.
    pub(crate) orders_done: u64,
    /// How many of the orders that come in next are shown at once, even while the scan holds the list back: two after an
    /// edit (or when there was no list yet), since the first may be a run that was going before the edit and the next
    /// the one that includes it; one less for each that came in.
    after_edit: u8,
    at: f64,
}

impl Asked {
    pub fn now(app: &LightcraftApp, at: f64) -> Asked {
        let revision = app.session.catalog.revision;
        Asked {
            revision,
            edits: revision.wrapping_sub(app.caches.faces_scan_revisions),
            indexed: app.caches.faces_indexed,
            scanning: app.caches.faces_pending + app.caches.faces_measuring > 0,
            qualities: app.caches.faces_qualities,
            orders_done: app.caches.faces_orders_done,
            after_edit: 0,
            at,
        }
    }

    /// What [`Asked::after_edit`] is for this ask (made `self`), given the one before it and whether an order is on its way.
    fn shown_at_once(&self, before: Option<&Asked>, ordering: bool) -> u8 {
        match before {
            _ if !ordering => 0,
            Some(then) if then.edits == self.edits => {
                if then.orders_done != self.orders_done {
                    then.after_edit.saturating_sub(1)
                } else {
                    0
                }
            }
            _ => 2,
        }
    }

    /// Out of date whatever happens next (the photos of the view changed without an edit): the list is asked for again, and what is
    /// on the screen is still what the new one keeps its tiles against. (Another source or filter drops the list altogether:
    /// [`super::people::follow_view`].)
    pub fn expire(&mut self) {
        self.edits = u64::MAX;
    }

    /// Whether `list`, asked for then, is to be asked for again `now`: at once after an edit, and when the order came in.
    /// A status ([`Unnamed::is_waiting`]) waits for the order alone: there are no tiles for what the scan finds to join.
    /// What the scan finds waits for [`SCAN_REFRESH`], unless there are no faces on screen yet; an order that comes in
    /// meanwhile waits with it, since asking would start the next one and the scan would have one going all the time.
    fn is_out_of_date(&self, list: &Unnamed, now: &Asked) -> bool {
        let scan_found = self.revision != now.revision || self.indexed != now.indexed || self.qualities != now.qualities;
        if self.edits != now.edits || (self.after_edit > 0 && self.orders_done != now.orders_done) {
            true
        } else if list.is_waiting() {
            self.orders_done != now.orders_done
        } else if scan_found && now.scanning && !list.faces.is_empty() {
            now.at - self.at >= SCAN_REFRESH
        } else {
            scan_found || self.orders_done != now.orders_done
        }
    }
}

/// The subtitle for a non-empty list: it names only the order the list is really in (stacks first when the switch is on and
/// there are stacks, the likeliest names first when any face carries a suggestion (any single face, with stacks first),
/// look-alikes next to each other when some faces have none to go by), then how to use the tiles.
fn order_sentence(list: &Unnamed) -> String {
    let stacks = list.faces.iter().any(UnnamedFace::is_stack);
    let stacks_first = list.stacks_first && stacks;
    // (with stacks first, what is said of the likeliest names is said of the single faces after the stacks)
    let suggested = list.faces.iter().any(|f| f.suggestion.is_some() && !f.last && !(stacks_first && f.is_stack()));
    let lead = match (stacks_first, suggested, list.look_alike) {
        (true, true, true) => crate::i18n::tr(
            "Stacks come first, the biggest first; then single faces, the likeliest names first, then faces that look alike next to each other.",
        ),
        (true, true, false) => crate::i18n::tr("Stacks come first, the biggest first; then single faces, the likeliest names first."),
        (true, false, true) => crate::i18n::tr("Stacks come first, the biggest first; then single faces, those that look alike next to each other."),
        (true, false, false) => crate::i18n::tr("Stacks come first, the biggest first."),
        (false, true, true) => crate::i18n::tr("The likeliest names come first, then faces that look alike are next to each other."),
        (false, true, false) => crate::i18n::tr("The likeliest names come first."),
        (false, false, true) => crate::i18n::tr("Faces that look alike are next to each other."),
        (false, false, false) => "",
    };
    let hint = crate::i18n::tr("Click faces to select them, Shift-click for a range; click the name under a face to name it (or the selected ones).");
    let lead = if lead.is_empty() { String::new() } else { format!("{lead} ") };
    if stacks {
        let stacks = crate::i18n::tr("A tile with a number is a stack of faces that are almost certainly the same person: naming it names them all.");
        format!("{lead}{stacks} {hint}")
    } else {
        format!("{lead}{hint}")
    }
}

/// One cell of the grid: an entry of the list (a face or a stack; an open stack's own cell is its first face), or one of the other
/// faces of a stack that is open (`face` is its number in the stack, 1 and up), which follow the stack's own cell.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cell {
    Entry(usize),
    Member { entry: usize, face: usize },
}

/// Whether the entry is a stack that was opened in place (it holds one of the faces `open` remembers).
pub fn is_open(f: &UnnamedFace, open: &std::collections::HashSet<FaceKey>) -> bool {
    f.is_stack() && f.stack.iter().any(|m| open.contains(&(m.photo, m.index)))
}

/// The cells of the grid, in order: every entry, and after an open stack its faces but the first, which is the stack's own tile (a
/// stack of N faces is N cells when open, one when closed).
pub fn cells(list: &Unnamed, open: &std::collections::HashSet<FaceKey>) -> Vec<Cell> {
    let mut out = Vec::with_capacity(list.faces.len());
    for (i, f) in list.faces.iter().enumerate() {
        out.push(Cell::Entry(i));
        if is_open(f, open) {
            out.extend((1..f.stack.len()).map(|face| Cell::Member { entry: i, face }));
        }
    }
    out
}

/// How the cells lie in the grid, `cols` a row: the boxes without a clear face start a row of their own, under a line that says so.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Rowed {
    pub cols: usize,
    /// The first cell of the boxes without a clear face, when there are any.
    pub split: Option<usize>,
}

impl Rowed {
    pub fn new(list: &Unnamed, cells: &[Cell], cols: usize) -> Rowed {
        let from = list.last_from();
        let split = from.and_then(|from| cells.iter().position(|c| matches!(c, Cell::Entry(i) if *i >= from)));
        Rowed { cols: cols.max(1), split }
    }

    /// The first row of the boxes without a clear face.
    pub fn split_row(&self) -> Option<usize> {
        self.split.map(|s| s.div_ceil(self.cols.max(1)))
    }

    /// The row and column of a cell.
    pub fn place(&self, cell: usize) -> (usize, usize) {
        let cols = self.cols.max(1);
        match (self.split, self.split_row()) {
            (Some(split), Some(row)) if cell >= split => (row + (cell - split) / cols, (cell - split) % cols),
            _ => (cell / cols, cell % cols),
        }
    }

    /// The first cell of a row.
    pub fn first(&self, row: usize) -> usize {
        let cols = self.cols.max(1);
        match (self.split, self.split_row()) {
            (Some(split), Some(start)) if row >= start => split + (row - start) * cols,
            _ => row * cols,
        }
    }

    /// How many rows `cells` cells take.
    pub fn rows(&self, cells: usize) -> usize {
        cells.checked_sub(1).map_or(0, |last| self.place(last).0 + 1)
    }
}

/// What of the list lies on the screen when the cells `first..end` do: how many entries are wholly above them and how many are
/// at least partly in them (an open stack with its faces is one entry).
pub fn shown_cells(cells: &[Cell], first: usize, end: usize) -> Shown {
    let entry_of = |c: &Cell| match c {
        Cell::Entry(i) | Cell::Member { entry: i, .. } => *i,
    };
    let seen = |range: std::ops::Range<usize>| -> std::collections::BTreeSet<usize> {
        cells.get(range.start.min(cells.len())..range.end.min(cells.len())).unwrap_or_default().iter().map(entry_of).collect()
    };
    let above = seen(0..first);
    let on = seen(first..end);
    // (an entry cut by the top edge is in view, not above)
    let above = above.iter().filter(|i| !on.contains(i)).count();
    Shown { above, on_screen: on.len() }
}

/// Open the stack of `f` in place, or close it when it is open.
fn toggle(app: &mut LightcraftApp, f: &UnnamedFace) {
    if is_open(f, &app.ui.unnamed_open) {
        for k in f.keys() {
            app.ui.unnamed_open.remove(&k);
        }
    } else {
        app.ui.unnamed_open.extend(f.keys());
    }
}

/// One of the faces of the open stack `list.faces[entry]` after its first (number `face` in it), in `r`: a face like any single
/// face ([`tile`] draws the first, which is the stack's own tile).
pub fn member_tile(app: &mut LightcraftApp, ui: &mut egui::Ui, (entry, face): (usize, usize), list: &Unnamed, r: Rect, ppp: f32) -> Option<FaceKey> {
    let owner = list.faces.get(entry)?;
    let m = owner.stack.get(face)?;
    face_cell(app, ui, list, Shape { owner, key: (m.photo, m.index), view: m.view, prefix: "unnamed-member", count: 0 }, r, ppp)
}

/// Where the list lies on the screen, as last drawn: how many tiles are wholly above the window and how many are at
/// least partly in it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Shown {
    pub above: usize,
    pub on_screen: usize,
}

/// A face's own box in its photo: what tells a face apart across lists (see [`keep_places_with`]).
type Spot = (u64, [u64; 4]);

fn spot(photo: u64, r: &lightcraft_geom::Rect) -> Spot {
    (photo, [r.x0.to_bits(), r.y0.to_bits(), r.x1.to_bits(), r.y1.to_bits()])
}

/// An entry that left its place in view (named, its box removed), and the entry that came after it then: an undo that brings
/// it back puts it back in that place, before that entry.
#[derive(Clone, Debug, PartialEq)]
pub struct Left {
    faces: Vec<Spot>,
    next: Option<Spot>,
}

/// How many entries that left are remembered for an undo.
const LEFT_KEPT: usize = 200;

/// A new list `new` (the engine's order) as it is put on the screen over `old`, the list shown now, of which `shown` lies
/// on the screen:
/// - the faces at least partly in view keep their places and their order (with what the new list says of them);
/// - when faces in view leave, the faces that followed them in `old` move up into the places freed, those below the window too:
///   the face after the one that left always takes its place, so the next tile is under the pointer that clicked;
/// - the same number of faces as before stays above them;
/// - every other place, above and below, is filled from the new order, leaving out the faces kept in view.
///
/// So a face that left (named, or its box removed) just disappears and the tiles after it move up one place, a face the scan
/// found takes its sorted place out of sight, and what is out of sight is sorted again as confidences change.
pub fn keep_places(old: &Unnamed, new: Unnamed, shown: Shown) -> Unnamed {
    keep_places_with(old, new, shown, &|_| false, &mut Vec::new())
}

/// [`keep_places`], and a stack in view that `held` says is to stay is kept as it is even when the new list lists its faces one
/// by one (what the engine answers between a change to every face of a stack, a rejected suggestion, and the run that stacks
/// them again), provided it lists all of them and no stack of its own.
pub fn keep_places_held(old: &Unnamed, new: Unnamed, shown: Shown, held: &dyn Fn(&UnnamedFace) -> bool) -> Unnamed {
    keep_places_with(old, new, shown, held, &mut Vec::new())
}

/// [`keep_places_held`], remembering in `left` the entries that leave their places in view, and putting an entry that comes back
/// (an undo) in the place it left when the entry that came after it then is kept in view: the screen looks as it did before.
pub fn keep_places_with(old: &Unnamed, new: Unnamed, shown: Shown, held: &dyn Fn(&UnnamedFace) -> bool, left: &mut Vec<Left>) -> Unnamed {
    keep_places_gone(old, new, shown, held, left).0
}

/// Where the entries in view lay in the grid, as last drawn: how its cells lie in rows, and the cell each entry in view starts
/// at (`at[n]` is the entry `above + n` of [`Shown`]; an open stack is several cells, its first is its own).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Grid {
    pub rowed: Rowed,
    pub at: Vec<usize>,
}

impl Grid {
    /// The grid of a list whose entries are one cell each, `cols` a row.
    pub fn plain(shown: Shown, cols: usize) -> Grid {
        Grid { rowed: Rowed { cols, split: None }, at: (shown.above..shown.above + shown.on_screen).collect() }
    }

    /// The grid of the cells `cells`, in rows as `rowed` says, of which `shown` lies on the screen.
    pub fn of_cells(cells: &[Cell], shown: Shown, rowed: Rowed) -> Grid {
        let first: std::collections::HashMap<usize, usize> =
            cells.iter().enumerate().filter_map(|(c, cell)| if let Cell::Entry(i) = cell { Some((*i, c)) } else { None }).collect();
        Grid { rowed, at: (shown.above..shown.above + shown.on_screen).filter_map(|i| first.get(&i).copied()).collect() }
    }
}

/// How the list lies in rows: where the entries in view were (none: not drawn yet, so no row is known) and how many cells an
/// entry takes (an open stack one for each of its faces).
#[derive(Clone, Copy)]
pub struct Rows<'a> {
    pub grid: Option<&'a Grid>,
    pub cells_of: &'a dyn Fn(&UnnamedFace) -> usize,
}

/// The new order a click is waiting for, to sort the screen again by it ([`settle`]).
#[derive(Clone, Debug, PartialEq)]
pub enum Resort {
    /// One entry left: the row it was in stays as it is now (the entry after it in the place under the pointer), at the cell it
    /// starts at; every other place is filled from the new order.
    Row { cell: usize, faces: Vec<Spot> },
    /// Several entries left at once (all above, a selection): the whole list is sorted again.
    All,
}

/// The list to show once the entries in view have kept their places (`placed`, [`keep_places_gone`]), when `gone` are the places
/// in view that entries left in this change, by the rule *the row that was clicked stays, the rest is sorted again*:
/// - nothing left (a refresh nobody clicked for, an undo): the screen holds as it is, unless a click still waits for its order;
/// - one entry left: its row stays as `placed` has it, with the entry after it in its place; the rows above hold as many cells as
///   before, so the row stays where it is on the screen, and every other place is filled from the new order;
/// - several left at once: the whole list is sorted again.
///
/// The sorting waits for the final order (`order.complete`, or `order.stopped`: no better order is coming), so the screen is sorted
/// once per click, not again with every part of the order that comes in; until then the screen holds (`waiting` remembers it).
pub fn settle(placed: Unnamed, order: &Unnamed, gone: &[usize], shown: Shown, rows: Rows, waiting: &mut Option<Resort>) -> Unnamed {
    let Rows { grid, cells_of } = rows;
    let spots = |f: &UnnamedFace| -> Vec<Spot> { f.members().iter().map(|m| spot(m.photo, &m.rect)).collect() };
    match gone {
        [] => {}
        [at] => {
            // the entries in view that started in the row of the one that left; that many entries from its place now are the row
            let row_of = |n: usize| grid.and_then(|g| g.at.get(n).map(|c| g.rowed.place(*c).0));
            let n = at.saturating_sub(shown.above);
            if let (Some(g), Some(row)) = (grid, row_of(n)) {
                let first = (0..shown.on_screen).find(|m| row_of(*m) == Some(row)).unwrap_or(n);
                let count = (first..shown.on_screen).take_while(|m| row_of(*m) == Some(row)).count();
                let from = shown.above + first;
                let faces = placed
                    .faces
                    .get(from..(from + count).min(placed.faces.len()))
                    .unwrap_or_default()
                    .iter()
                    .flat_map(|f| spots(f).into_iter().take(1))
                    .collect();
                *waiting = Some(Resort::Row { cell: g.rowed.first(row), faces });
            } else {
                *waiting = Some(Resort::All);
            }
        }
        _ => *waiting = Some(Resort::All),
    }
    if !(order.complete || order.stopped) {
        return placed;
    }
    match waiting.take() {
        None => placed,
        Some(Resort::All) => Unnamed { faces: order.faces.clone(), ..placed },
        Some(Resort::Row { cell, faces }) => {
            // the row, each entry as the new order has it (one that left meanwhile is left out)
            let by: std::collections::HashMap<Spot, usize> =
                order.faces.iter().enumerate().flat_map(|(i, f)| spots(f).into_iter().map(move |s| (s, i))).collect();
            let mut row: Vec<usize> = Vec::new();
            for s in &faces {
                if let Some(i) = by.get(s).copied().filter(|i| !row.contains(i)) {
                    row.push(i);
                }
            }
            // as many cells above it as before, filled from the new order (an entry that would not fit goes below)
            let (mut above, mut below, mut filled) = (Vec::new(), Vec::new(), 0usize);
            for (_, f) in order.faces.iter().enumerate().filter(|(i, _)| !row.contains(i)) {
                let c = cells_of(f).max(1);
                if filled + c <= cell {
                    filled += c;
                    above.push(f.clone());
                } else {
                    below.push(f.clone());
                }
            }
            let mut out = above;
            out.extend(row.iter().filter_map(|i| order.faces.get(*i).cloned()));
            out.extend(below);
            Unnamed { faces: out, ..placed }
        }
    }
}

/// [`keep_places_with`], and the places in view (numbers in `old`) that entries left: what [`settle`] sorts again by.
pub fn keep_places_gone(
    old: &Unnamed,
    new: Unnamed,
    shown: Shown,
    held: &dyn Fn(&UnnamedFace) -> bool,
    left: &mut Vec<Left>,
) -> (Unnamed, Vec<usize>) {
    let mut gone = Vec::new();
    // A face is told apart by its photo and its own box, not by its region index: removing a box (or undoing that) renumbers
    // the later regions of the photo, and a tile must stay with its face, not with a slot. Not by the box it is shown by
    // either: that changes when the scan embeds the face, which is just when the list is asked for again. (Two faces of
    // a photo with the very same box are told apart by which of them it is, so neither tile is lost.)
    //
    // A stack is told apart by the faces it holds: it is the stack in the new list that holds one of the faces of the one in
    // view (so a stack that grew, or whose most typical face changed, keeps its place, and several tiles that became one stack
    // leave one tile, in the place of the first of them).
    type BoxKey = (u64, [u64; 4], usize);
    let keys = |faces: &[UnnamedFace]| -> Vec<Vec<BoxKey>> {
        let mut seen: std::collections::HashMap<(u64, [u64; 4]), usize> = std::collections::HashMap::new();
        let mut box_key = |photo: u64, r: &lightcraft_geom::Rect| -> BoxKey {
            let key = (photo, [r.x0.to_bits(), r.y0.to_bits(), r.x1.to_bits(), r.y1.to_bits()]);
            let n = seen.entry(key).or_insert(0);
            let ord = *n;
            *n += 1;
            (key.0, key.1, ord)
        };
        faces.iter().map(|f| f.members().iter().map(|m| box_key(m.photo, &m.rect)).collect()).collect()
    };
    let (old_keys, new_keys) = (keys(&old.faces), keys(&new.faces));
    let start = shown.above.min(old.faces.len());
    let end = start.saturating_add(shown.on_screen).min(old.faces.len());
    let holder: std::collections::HashMap<BoxKey, usize> = new_keys.iter().enumerate().flat_map(|(i, ks)| ks.iter().map(move |k| (*k, i))).collect();
    // the entries in view, in their order, as far as the new list still has them. An entry that held several faces stays the
    // entry that holds most of them (a face that leaves a stack, its name rejected or its box moved, becomes a tile of its own, and the stack keeps its place)
    let mut taken: std::collections::HashSet<usize> = std::collections::HashSet::new();
    let mut kept: Vec<UnnamedFace> = Vec::new();
    let first_spot = |f: &UnnamedFace| f.members().first().map(|m| spot(m.photo, &m.rect));
    // (past the window, only as many as fill the places that faces in view left: the face after one that left takes its place)
    for (n, ks) in old_keys.get(start..).unwrap_or_default().iter().enumerate() {
        if start + n >= end && kept.len() >= end - start {
            break;
        }
        let was = old.faces.get(start + n);
        if ks.iter().all(|k| !holder.contains_key(k))
            && let Some(was) = was
        {
            left.push(Left {
                faces: was.members().iter().map(|m| spot(m.photo, &m.rect)).collect(),
                next: old.faces.get(start + n + 1).and_then(first_spot),
            });
            gone.push(start + n);
            continue;
        }
        if let Some(was) = was.filter(|w| w.is_stack() && held(w)) {
            // the faces of the stack the new list still has (one that was named, or lost its box, is gone), each as a tile of its own
            let alive: Vec<(usize, usize)> =
                ks.iter().enumerate().filter_map(|(m, k)| Some((m, holder.get(k).copied().filter(|i| !taken.contains(i))?))).collect();
            let singles = alive.iter().all(|(_, i)| new.faces.get(*i).is_some_and(|f| !f.is_stack()));
            let distinct: std::collections::HashSet<_> = alive.iter().map(|(_, i)| i).collect();
            if alive.len() >= 2 && singles && distinct.len() == alive.len() {
                let faces: Vec<StackFace> = alive.iter().filter_map(|(m, _)| was.stack.get(*m).cloned()).collect();
                // (shown by the first face left, with what the engine now says of it)
                let head = alive.first().and_then(|(_, i)| new.faces.get(*i));
                if let (Some(head), Some(first)) = (head, faces.first()) {
                    taken.extend(alive.iter().map(|(_, i)| *i));
                    kept.push(UnnamedFace { photo: first.photo, index: first.index, rect: first.rect, stack: faces.clone(), ..head.clone() });
                    continue;
                }
            }
        }
        // (an entry that held several faces stays the entry that holds most of them: a face that left it becomes a
        // tile of its own, and the stack keeps its place)
        let mut share: std::collections::HashMap<usize, usize> = std::collections::HashMap::new();
        for i in ks.iter().filter_map(|k| holder.get(k)).filter(|i| !taken.contains(*i)) {
            *share.entry(*i).or_default() += 1;
        }
        if let Some(i) = share.into_iter().max_by(|a, b| a.1.cmp(&b.1).then(b.0.cmp(&a.0))).map(|(i, _)| i) {
            taken.insert(i);
            kept.extend(new.faces.get(i).cloned());
        }
    }
    // an entry that comes back (an undo) goes back in the place it left, before the entry that came after it then, when that is
    // kept in view (the last that left first, so that several that left together come back in their order)
    let spots = |f: &UnnamedFace| -> Vec<Spot> { f.members().iter().map(|m| spot(m.photo, &m.rect)).collect() };
    // (the entries of the new list that are not in the old one, by each of their faces: what may have come back)
    let mut newcomers: std::collections::HashMap<Spot, usize> = std::collections::HashMap::new();
    if !left.is_empty() {
        let before: std::collections::HashSet<Spot> = old.faces.iter().flat_map(spots).collect();
        for (j, f) in new.faces.iter().enumerate() {
            let s = spots(f);
            if !s.iter().any(|k| before.contains(k)) {
                newcomers.extend(s.into_iter().map(|k| (k, j)));
            }
        }
    }
    for i in (0..left.len()).rev() {
        let Some(l) = left.get(i).cloned() else { continue };
        let back = l
            .faces
            .first()
            .and_then(|k| newcomers.get(k))
            .copied()
            .filter(|j| !taken.contains(j) && new.faces.get(*j).is_some_and(|f| spots(f).iter().all(|k| l.faces.contains(k))));
        let Some(j) = back else { continue };
        left.remove(i);
        let at = match l.next {
            Some(next) => kept.iter().position(|f| spots(f).contains(&next)),
            None => Some(kept.len()),
        };
        if let (Some(at), Some(f)) = (at, new.faces.get(j)) {
            kept.insert(at, f.clone());
            taken.insert(j);
        }
    }
    if left.len() > LEFT_KEPT {
        left.drain(..left.len() - LEFT_KEPT);
    }
    let mut rest: Vec<UnnamedFace> = new.faces.iter().enumerate().filter(|(i, _)| !taken.contains(i)).map(|(_, f)| f.clone()).collect();
    let below = rest.split_off(start.min(rest.len()));
    let mut faces = rest;
    faces.extend(kept);
    faces.extend(below);
    (Unnamed { faces, ..new }, gone)
}

/// The list to show when the engine answered `asked` while `old` was the list on screen (none: no list yet; a status
/// ([`Unnamed::is_waiting`]), and a list with no faces in it (there are no tiles to keep in place), count as none):
/// - a list on screen keeps the tiles in view in their places ([`keep_places`]), whether the answer is the final order or
///   the best order there is while the rest is worked out;
/// - with no list on screen the answer is shown when its order is final (sorted afresh), and while it is not, only as a
///   status: the tiles would jump when the order came in.
#[cfg(test)]
fn place(old: Option<&Unnamed>, shown: Option<Shown>, asked: Unnamed) -> Unnamed {
    place_held(old, shown, asked, &|_| false, &mut Vec::new())
}

/// [`place`], keeping the stacks `held` names as they are and remembering in `left` the entries that leave their places
/// ([`keep_places_with`]).
fn place_held(old: Option<&Unnamed>, shown: Option<Shown>, mut asked: Unnamed, held: &dyn Fn(&UnnamedFace) -> bool, left: &mut Vec<Left>) -> Unnamed {
    match old.filter(|old| !old.is_waiting() && !old.faces.is_empty()) {
        Some(old) => match shown {
            Some(shown) => keep_places_with(old, asked, shown, held, left),
            None => asked,
        },
        None if !asked.complete => {
            asked.faces.clear();
            asked
        }
        None => asked,
    }
}

/// [`place_held`], and then, when entries in view left, the screen sorted again by the rule of [`settle`].
fn place_settled(
    old: Option<&Unnamed>,
    shown: Option<Shown>,
    asked: Unnamed,
    held: &dyn Fn(&UnnamedFace) -> bool,
    left: &mut Vec<Left>,
    rows: Rows,
    resort: &mut Option<Resort>,
) -> Unnamed {
    match (old.filter(|old| !old.is_waiting() && !old.faces.is_empty()), shown) {
        (Some(old), Some(shown)) => {
            let order = asked.clone();
            let (placed, gone) = keep_places_gone(old, asked, shown, held, left);
            settle(placed, &order, &gone, shown, rows, resort)
        }
        _ => {
            *resort = None;
            place_held(old, shown, asked, held, left)
        }
    }
}

/// The faces of the stacks that are open in `list` in the order they had in `old`, those that joined last: the engine orders a stack
/// by how typical its faces are, which every face that leaves changes, and the tiles on the screen must not trade places for it.
pub(super) fn keep_open_order(old: &Unnamed, list: &mut Unnamed, open: &std::collections::HashSet<FaceKey>) {
    for f in list.faces.iter_mut().filter(|f| is_open(f, open)) {
        let spots: std::collections::HashSet<Spot> = f.stack.iter().map(|m| spot(m.photo, &m.rect)).collect();
        // (a stack that split is followed by the part that holds most of it, so it is the one it shares most faces with)
        let shared = |o: &UnnamedFace| o.stack.iter().filter(|m| spots.contains(&spot(m.photo, &m.rect))).count();
        let Some(was) = old.faces.iter().filter(|o| o.is_stack() && shared(o) > 0).max_by_key(|o| shared(o)) else { continue };
        let place: std::collections::HashMap<Spot, usize> = was.stack.iter().enumerate().map(|(i, m)| (spot(m.photo, &m.rect), i)).collect();
        f.stack.sort_by_key(|m| place.get(&spot(m.photo, &m.rect)).copied().unwrap_or(usize::MAX));
        // (a stack is shown by its first face)
        if let Some(first) = f.stack.first() {
            (f.photo, f.index, f.rect, f.view) = (first.photo, first.index, first.rect, first.view);
        }
    }
}

/// The unnamed faces of the People view's photos, asked for again when the catalog changed, when the engine took in a
/// result of the thread that puts them in order (`faces.pump` counts them), or (while the scan runs and learns more faces)
/// at most every [`SCAN_REFRESH`] seconds. The question does not wait for the order: it answers at once with the best order
/// there is and says when more is coming, so a click never waits for the scoring.
///
/// What a new list puts on the screen is [`keep_places`]; a list is sorted afresh (nothing kept) when there is none, which
/// is when the People view is opened and when the source or a filter changes ([`super::people::follow_view`] drops it
/// then). With no list on screen and an order that is not complete yet, there are no tiles, only a status ([`Unnamed::is_waiting`]):
/// tiles shown now would jump when the order comes in.
pub fn faces(app: &mut LightcraftApp, now: f64) -> Arc<Unnamed> {
    let mut asked_now = Asked::now(app, now);
    let restart = std::mem::take(&mut app.caches.unnamed_restart);
    if !restart
        && let Some((then, list)) = &app.caches.unnamed
        && !then.is_out_of_date(list, &asked_now)
    {
        return list.clone();
    }
    let v = app
        .session
        .execute(
            "faces.unnamed",
            &json!({"scope": "view", "wait": false, "restart": restart, "stacksFirst": app.ui.unnamed_stacks_first, "suggestedPeople": true}),
        )
        .unwrap_or(Value::Null);
    super::suggested::take_in(app, &v["suggestedPeople"]);
    let gathering = app.caches.suggested.now.list.ordering;
    let old = app.caches.unnamed.as_ref().map(|(_, old)| old.as_ref());
    let asked = parse(&v);
    // only while an order is on its way is there one to be shown at once
    asked_now.after_edit = asked_now.shown_at_once(app.caches.unnamed.as_ref().map(|(then, _)| then), asked.ordering);
    if asked.ordering || gathering {
        // A run is going to finish a little later. Nothing else would look at its result soon: the scan's pump looks every
        // second or so when it has nothing else to do, and the window asks for a frame every few seconds. So the next frame
        // pumps, and (the caller asks for frames while the order is not complete) every 50 ms after it.
        app.caches.faces_ordering = true;
        app.caches.faces_next_pump = 0.0;
    }
    // a stack whose suggestion was rejected in this visit stays one tile in its place, a question mark, until the run that stacks
    // its faces again has finished
    let rejected = app.ui.rejected_unnamed.clone();
    let held = |f: &UnnamedFace| f.keys().iter().all(|k| rejected.contains(*k));
    let mut left = std::mem::take(&mut app.caches.unnamed_left);
    let mut resort = app.caches.unnamed_resort.take();
    let open = &app.ui.unnamed_open;
    let cells_of = |f: &UnnamedFace| if is_open(f, open) { f.stack.len() } else { 1 };
    let rows = Rows { grid: app.caches.unnamed_grid.as_ref(), cells_of: &cells_of };
    let mut list = place_settled(old, app.caches.unnamed_shown, asked, &held, &mut left, rows, &mut resort);
    app.caches.unnamed_resort = resort;
    if let Some(old) = old {
        keep_open_order(old, &mut list, &app.ui.unnamed_open);
    }
    let list = Arc::new(list);
    app.caches.unnamed_left = left;
    // what was selected, rejected in place or being named and has since been named (or removed, or left the view with its
    // photo) is no longer so
    let present: std::collections::HashSet<(u64, usize)> = list.all_keys().chain(app.caches.suggested.keys()).collect();
    face_tile::retain_present(app, &Gallery::Unnamed, &present);
    app.ui.rejected_unnamed.retain_present(&present);
    if app.ui.name_edit.as_ref().is_some_and(|e| !present.contains(&(e.photo, e.index))) {
        app.ui.name_edit = None;
    }
    app.caches.unnamed = Some((asked_now, list.clone()));
    list
}

/// What the section says under its heading: a status while the faces are being put in order and there is no list to show,
/// else why there are no faces, else how the list is ordered and how to use it.
pub(crate) fn subtitle(list: &Unnamed, pending: u64) -> String {
    if list.is_waiting() && list.stopped {
        crate::i18n::tr("Comparing the faces stopped before it finished.").to_string()
    } else if list.is_waiting() {
        crate::i18n::tr("Comparing the faces to suggest names and find look-alikes…").to_string()
    } else if !list.ready && list.faces.is_empty() {
        crate::i18n::tr("Turn on face recognition in Settings to find the faces in your photos.").to_string()
    } else if list.faces.is_empty() && pending > 0 {
        crate::i18n::tr_format!("Looking through your photos… {n} left", n = pending)
    } else if list.faces.is_empty() {
        crate::i18n::tr("No unnamed faces. Faces found in your photos appear here until you name them.").to_string()
    } else if list.stopped {
        format!("{} {}", crate::i18n::tr("Comparing the faces stopped before it finished, so this order is not final."), order_sentence(list))
    } else {
        order_sentence(list).to_string()
    }
}

/// What the heading counts: the faces, or "n of N" when the list was cut. While the order is worked out there are no tiles to
/// count and "0 of 40000" would read as an error, so it is the total alone.
fn count_text(list: &Unnamed) -> String {
    if !list.is_waiting() && list.total > list.face_count() {
        crate::i18n::tr_format!("{shown} of {total}", shown = list.face_count(), total = list.total)
    } else {
        list.total.to_string()
    }
}

/// What the subtitle's tooltip says of the bar: the cosine two faces must reach, and where it comes from.
fn bar_tip(bar: f32) -> String {
    crate::i18n::tr_format!(
        "Faces stack when they are at least {bar} alike: the 99.9th percentile of how alike the faces you named as different people are, plus 0.05, between 0.75 and 0.85 (0.75 until enough people are named to tell).",
        bar = format!("{bar:.2}")
    )
}

/// How wide the Stacks first switch is, with the gap after it.
const STACKS_FIRST_W: f32 = 140.0;

/// The heading of the section, at `at`, and what it says about where the faces come from.
pub fn section_header(app: &mut LightcraftApp, ui: &mut egui::Ui, list: &Unnamed, at: egui::Pos2, right: f32) {
    let t = Tokens::get(ui.ctx());
    let real = !ui.is_sizing_pass() && !craft::ui::runtime::measure::active(ui.ctx());
    let waiting = list.is_waiting();
    let count = count_text(list);
    let p = ui.painter();
    p.text(at, Align2::LEFT_CENTER, crate::i18n::tr("Unnamed faces"), Tokens::role(ui, TypeRole::Heading), t.text);
    p.text(pos2(right, at.y), Align2::RIGHT_CENTER, count, Tokens::role(ui, TypeRole::Body), t.text_dim);
    let all_suggested = list.ready && list.total == 0 && app.caches.faces_pending == 0 && app.caches.suggested.keys().next().is_some();
    let sub = if all_suggested {
        crate::i18n::tr("All unnamed faces are in the suggested people above.").to_string()
    } else {
        subtitle(list, app.caches.faces_pending)
    };
    let select_all = (!list.faces.is_empty() && !waiting).then(|| Rect::from_min_size(pos2(right - 130.0, at.y + 12.0), vec2(130.0, 22.0)));
    // nothing starts a run that stopped again by itself until a face or a name changes: Compare again offers it, left of the Stacks
    // first switch and Select all, or under the status when there are no tiles
    let restart = (list.stopped && list.ready).then(|| match select_all {
        Some(_) => Rect::from_min_size(pos2(right - 430.0, at.y + 12.0), vec2(150.0, 22.0)),
        None => Rect::from_min_size(pos2(at.x, at.y + 38.0), vec2(150.0, 22.0)),
    });
    let font = Tokens::role(ui, TypeRole::Body);
    // the line ends before the controls beside it
    let controls = select_all.map(|r| restart.map_or(r.left() - STACKS_FIRST_W, |r| r.left()));
    let status_right = controls.map_or(right, |x| x - craft::ui::runtime::env::Env::of(ui).tokens.space.gap.inline).max(at.x);
    let status = super::people::fit(p, &sub, font.clone(), status_right - at.x);
    let clip = Rect::from_min_max(pos2(at.x, p.clip_rect().top()), pos2(status_right, p.clip_rect().bottom()));
    let line = p.with_clip_rect(clip).text(pos2(at.x, at.y + 24.0), Align2::LEFT_CENTER, &status, font, t.text_dim);
    if real {
        // the line is painted: this puts what it says in the accessibility tree
        let response = ui.interact(line.intersect(clip), ui.scope_id().with("unnamed-status"), egui::Sense::hover());
        response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, &sub));
        register(ui, if waiting { "unnamed:status" } else { "unnamed:subtitle" }, response.rect);
        // the whole line when it was cut, and what the bar for stacking is now, so that it can be reported and the constants tuned
        let tip: Vec<String> = (status != sub).then(|| sub.clone()).into_iter().chain(list.stack_bar.map(bar_tip)).collect();
        if !tip.is_empty() {
            response.on_hover_text(tip.join("\n"));
        }
    }
    if let Some(r) = restart {
        let b = ui.put(r, egui::Button::new(crate::i18n::tr("Compare again")));
        register(ui, "unnamed:restart", b.rect);
        if b.clicked() {
            app.caches.unnamed_restart = true;
        }
    }
    if !list.ready && list.faces.is_empty() {
        let r = Rect::from_min_size(pos2(at.x, at.y + 38.0), vec2(120.0, 22.0));
        let b = Button::new(crate::i18n::tr("Open Settings")).id_salt("unnamed:openSettings").show_at(ui, r);
        if real {
            crate::widgets::register_response("unnamed:openSettings", b.response.rect, &b.response);
        }
        if real && b.clicked() {
            let _ = app.run("app.settings", json!({"tab": "faces"}));
        }
    } else if let Some(r) = select_all {
        // (a stack is its faces: they are all selected with it)
        let all_faces = || list.all_keys();
        let all = all_faces().next().is_some() && face_tile::selection(app, &Gallery::Unnamed).len() == all_faces().count();
        let b = Button::new(crate::i18n::tr(if all { "Select none" } else { "Select all" }))
            .id_salt("unnamed:selectAll")
            .variant(craft::theme::Variant::GHOST)
            .show_at(ui, r);
        if real {
            crate::widgets::register_response("unnamed:selectAll", b.response.rect, &b.response);
        }
        if real && b.clicked() {
            if all {
                face_tile::clear_selection(app);
            } else {
                face_tile::select_all(app, &Gallery::Unnamed, all_faces());
            }
        }
        // every stack before any single face: a deliberate re-sort (`people.stacksFirst`)
        let mut on = app.ui.unnamed_stacks_first;
        let r = Rect::from_min_size(pos2(right - 130.0 - STACKS_FIRST_W, at.y + 12.0), vec2(STACKS_FIRST_W, 22.0));
        let s = ui.put(r, egui::Checkbox::new(&mut on, crate::i18n::tr("Stacks first")));
        register(ui, "unnamed:stacksFirst", s.rect);
        if s.changed() {
            let _ = app.run("people.stacksFirst", json!({"on": on}));
        }
    }
}

/// The line above the boxes without a clear face, in `r`: where they start and what they are.
pub fn last_header(ui: &mut egui::Ui, r: Rect) {
    let t = Tokens::get(ui.ctx());
    let text = crate::i18n::tr("Boxes without a clear face, the clearest first");
    let p = ui.painter();
    p.line_segment([r.left_top(), r.right_top()], egui::Stroke::new(1.0, t.button_border));
    let font = Tokens::role(ui, TypeRole::Body);
    let line = super::people::fit(p, text, font.clone(), r.width());
    p.text(r.left_center(), Align2::LEFT_CENTER, line, font, t.text_dim);
    if !ui.is_sizing_pass() && !craft::ui::runtime::measure::active(ui.ctx()) {
        // the line is painted: this puts what it says in the accessibility tree, before the faces it is about
        let response = ui.interact(r, ui.scope_id().with("unnamed-last"), egui::Sense::hover());
        response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, text));
        register(ui, "unnamed:last", r);
    }
}

/// The list as the name box and the selection see it with every stack closed: the faces in the order shown, with their suggestions.
pub fn entries(list: &Unnamed, rejected: &super::person::Rejected) -> Vec<Entry> {
    entries_open(list, rejected, &std::collections::HashSet::new())
}

/// The list as the name box and the selection see it: the tiles in the order shown, with their suggestions. A closed stack is one
/// entry that holds its faces; **an open stack is one entry for each of its faces**, each a single face with the stack's suggestion
/// (unless that face's suggestion was rejected in this visit), so that whatever is done to one of them is what is done to a single
/// face: the tick and the cross apply to it alone (or to the selection it is in), the arrow counts through it.
pub fn entries_open(list: &Unnamed, rejected: &super::person::Rejected, open: &std::collections::HashSet<FaceKey>) -> Vec<Entry> {
    let mut out = Vec::with_capacity(list.faces.len());
    for f in &list.faces {
        if is_open(f, open) {
            out.extend(f.stack.iter().map(|m| {
                let key = (m.photo, m.index);
                Entry { key, suggestion: f.suggestion.clone().filter(|_| !rejected.contains(key)), members: Vec::new() }
            }));
        } else {
            out.push(entry(f, rejected));
        }
    }
    out
}

/// [`entries_open`] for a click: the faces of an open stack still select together (a click on one is a click on the stack).
fn selection_order(list: &Unnamed, rejected: &super::person::Rejected, open: &std::collections::HashSet<FaceKey>) -> Vec<Entry> {
    let mut order = entries_open(list, rejected, open);
    let stacks: Vec<Vec<FaceKey>> = list.faces.iter().filter(|f| is_open(f, open)).map(UnnamedFace::keys).collect();
    for e in &mut order {
        if let Some(stack) = stacks.iter().find(|s| s.contains(&e.key)) {
            e.members = stack.clone();
        }
    }
    order
}

/// One tile of the list as the name box and the selection see it: its face (a stack's first), the name on its strip, and for a
/// stack the faces it holds.
fn entry(f: &UnnamedFace, rejected: &super::person::Rejected) -> Entry {
    Entry { key: (f.photo, f.index), suggestion: shown(f, rejected).cloned(), members: if f.is_stack() { f.keys() } else { Vec::new() } }
}

/// The name on a face's strip: its suggestion, unless it was rejected during this visit (nothing new is offered straight
/// after a rejection; a closed stack's suggestion was rejected when any of its faces was).
fn shown<'a>(f: &'a UnnamedFace, rejected: &super::person::Rejected) -> Option<&'a NamedPerson> {
    f.suggestion.as_ref().filter(|_| !f.keys().iter().any(|k| rejected.contains(*k)))
}

/// Reject on a tile, or the Delete key with any selected face as `face`: the faces whose names were rejected stay in place
/// as a question mark until the view is left.
pub fn reject(app: &mut LightcraftApp, ctx: &egui::Context, list: &Unnamed, face: FaceKey, by: face_tile::By) {
    let order = entries_open(list, &app.ui.rejected_unnamed, &app.ui.unnamed_open);
    if let face_tile::Rejection::Rejected(keys) = face_tile::reject(app, ctx, &Gallery::Unnamed, &order, face, by) {
        for (at, f) in list.faces.iter().enumerate() {
            // (only the faces rejected are remembered: the other faces of an open stack still show the stack's suggestion)
            for m in f.members().iter().filter(|m| keys.contains(&(m.photo, m.index))) {
                app.ui.rejected_unnamed.remember(&super::person::Face { photo: m.photo, index: m.index, rect: m.view, score: 0.0 }, at);
            }
        }
    }
}

/// The Delete key in the People view: reject the selected unnamed faces. Whether there were any.
pub(crate) fn reject_selected(app: &mut LightcraftApp, ctx: &egui::Context) -> bool {
    let Some(face) = app.ui.unnamed_selected.iter().min().copied().filter(|_| app.ui.face_gallery == Some(Gallery::Unnamed)) else { return false };
    let Some((_, list)) = app.caches.unnamed.clone() else { return false };
    reject(app, ctx, &list, face, face_tile::By::Key);
    true
}

/// How many faces the up arrow of tile `i` names: those with a suggestion shown, from the first tile through `i`, the faces of
/// a stack counted one by one ("?" tiles and stacks are skipped).
pub fn suggested_through(list: &Unnamed, i: usize, rejected: &super::person::Rejected) -> usize {
    list.faces.iter().take(i + 1).filter(|c| shown(c, rejected).is_some()).map(UnnamedFace::count).sum()
}

/// How many faces the up arrow of entry `at` of `order` names: those with a suggestion, through that entry.
fn suggested_in(order: &[Entry], at: usize) -> usize {
    order.iter().take(at + 1).filter(|e| e.suggestion.is_some()).map(|e| e.keys().len()).sum()
}

/// Which face a cell shows, and which entry of the list it belongs to.
struct Shape<'a> {
    /// The entry of the list the face is in: itself, or the stack it is a face of.
    owner: &'a UnnamedFace,
    key: FaceKey,
    view: lightcraft_geom::Rect,
    /// The widget id prefix.
    prefix: &'static str,
    /// The stack's count, for the face that carries it (0 for a single face and for the others of an open stack).
    count: usize,
}

/// One face tile, number `i` of `list`, in `r` (the picture and the name strip): a single face, a closed stack, or the first
/// face of an open stack, which is the stack's own tile. Returns the face a Tab moved the name box to, so the view can scroll to it.
pub fn tile(app: &mut LightcraftApp, ui: &mut egui::Ui, list: &Unnamed, r: Rect, f: &UnnamedFace, ppp: f32) -> Option<FaceKey> {
    let count = if f.is_stack() { f.count() } else { 0 };
    face_cell(app, ui, list, Shape { owner: f, key: (f.photo, f.index), view: f.view, prefix: "unnamed", count }, r, ppp)
}

/// A face tile as the grid draws it, for a single face, a closed stack and every face of an open stack alike. What its buttons do is
/// what they do on a single face, except that a closed stack acts for every face it holds: its cross rejects the name for all of
/// them, and once there is no name removes all their boxes (things that are no faces at all stack too), in one undo step.
fn face_cell(app: &mut LightcraftApp, ui: &mut egui::Ui, list: &Unnamed, shape: Shape, r: Rect, ppp: f32) -> Option<FaceKey> {
    let Shape { owner: f, key, view, prefix, count } = shape;
    let open = is_open(f, &app.ui.unnamed_open);
    let order = entries_open(list, &app.ui.rejected_unnamed, &app.ui.unnamed_open);
    let at = order.iter().position(|e| e.key == key)?;
    let suggestion = order.get(at).and_then(|e| e.suggestion.as_deref());
    // (a stack is selected when all its faces are, open or not)
    let selected = f.keys().into_iter().all(|k| face_tile::is_selected(app, &Gallery::Unnamed, k));
    // a face with a suggestion can be confirmed; reject is on every tile (and removes the box when there is nothing to reject)
    let hover = Some(Hover {
        confirm: suggestion.is_some(),
        above: suggestion.is_some(),
        hide: true,
        removes: suggestion.is_none(),
        person: suggestion.unwrap_or_default(),
        score: 0.0,
        above_count: suggested_in(&order, at),
        positional: true,
    });
    let spec = FaceTile { key, view, suggestion, named: false, prefix, hover, count, open };
    match face_tile::show(app, ui, r, &spec, selected, ppp) {
        TileEvent::Name => {
            if let Some(e) = order.get(at) {
                face_tile::open(app, ui.ctx(), e);
            }
        }
        TileEvent::Click { shift } => {
            let order = selection_order(list, &app.ui.rejected_unnamed, &app.ui.unnamed_open);
            face_tile::click(app, &Gallery::Unnamed, &order, at, shift);
        }
        // a double click opens the photo, as in the grid; its second click must not undo the first one's selection
        TileEvent::Open => {
            super::people::leave_for_photos(app, None, false);
            let _ = app.run("library.select", json!({"ids": [key.0], "active": key.0}));
            let _ = app.run("view.detail", json!({}));
            // Escape comes back to the faces
            app.ui.person_from = Some((None, key.0));
        }
        TileEvent::Confirm => face_tile::confirm_own(app, ui.ctx(), &Gallery::Unnamed, &order, key),
        TileEvent::ConfirmAbove => face_tile::confirm_through(app, ui.ctx(), &order, at),
        TileEvent::Hide => reject(app, ui.ctx(), list, key, face_tile::By::Cross),
        TileEvent::Badge => toggle(app, f),
        TileEvent::None => {}
    }
    if app.ui.name_edit.as_ref().is_some_and(|e| (e.photo, e.index) == key) {
        return face_tile::name_box_for(app, ui.ctx(), r, &Listing { gallery: &Gallery::Unnamed, order: &order, at });
    }
    None
}

/// The cell of the grid that shows the face `key`, if any.
pub fn cell_of(list: &Unnamed, cells: &[Cell], key: FaceKey) -> Option<usize> {
    cells.iter().position(|c| match *c {
        Cell::Entry(i) => list.faces.get(i).is_some_and(|f| (f.photo, f.index) == key),
        Cell::Member { entry, face } => list.faces.get(entry).and_then(|f| f.stack.get(face)).is_some_and(|m| (m.photo, m.index) == key),
    })
}

#[cfg(test)]
#[path = "unnamed_faces_port_tests.rs"]
mod unnamed_faces_port_tests;

#[cfg(test)]
mod tests {
    use super::*;

    fn face(photo: u64, index: usize, suggestion: Option<&str>) -> UnnamedFace {
        let whole = lightcraft_geom::Rect { x0: 0.0, y0: 0.0, x1: 1.0, y1: 1.0 };
        UnnamedFace { photo, index, rect: whole, view: whole, suggestion: suggestion.map(Into::into), stack: Vec::new(), last: false }
    }

    #[test]
    fn the_subtitle_names_only_the_order_the_list_is_in() {
        let list = |look_alike, faces| Unnamed { total: 2, faces, look_alike, ready: true, complete: true, ..Default::default() };
        let both = order_sentence(&list(true, vec![face(1, 0, Some("Jane")), face(1, 1, None), face(1, 2, None)]));
        assert!(both.starts_with("The likeliest names come first, then faces that look alike"), "{both}");
        let only_suggested = order_sentence(&list(false, vec![face(1, 0, Some("Jane")), face(1, 1, Some("Bob"))]));
        assert!(only_suggested.starts_with("The likeliest names come first.") && !only_suggested.contains("alike"), "{only_suggested}");
        let alike = order_sentence(&list(true, vec![face(1, 0, None), face(1, 1, None)]));
        assert!(alike.starts_with("Faces that look alike") && !alike.contains("likeliest"), "{alike}");
        let plain = order_sentence(&list(false, vec![face(1, 0, None)]));
        assert!(plain.starts_with("Click faces") && !plain.contains("alike") && !plain.contains("likeliest"), "{plain}");
        assert!(only_suggested.ends_with("name it (or the selected ones)."), "every sentence ends with how to use the tiles: {only_suggested}");
    }

    #[test]
    fn the_heading_counts_the_faces_and_while_waiting_only_the_total() {
        let cut = Unnamed { total: 40000, faces: vec![face(1, 0, None), face(1, 1, None)], ready: true, ..Default::default() };
        assert_eq!(count_text(&cut), "2 of 40000");
        assert_eq!(count_text(&Unnamed { total: 2, ..cut.clone() }), "2");
        let waiting = Unnamed { total: 40000, faces: Vec::new(), ordering: true, ready: true, ..Default::default() };
        assert_eq!(count_text(&waiting), "40000", "not \"0 of 40000\"");
    }

    #[test]
    fn the_list_is_asked_for_again_at_once_after_an_edit_and_now_and_then_while_the_scan_finds_faces() {
        let list = Unnamed { total: 1, faces: vec![face(1, 0, None)], ready: true, ordering: true, complete: true, ..Default::default() };
        let then = Asked { revision: 5, edits: 5, indexed: 10, scanning: true, qualities: 0, orders_done: 1, after_edit: 0, at: 100.0 };
        let soon = Asked { at: 100.1, ..then };
        assert!(!then.is_out_of_date(&list, &soon), "nothing changed");
        assert!(then.is_out_of_date(&list, &Asked { orders_done: 2, ..soon }), "the order came in");
        // the scan added a face to the catalog and learned it
        let found = Asked { revision: 6, indexed: 11, ..soon };
        assert!(!then.is_out_of_date(&list, &found));
        assert!(!then.is_out_of_date(&list, &Asked { orders_done: 2, ..found }), "an order that came in meanwhile waits too");
        assert!(then.is_out_of_date(&list, &Asked { at: then.at + SCAN_REFRESH, ..found }));
        assert!(then.is_out_of_date(&list, &Asked { scanning: false, ..found }), "the scan is done");
        // someone named a face meanwhile
        let edited = Asked { revision: 7, edits: 6, ..found };
        assert_eq!(edited.shown_at_once(Some(&then), true), 2);
        assert_eq!(edited.shown_at_once(Some(&then), false), 0, "no order is on its way");
        let named = Asked { after_edit: 2, ..edited };
        let scanned = Asked { revision: 8, indexed: 12, ..edited };
        assert!(!named.is_out_of_date(&list, &scanned), "the scan alone still waits");
        // a run was going when the face was named: its order comes in, and the ask for it starts the run that has the name
        let later = Asked { orders_done: 2, ..scanned };
        assert!(named.is_out_of_date(&list, &later), "the order that came in is shown at once");
        let again = Asked { at: 100.5, ..later };
        let second = Asked { after_edit: again.shown_at_once(Some(&named), true), ..again };
        assert_eq!(second.after_edit, 1);
        let last = Asked { revision: 9, indexed: 13, orders_done: 3, ..scanned };
        assert!(second.is_out_of_date(&list, &last), "so is the one that has the name");
        assert_eq!(last.shown_at_once(Some(&second), true), 0, "and then the scan waits again");
        assert!(!then.is_out_of_date(&list, &Asked { orders_done: 2, ..found }), "an ask that was not an edit waits");
        assert!(then.is_out_of_date(&list, &Asked { revision: 7, edits: 6, ..found }));
        // the view shows other photos now, without an edit
        let mut expired = then;
        expired.expire();
        assert!(expired.is_out_of_date(&list, &soon));
        assert_eq!(soon.shown_at_once(Some(&expired), true), 2, "and its order is shown when it is ready");
        // a status waits for the order alone; a view with no faces shows what the scan finds as it comes
        let first = Unnamed { faces: Vec::new(), complete: false, ..list };
        assert!(first.is_waiting() && !then.is_out_of_date(&first, &found));
        assert!(then.is_out_of_date(&first, &Asked { orders_done: 2, ..found }));
        assert!(then.is_out_of_date(&Unnamed::default(), &found));
    }

    #[test]
    fn the_engines_answer_becomes_a_list_and_odd_entries_are_left_out() {
        let v = json!({
            "total": 9, "ordered": true, "lookAlike": true, "ready": true,
            "faces": [
                {"photo": 3, "index": 1, "rect": {"x0": 0.1, "y0": 0.1, "x1": 0.3, "y1": 0.4}, "view": {"x0": 0.12, "y0": 0.12, "x1": 0.28, "y1": 0.38}, "suggestion": {"name": "Jane Doe", "score": 0.7}},
                {"photo": 4, "index": 0, "rect": {"x0": 0.1, "y0": 0.1, "x1": 0.3, "y1": 0.4}, "suggestion": null},
                {"photo": 5, "index": 0},
                {"index": 0, "rect": {"x0": 0.1, "y0": 0.1, "x1": 0.3, "y1": 0.4}},
            ],
        });
        let list = parse(&v);
        assert_eq!((list.total, list.look_alike, list.ready, list.faces.len()), (9, true, true, 2));
        assert_eq!(list.stack_bar, None, "no bar said: none");
        let with = parse(&json!({"total": 1, "ready": true, "stackBar": 0.8500000238418579, "faces": []}));
        assert_eq!(with.stack_bar, Some(0.85), "the engine's bar is read");
        assert!(bar_tip(0.8300000190734863).contains("at least 0.83 alike"), "and said by the tooltip: {}", bar_tip(0.83));
        assert_eq!(list.faces[0].suggestion.as_deref(), Some("Jane Doe"));
        assert_eq!(list.faces[0].view.x0, 0.12, "the view box is used when there is one");
        assert_eq!((list.faces[1].view.x0, list.faces[1].suggestion.clone()), (0.1, None), "else the face's own box");
        for bad in [Value::Null, json!([]), json!({"faces": 5, "total": -1})] {
            assert_eq!(parse(&bad), Unnamed::default(), "{bad}");
        }
    }

    /// A list of faces `(photo, 0)` for the photos given.
    fn list(photos: &[u64]) -> Unnamed {
        Unnamed {
            total: photos.len(),
            faces: photos.iter().map(|p| face(*p, 0, None)).collect(),
            look_alike: false,
            ready: true,
            ordering: false,
            stack_bar: None,
            complete: true,
            stopped: false,
            stacks_first: false,
        }
    }

    fn order(l: &Unnamed) -> Vec<u64> {
        l.faces.iter().map(|f| f.photo).collect()
    }

    /// `list(photos)` the engine says is still being put in order.
    fn ordering(photos: &[u64]) -> Unnamed {
        Unnamed { ordering: true, complete: false, ..list(photos) }
    }

    #[test]
    fn with_no_list_on_screen_an_order_that_is_not_final_is_a_status_and_never_tiles() {
        let now = place(None, None, ordering(&[3, 1, 2]));
        assert!(now.is_waiting() && now.faces.is_empty() && now.total == 3, "{now:?}");
        assert_eq!(subtitle(&now, 0), "Comparing the faces to suggest names and find look-alikes…");
        // still waiting for the next answer: a status list is not a list on screen
        let now = place(Some(&now), Some(Shown { above: 0, on_screen: 0 }), ordering(&[3, 1, 2]));
        assert!(now.is_waiting(), "{now:?}");
        // the final order: tiles, sorted afresh
        let now = place(Some(&now), None, list(&[3, 1, 2]));
        assert!(!now.is_waiting() && order(&now) == [3, 1, 2], "{now:?}");
        // nothing to show is not a status
        assert!(!place(None, None, Unnamed { ordering: true, complete: false, ..list(&[]) }).is_waiting());
    }

    #[test]
    fn a_stopped_order_with_no_list_on_screen_is_a_status_that_says_so() {
        let stopped = Unnamed { stopped: true, ordering: false, ..ordering(&[3, 1, 2]) };
        let now = place(None, None, stopped);
        assert!(now.is_waiting() && now.faces.is_empty(), "{now:?}");
        assert_eq!(subtitle(&now, 0), "Comparing the faces stopped before it finished.");
    }

    #[test]
    fn a_list_with_no_faces_on_screen_is_no_list_to_keep_places_in() {
        // the scan had found nothing when the view opened; the first faces it finds arrive with an order still being worked out
        let empty = list(&[]);
        let now = place(Some(&empty), Some(Shown { above: 0, on_screen: 0 }), ordering(&[3, 1, 2]));
        assert!(now.is_waiting() && now.faces.is_empty(), "no tiles in a half-done order that would then be pinned there: {now:?}");
        let now = place(Some(&empty), Some(Shown::default()), list(&[3, 1, 2]));
        assert_eq!(order(&now), [3, 1, 2], "the complete order is shown as it is");
    }

    #[test]
    fn with_a_list_on_screen_the_best_order_so_far_is_merged_keeping_the_tiles_in_view() {
        let old = list(&[1, 2, 3, 4, 5, 6]);
        // 3 is named meanwhile; the order of the rest is still the old one: 3's tile goes, the tiles after it move up
        let now = place(Some(&old), Some(Shown { above: 1, on_screen: 3 }), ordering(&[1, 2, 4, 5, 6]));
        assert!(now.ordering && !now.is_waiting(), "{now:?}");
        assert_eq!(order(&now), [1, 2, 4, 5, 6]);
        // the final order arrives while 2 4 5 are in view
        let done = place(Some(&now), Some(Shown { above: 1, on_screen: 3 }), list(&[6, 5, 4, 2, 1]));
        assert_eq!(order(&done), [6, 2, 4, 5, 1], "the faces in view kept their places: {done:?}");
    }

    /// `new` put on the screen over `old` (rows of `cols`, `shown` in view) by the row rule, with what a click waits for in `resort`.
    fn settled(old: &Unnamed, new: Unnamed, shown: Shown, cols: usize, resort: &mut Option<Resort>) -> Unnamed {
        let order = new.clone();
        let (placed, gone) = keep_places_gone(old, new, shown, &|_| false, &mut Vec::new());
        settle(placed, &order, &gone, shown, Rows { grid: Some(&Grid::plain(shown, cols)), cells_of: &|_| 1 }, resort)
    }

    #[test]
    fn one_face_leaving_keeps_its_row_with_the_next_face_in_its_place_and_sorts_every_other_row() {
        // rows of three: 1 2 3 | 4 5 6 | 7 8 9, all in view; 5 is named, and the engine now orders the rest backwards
        let old = list(&[1, 2, 3, 4, 5, 6, 7, 8, 9]);
        let shown = Shown { above: 0, on_screen: 9 };
        let mut resort = None;
        let now = settled(&old, list(&[9, 8, 7, 6, 4, 3, 2, 1]), shown, 3, &mut resort);
        // the row holds 4, then 6 in the place of 5, then the face after them in the shown order (7); the row above takes the first
        // three of the new order, the rest follow it
        assert_eq!(order(&now)[3..6], [4, 6, 7], "the row clicked stays, the next face in its place: {:?}", order(&now));
        assert_eq!(order(&now), [9, 8, 3, 4, 6, 7, 2, 1], "every other place in the new order");
        assert_eq!(resort, None, "the final order came: nothing waits");
    }

    #[test]
    fn the_sorting_waits_for_the_final_order_and_the_screen_holds_until_then() {
        let old = list(&[1, 2, 3, 4, 5, 6, 7, 8, 9]);
        let shown = Shown { above: 0, on_screen: 9 };
        let mut resort = None;
        let now = settled(&old, ordering(&[9, 8, 7, 6, 4, 3, 2, 1]), shown, 3, &mut resort);
        assert_eq!(order(&now), [1, 2, 3, 4, 6, 7, 8, 9], "while the order is worked out, the face left and nothing else moved");
        assert!(resort.is_some());
        // more of the order: still nothing moves
        let now = settled(&now, ordering(&[9, 7, 8, 6, 4, 3, 2, 1]), shown, 3, &mut resort);
        assert_eq!(order(&now), [1, 2, 3, 4, 6, 7, 8, 9]);
        // the final order: the row clicked stays, the rest follows it
        let now = settled(&now, list(&[9, 8, 7, 6, 4, 3, 2, 1]), shown, 3, &mut resort);
        assert_eq!(order(&now), [9, 8, 3, 4, 6, 7, 2, 1]);
        // a refresh nobody clicked for afterwards moves nothing
        let again = settled(&now, list(&[1, 2, 3, 4, 6, 7, 8, 9]), shown, 3, &mut resort);
        assert_eq!(order(&again), order(&now));
    }

    #[test]
    fn several_faces_leaving_at_once_sort_the_whole_list_again() {
        let old = list(&[1, 2, 3, 4, 5, 6, 7, 8, 9]);
        let shown = Shown { above: 0, on_screen: 9 };
        let mut resort = None;
        // all above 5: 1 to 5 are named
        let now = settled(&old, list(&[9, 7, 8, 6]), shown, 3, &mut resort);
        assert_eq!(order(&now), [9, 7, 8, 6]);
    }

    #[test]
    fn the_rows_above_the_one_clicked_hold_as_many_cells_as_before_so_it_stays_put() {
        // rows of three, an open stack of two faces (`cells_of`) first in the new order: the row above the one clicked is
        // filled with entries that make three cells, and one that would not fit goes below
        let old = list(&[1, 2, 3, 4, 5, 6, 7, 8, 9]);
        let shown = Shown { above: 0, on_screen: 9 };
        let order_now = list(&[20, 9, 8, 7, 6, 4, 3, 2, 1]);
        let (placed, gone) = keep_places_gone(&old, order_now.clone(), shown, &|_| false, &mut Vec::new());
        let cells_of = |f: &UnnamedFace| if f.photo == 9 { 2 } else { 1 };
        let mut resort = None;
        let now = settle(placed, &order_now, &gone, shown, Rows { grid: Some(&Grid::plain(shown, 3)), cells_of: &cells_of }, &mut resort);
        let o = order(&now);
        // 20 (one cell) and 9 (two cells) fill the row above; the row clicked follows
        assert_eq!(o[..2], [20, 9], "{o:?}");
        assert_eq!(o[2..5], [4, 6, 7], "{o:?}");
    }

    #[test]
    fn two_faces_with_one_box_both_keep_their_tiles() {
        let mut old = list(&[1, 1, 2]);
        old.faces[1].index = 1;
        let new = old.clone();
        let now = keep_places(&old, new, Shown { above: 0, on_screen: 3 });
        assert_eq!(now.faces.len(), 3, "neither tile of the shared box is lost: {now:?}");
    }

    #[test]
    fn faces_in_view_keep_their_places_and_everything_else_takes_the_new_order() {
        // 1..=8 shown, 3 4 5 in view (two tiles above them); the engine now orders them 8 7 6 5 4 3 2 1
        let old = list(&[1, 2, 3, 4, 5, 6, 7, 8]);
        let now = keep_places(&old, list(&[8, 7, 6, 5, 4, 3, 2, 1]), Shown { above: 2, on_screen: 3 });
        // two places above (the first two of the new order that are not in view), then 3 4 5 as they were, then the rest
        assert_eq!(order(&now), [8, 7, 3, 4, 5, 6, 2, 1]);
    }

    #[test]
    fn a_face_the_scan_shows_by_another_box_keeps_its_place() {
        // the scan embedded the faces: each is now shown by the detector's box, though its own box is the same
        let old = list(&[1, 2, 3, 4, 5, 6, 7, 8]);
        let mut new = list(&[8, 7, 6, 5, 4, 3, 2, 1]);
        for f in &mut new.faces {
            f.view = lightcraft_geom::Rect { x0: 0.1, y0: 0.1, x1: 0.9, y1: 0.9 };
        }
        let now = keep_places(&old, new, Shown { above: 2, on_screen: 3 });
        assert_eq!(order(&now), [8, 7, 3, 4, 5, 6, 2, 1], "the faces in view stayed, whatever box they are shown by now");
    }

    #[test]
    fn a_face_that_leaves_closes_its_gap_without_re_sorting() {
        let old = list(&[1, 2, 3, 4, 5, 6, 7, 8]);
        // 4 was named (it is gone from the engine's list); 3 4 5 were in view
        let now = keep_places(&old, list(&[1, 2, 3, 5, 6, 7, 8]), Shown { above: 2, on_screen: 3 });
        assert_eq!(order(&now), [1, 2, 3, 5, 6, 7, 8], "the tiles after it moved up one place");
        // the same with the order changed out of sight: the face after it in the list shown (below the window) still comes up into
        // the place freed, and only the rest takes the new order
        let now = keep_places(&old, list(&[1, 2, 3, 5, 8, 7, 6]), Shown { above: 2, on_screen: 3 });
        assert_eq!(order(&now), [1, 2, 3, 5, 6, 8, 7]);
        // another face in view leaves: nothing above it or in view before it moves
        let now = keep_places(&old, list(&[1, 2, 3, 4, 6, 7, 8]), Shown { above: 2, on_screen: 4 });
        assert_eq!(order(&now), [1, 2, 3, 4, 6, 7, 8]);
    }

    #[test]
    fn faces_that_left_and_come_back_take_the_places_they_left() {
        let old = list(&[1, 2, 3, 4, 5, 6, 7, 8]);
        let mut left = Vec::new();
        // 4 and 5 leave together while 3 4 5 are in view; 6 and 7 come up from below
        let now = keep_places_with(&old, list(&[1, 2, 3, 6, 7, 8]), Shown { above: 2, on_screen: 3 }, &|_| false, &mut left);
        assert_eq!(order(&now), [1, 2, 3, 6, 7, 8]);
        // an undo brings them back, and the engine sorts them last: they go back where they were, in their order
        let back = keep_places_with(&now, list(&[1, 2, 3, 6, 7, 8, 4, 5]), Shown { above: 2, on_screen: 3 }, &|_| false, &mut left);
        assert_eq!(order(&back), [1, 2, 3, 4, 5, 6, 7, 8]);
        assert!(left.is_empty(), "nothing left to bring back: {left:?}");
    }

    #[test]
    fn a_face_the_scan_found_takes_its_sorted_place_never_inside_the_faces_in_view() {
        let old = list(&[1, 2, 3, 4, 5, 6]);
        // 0 sorts first; 3 4 are in view
        let now = keep_places(&old, list(&[0, 1, 2, 3, 4, 5, 6]), Shown { above: 2, on_screen: 2 });
        assert_eq!(order(&now), [0, 1, 3, 4, 2, 5, 6], "two faces still above, then the faces in view as they were");
        // one that sorts into the middle of those in view
        let now = keep_places(&old, list(&[1, 2, 3, 35, 4, 5, 6]), Shown { above: 2, on_screen: 2 });
        assert_eq!(order(&now), [1, 2, 3, 4, 35, 5, 6]);
    }

    #[test]
    fn with_nothing_in_view_the_whole_list_takes_the_new_order() {
        let old = list(&[1, 2, 3]);
        let now = keep_places(&old, list(&[3, 2, 1]), Shown::default());
        assert_eq!(order(&now), [3, 2, 1]);
        // a list that scrolled past is not an error either
        let now = keep_places(&old, list(&[3, 2, 1]), Shown { above: 99, on_screen: 99 });
        assert_eq!(order(&now), [3, 2, 1]);
    }

    #[test]
    fn a_rejected_suggestion_keeps_its_tile_where_it_is_however_the_new_order_sorts_it() {
        // faces 1..=6 with a suggestion each, 2 3 4 in view; 3's name was rejected, so it now sorts with the look-alikes at the
        // end, and 6 (below the screen) moves up into the order without it
        let mut old = list(&[1, 2, 3, 4, 5, 6]);
        for f in &mut old.faces {
            f.suggestion = Some("Jane".into());
        }
        let mut new = list(&[1, 2, 4, 5, 6, 3]);
        for f in new.faces.iter_mut().filter(|f| f.photo != 3) {
            f.suggestion = Some("Jane".into());
        }
        let now = keep_places(&old, new, Shown { above: 1, on_screen: 3 });
        assert_eq!(order(&now), [1, 2, 3, 4, 5, 6], "nothing in view moved");
        assert_eq!(now.faces[2].suggestion, None, "the rejected tile is a question mark in its place");
    }

    #[test]
    fn what_the_new_list_says_of_a_face_in_view_is_used_in_its_old_place() {
        let old = list(&[1, 2, 3]);
        let mut new = list(&[3, 2, 1]);
        new.faces[1].suggestion = Some("Jane".into());
        new.total = 7;
        let now = keep_places(&old, new, Shown { above: 0, on_screen: 3 });
        assert_eq!((order(&now), now.faces[1].suggestion.as_deref(), now.total), (vec![1, 2, 3], Some("Jane"), 7));
    }

    /// A stack of the faces `(photo, 0)` for the photos given, shown by the first.
    fn stack(photos: &[u64]) -> UnnamedFace {
        let mut head = face(photos[0], 0, None);
        head.stack = photos.iter().map(|p| StackFace { photo: *p, index: 0, rect: head.rect, view: head.view }).collect();
        head
    }

    fn entries_of(l: &Unnamed) -> Vec<Vec<u64>> {
        l.faces.iter().map(|f| f.keys().iter().map(|k| k.0).collect()).collect()
    }

    #[test]
    fn the_engines_answer_may_hold_stacks_and_a_stack_of_fewer_than_two_faces_is_a_single_face() {
        let rect = json!({"x0": 0.1, "y0": 0.1, "x1": 0.3, "y1": 0.4});
        let v = json!({"total": 5, "ready": true, "faces": [
            {"photo": 1, "index": 0, "rect": rect, "stack": {"count": 3, "faces": [
                [1, 0, 0.1, 0.1, 0.3, 0.4], [2, 1, 0.1, 0.1, 0.3, 0.4], [3, 0, 0.1, 0.1, 0.3, 0.4]]}},
            {"photo": 4, "index": 0, "rect": rect, "stack": {"count": 1, "faces": [[4, 0, 0.1, 0.1, 0.3, 0.4]]}},
            {"photo": 5, "index": 0, "rect": rect},
        ]});
        let l = parse(&v);
        assert_eq!(entries_of(&l), [vec![1, 2, 3], vec![4], vec![5]]);
        assert_eq!((l.faces[0].count(), l.faces[1].count(), l.face_count(), l.faces[0].is_stack(), l.faces[1].is_stack()), (3, 1, 5, true, false));
        assert_eq!(l.all_keys().collect::<Vec<_>>(), [(1, 0), (2, 1), (3, 0), (4, 0), (5, 0)], "the faces in stacks are in the list too");
    }

    #[test]
    fn a_face_of_a_stack_is_shown_by_the_box_the_engine_gives_it_as_a_single_face_is() {
        let rect = json!({"x0": 0.1, "y0": 0.1, "x1": 0.3, "y1": 0.4});
        // (`[photo, index, box, view box]`; the view box is left out of the last, which then shows by its box)
        let v = json!({"total": 3, "ready": true, "faces": [
            {"photo": 1, "index": 0, "rect": rect, "stack": {"count": 3, "faces": [
                [1, 0, 0.1, 0.1, 0.3, 0.4, 0.05, 0.05, 0.35, 0.45], [2, 1, 0.2, 0.2, 0.4, 0.5, 0.15, 0.15, 0.45, 0.55],
                [3, 0, 0.1, 0.1, 0.3, 0.4], [3, "x"], {"photo": 9, "index": 0, "rect": rect}]}},
        ]});
        let l = parse(&v);
        assert_eq!(entries_of(&l), [vec![1, 2, 3]], "a face that cannot be read is left out");
        let s = &l.faces[0].stack;
        assert_eq!((s[0].view.x0, s[0].rect.x0), (0.05, 0.1), "the view is not the raw box");
        assert_eq!((s[1].view.x0, s[1].rect.x0), (0.15, 0.2));
        assert_eq!(s[2].view, s[2].rect, "an engine that says no view leaves the box");
    }

    #[test]
    fn faces_that_became_a_stack_leave_one_tile_in_the_place_of_the_first_of_them() {
        let old = list(&[1, 2, 3, 4, 5, 6]);
        // 3 4 5 are in view and now one stack; the engine sorts the stack first
        let new = Unnamed { faces: vec![stack(&[3, 4, 5]), face(1, 0, None), face(2, 0, None), face(6, 0, None)], total: 6, ..list(&[]) };
        let now = keep_places(&old, new, Shown { above: 2, on_screen: 3 });
        assert_eq!(entries_of(&now), [vec![1], vec![2], vec![3, 4, 5], vec![6]], "one tile where 3 was, and what came after it moved up");
    }

    #[test]
    fn a_stack_that_grows_or_changes_its_most_typical_face_keeps_its_place() {
        let old = Unnamed { faces: vec![face(1, 0, None), stack(&[3, 4]), face(2, 0, None)], total: 4, ..list(&[]) };
        // 7 joined and 4 is the most typical now
        let new = Unnamed { faces: vec![stack(&[4, 3, 7]), face(2, 0, None), face(1, 0, None)], total: 5, ..list(&[]) };
        let now = keep_places(&old, new, Shown { above: 0, on_screen: 3 });
        assert_eq!(entries_of(&now), [vec![1], vec![4, 3, 7], vec![2]]);
    }

    #[test]
    fn a_stack_that_lost_a_face_keeps_its_place_and_the_face_taken_out_is_a_tile_out_of_the_way() {
        let old = Unnamed { faces: vec![face(1, 0, None), stack(&[3, 4, 5]), face(2, 0, None)], total: 5, ..list(&[]) };
        // 3 was taken out of the stack: the engine lists it as a face of its own, last for now
        let new = Unnamed { faces: vec![stack(&[4, 5]), face(1, 0, None), face(2, 0, None), face(3, 0, None)], total: 5, ..list(&[]) };
        let now = keep_places(&old, new, Shown { above: 0, on_screen: 3 });
        assert_eq!(entries_of(&now), [vec![1], vec![4, 5], vec![2], vec![3]], "the stack is where it was; no other tile moved");
    }

    #[test]
    fn the_entries_on_screen_are_counted_from_the_cells_and_an_open_stack_is_one_entry() {
        let c = [Cell::Entry(0), Cell::Entry(1), Cell::Member { entry: 1, face: 0 }, Cell::Member { entry: 1, face: 1 }, Cell::Entry(2)];
        // the screen starts at the stack's second face: the stack is in view, only the entry before it is above
        assert_eq!(shown_cells(&c, 3, 5), Shown { above: 1, on_screen: 2 });
        assert_eq!(shown_cells(&c, 0, 2), Shown { above: 0, on_screen: 2 });
        assert_eq!(shown_cells(&c, 4, 5), Shown { above: 2, on_screen: 1 });
    }

    #[test]
    fn an_open_stack_is_followed_by_its_other_faces_in_the_cells_its_own_tile_being_the_first() {
        let l = Unnamed { faces: vec![face(1, 0, None), stack(&[3, 4]), face(2, 0, None)], total: 4, ..list(&[]) };
        let none = std::collections::HashSet::new();
        assert_eq!(cells(&l, &none), [Cell::Entry(0), Cell::Entry(1), Cell::Entry(2)]);
        let open: std::collections::HashSet<FaceKey> = [(4, 0)].into_iter().collect();
        assert_eq!(
            cells(&l, &open),
            [Cell::Entry(0), Cell::Entry(1), Cell::Member { entry: 1, face: 1 }, Cell::Entry(2)],
            "a stack of two faces is two cells, not three"
        );
    }

    #[test]
    fn a_question_mark_stack_stays_one_stack_while_the_scan_adds_a_face_or_one_of_its_faces_goes() {
        let old = Unnamed { faces: vec![face(1, 0, None), stack(&[3, 4, 5]), face(2, 0, None)], total: 5, ..list(&[]) };
        let shown = Shown { above: 0, on_screen: 3 };
        let held = |_: &UnnamedFace| true;
        // the suggestion was rejected for all three: until the run stacks them again the engine lists them one by one, and the
        // scan found a face (7) meanwhile
        let singles = Unnamed {
            faces: vec![face(1, 0, None), face(3, 0, None), face(4, 0, None), face(5, 0, None), face(7, 0, None), face(2, 0, None)],
            total: 6,
            ..list(&[])
        };
        let now = keep_places_held(&old, singles, shown, &held);
        assert_eq!(entries_of(&now), [vec![1], vec![3, 4, 5], vec![2], vec![7]], "{:?}", entries_of(&now));
        // one of the faces was named (or its box removed) meanwhile: the others are still the stack, in its place
        let one_gone = Unnamed { faces: vec![face(1, 0, None), face(3, 0, None), face(5, 0, None), face(2, 0, None)], total: 4, ..list(&[]) };
        let now = keep_places_held(&old, one_gone, shown, &held);
        assert_eq!(entries_of(&now), [vec![1], vec![3, 5], vec![2]], "{:?}", entries_of(&now));
        assert_eq!(now.faces[1].count(), 2);
        // the stack's first face is the one that went: the stack is shown by the next one
        let head_gone = Unnamed { faces: vec![face(1, 0, None), face(4, 0, None), face(5, 0, None), face(2, 0, None)], total: 4, ..list(&[]) };
        let now = keep_places_held(&old, head_gone, shown, &held);
        assert_eq!(entries_of(&now), [vec![1], vec![4, 5], vec![2]]);
        assert_eq!((now.faces[1].photo, now.faces[1].is_stack()), (4, true), "the head is a face the stack still holds");
        // the engine stacks all of them, with the new face, again: that stack is the one in place
        let again = Unnamed { faces: vec![stack(&[3, 4, 5, 7]), face(1, 0, None), face(2, 0, None)], total: 5, ..list(&[]) };
        let now = keep_places_held(&old, again, shown, &held);
        assert_eq!(entries_of(&now), [vec![1], vec![3, 4, 5, 7], vec![2]]);
    }

    #[test]
    fn each_face_of_an_open_stack_carries_the_stacks_suggestion_unless_it_was_rejected_for_that_face_in_this_visit() {
        let mut head = stack(&[3, 4, 5]);
        head.suggestion = Some("Jane".into());
        let l = Unnamed { faces: vec![face(1, 0, None), head], total: 4, ..list(&[]) };
        let open: std::collections::HashSet<FaceKey> = [(3, 0), (4, 0), (5, 0)].into_iter().collect();
        let mut rejected = super::super::person::Rejected::default();
        let named = |o: &Vec<Entry>| o.iter().map(|e| (e.key.0, e.suggestion.as_deref().map(str::to_string))).collect::<Vec<_>>();
        let jane = |s: &str| Some(s.to_string());
        // closed: one entry for the stack, holding its faces
        let closed = entries(&l, &rejected);
        assert_eq!((closed.len(), closed[1].members.len()), (2, 3));
        // open: an entry for each face, each with the suggestion, and the stack's own tile is the first of them
        let o = entries_open(&l, &rejected, &open);
        assert_eq!(named(&o), [(1, None), (3, jane("Jane")), (4, jane("Jane")), (5, jane("Jane"))]);
        assert!(o.iter().all(|e| e.members.is_empty()), "each is a single face");
        // the suggestion rejected for one face: that face says "?", the others still say it
        rejected.remember(&super::super::person::Face { photo: 4, index: 0, rect: l.faces[1].view, score: 0.0 }, 1);
        let o = entries_open(&l, &rejected, &open);
        assert_eq!(named(&o), [(1, None), (3, jane("Jane")), (4, None), (5, jane("Jane"))]);
        // and the arrow through the last face counts the faces that still say it
        assert_eq!(suggested_in(&o, 3), 2);
    }

    #[test]
    fn a_stack_that_was_named_closes_its_gap() {
        let old = Unnamed { faces: vec![face(1, 0, None), stack(&[3, 4]), face(2, 0, None)], total: 4, ..list(&[]) };
        let new = Unnamed { faces: vec![face(1, 0, None), face(2, 0, None)], total: 2, ..list(&[]) };
        let now = keep_places(&old, new, Shown { above: 0, on_screen: 3 });
        assert_eq!(entries_of(&now), [vec![1], vec![2]]);
    }

    #[test]
    fn the_subtitle_mentions_stacks_only_when_the_list_has_some() {
        let with = Unnamed { faces: vec![stack(&[1, 2]), face(3, 0, None)], total: 3, ready: true, complete: true, ..Default::default() };
        let without = Unnamed { faces: vec![face(3, 0, None)], ..with.clone() };
        assert!(subtitle(&with, 0).contains("stack of faces that are almost certainly the same person"), "{}", subtitle(&with, 0));
        assert!(!subtitle(&without, 0).contains("stack"));
    }

    #[test]
    fn with_stacks_first_the_subtitle_says_the_likeliest_names_only_of_single_faces_that_have_one() {
        let mut named = stack(&[1, 2]);
        named.suggestion = Some("Ann".into());
        let list = Unnamed { faces: vec![named, face(3, 0, None)], total: 3, ready: true, complete: true, stacks_first: true, ..Default::default() };
        let only_the_stack = subtitle(&list, 0);
        assert!(only_the_stack.starts_with("Stacks come first") && !only_the_stack.contains("likeliest"), "{only_the_stack}");
        let single = Unnamed { faces: vec![list.faces[0].clone(), face(3, 0, Some("Bob"))], ..list.clone() };
        assert!(subtitle(&single, 0).contains("then single faces, the likeliest names first"), "{}", subtitle(&single, 0));
    }
}
