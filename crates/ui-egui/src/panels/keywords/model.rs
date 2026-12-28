//! The selection's keywords and how their chips are laid out in lines, without any drawing.

use lightcraft_catalog::{Catalog, PhotoId};

use super::capsule::EDGES;

/// A keyword of the selection, as a chip shows it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Chip {
    /// The keyword, spelled as the library spells it.
    pub path: String,
    /// Selected photos that have it.
    pub have: usize,
    /// Selected photos.
    pub of: usize,
}

impl Chip {
    /// Every selected photo has it.
    pub fn on_all(&self) -> bool {
        self.have >= self.of
    }
}

/// The selected photos, each once, those the library has: what "N of M" counts.
pub(crate) fn distinct<'a>(catalog: &'a Catalog, photos: &[PhotoId]) -> Vec<&'a lightcraft_catalog::Photo> {
    let mut seen = std::collections::HashSet::new();
    photos.iter().filter(|id| seen.insert(**id)).filter_map(|id| catalog.photo(*id).map(|p| &**p)).collect()
}

/// The keywords of the selected `photos`, each once whatever its case, with how many of them have
/// it; by name.
pub(crate) fn chips(catalog: &Catalog, photos: &[PhotoId]) -> Vec<Chip> {
    use lightcraft_catalog::keywords::clean;
    let photos = distinct(catalog, photos);
    // by lower-case keyword: as first seen, and the photos with it (each once)
    let mut have: std::collections::BTreeMap<String, (String, usize)> = Default::default();
    let mut seen = std::collections::HashSet::new();
    for p in &photos {
        seen.clear();
        for k in &p.meta.keywords {
            let k = clean(k);
            if k.is_empty() || !seen.insert(k.to_lowercase()) {
                continue;
            }
            have.entry(k.to_lowercase()).or_insert_with(|| (k.clone(), 0)).1 += 1;
        }
    }
    // spelled as the keyword list spells it, else as first seen (no scan of the library)
    have.into_values().map(|(k, n)| Chip { path: catalog.listed_path(&k).map(str::to_string).unwrap_or(k), have: n, of: photos.len() }).collect()
}

/// The keyword `path` as a screen reader says it: its own name first, then where it is.
pub(super) fn spoken_name(path: &str) -> String {
    use lightcraft_catalog::keywords::{SEP, one_line};
    let path = one_line(path);
    match path.rsplit_once(SEP) {
        Some((parents, name)) => crate::i18n::tr_format!("{name}, in {parents}", name = name, parents = parents.replace(SEP, ", ")),
        None => path.to_string(),
    }
}

/// Keywords of the selection that are inside the same keyword, as the grouped box shows them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Group {
    /// The keyword they are inside, spelled as the first of them spells it; empty for the keywords
    /// that share none with another.
    pub parent: String,
    /// Each keyword's name below `parent`, and its chip.
    pub chips: Vec<(String, Chip)>,
}

/// The chips grouped by the keyword they are inside: the deepest one a chip shares with another
/// chip ("Places|Italy" for "Places|Italy|Rome" next to "Places|Italy|Venice"; "Transport" for
/// "Transport|Rail|Night Train" next to "Transport|Ferry"). Those that share none come first, in a group
/// without a parent; then the groups by name, each in the chips' order.
pub(crate) fn grouped(chips: &[Chip]) -> Vec<Group> {
    use lightcraft_catalog::keywords::SEP;
    let sep = SEP.to_string();
    // a path's first `depth` levels, and the rest
    let head = |levels: &[&str], depth: usize| levels.get(..depth).unwrap_or_default().join(&sep);
    let tail = |levels: &[&str], depth: usize| levels.get(depth..).unwrap_or_default().join(&sep);
    // how many chips are inside each keyword (by its lower-case path)
    let mut inside: std::collections::HashMap<String, usize> = Default::default();
    for c in chips {
        let levels: Vec<&str> = c.path.split(SEP).collect();
        for depth in 1..levels.len() {
            *inside.entry(head(&levels, depth).to_lowercase()).or_default() += 1;
        }
    }
    let mut groups: std::collections::BTreeMap<String, Group> = Default::default();
    for c in chips {
        let levels: Vec<&str> = c.path.split(SEP).collect();
        let shared = |depth: &usize| inside.get(&head(&levels, *depth).to_lowercase()).is_some_and(|n| *n > 1);
        let depth = (1..levels.len()).rev().find(shared).unwrap_or(0);
        let parent = head(&levels, depth);
        // (ordered level by level: "Port › Docks" follows "Port", before "Portugal")
        let key = parent.to_lowercase().replace(SEP, "\u{1}");
        groups.entry(key).or_insert_with(|| Group { parent, chips: Vec::new() }).chips.push((tail(&levels, depth), c.clone()));
    }
    groups.into_values().collect()
}

/// A chip's label within `room` (as `measure` measures text): the keyword's path with " › "
/// between its levels, and an asterisk when it is `partial`. Too long, it is cut from the front so
/// that the keyword's own name and the asterisk stay ("…Lisbon › Belém tower *").
pub(super) fn chip_label(path: &str, partial: bool, room: f32, measure: impl Fn(&str) -> f32) -> String {
    let full = path.replace('|', " › ");
    let marker = if partial { " *" } else { "" };
    let whole = format!("{full}{marker}");
    if measure(&whole) <= room {
        return whole;
    }
    // the longest end of the path that fits after "…"
    let chars: Vec<char> = full.chars().collect();
    let mut best = format!("…{marker}");
    for start in (0..chars.len()).rev() {
        let tail: String = chars.get(start..).map(|c| c.iter().collect()).unwrap_or_default();
        let candidate = format!("…{}{marker}", tail.trim_start());
        if measure(&candidate) > room {
            break;
        }
        best = candidate;
    }
    best
}

/// What a capsule shows of the keyword path `name` within `room` (as `measure` measures text): the levels above, each
/// followed by " › ", and the keyword's own name. Too long, it loses its upper levels first ("… › Italy › Rome", then
/// "… › Rome", then "Rome"); only a name that is too long by itself is cut, at its end.
pub(super) fn capsule_name(name: &str, room: f32, measure: impl Fn(&str) -> f32) -> (String, String) {
    let name = lightcraft_catalog::keywords::one_line(name);
    let (above, own) = name.rsplit_once('|').map_or((None, &*name), |(above, own)| (Some(above), own));
    if let Some(above) = above {
        let levels: Vec<&str> = above.split('|').collect();
        for cut in 0..=levels.len() {
            let left = levels.iter().skip(cut).copied();
            let shown: String = (cut > 0).then_some("…").into_iter().chain(left).flat_map(|level| [level, " › "]).collect();
            if measure(&format!("{shown}{own}")) <= room {
                return (shown, own.to_owned());
            }
        }
    }
    if measure(own) <= room {
        return (String::new(), own.to_owned());
    }
    let mut best = "…".to_owned();
    let mut start = String::new();
    for c in own.chars() {
        start.push(c);
        let cut = format!("{}…", start.trim_end());
        if measure(&cut) > room {
            break;
        }
        best = cut;
    }
    (String::new(), best)
}

/// When a list is shortened, only this many chips are measured for it: more than the lines it
/// can show hold in rows `avail` wide, however short their names are. The others are planned a
/// line each, past the lines shown.
pub(super) fn measured(avail: f32) -> usize {
    // the narrowest chip: its edges and a letter
    let narrowest = EDGES + 4.0;
    let row = if avail.is_finite() && avail > narrowest { ((avail / narrowest) as usize).min(4096) } else { 1 };
    row.saturating_add(1).saturating_mul(LINES + SLACK + 1)
}

/// The lines of the whole-name box, planned from the `widths` of its first chips (all of them when
/// `all` is asked for), of `total` chips in all. "Show N More" counts every chip not shown, planned or
/// not. A shortened list is given at least [`measured`] chips, more than its lines can hold.
pub(super) fn path_lines(widths: Vec<f32>, total: usize, avail: f32, gap: f32, all: bool) -> Vec<Line> {
    let mut out = lines(&[(false, widths)], avail, gap, all);
    let shown: usize = out.iter().map(|l| if let Line::Chips(_, row) = l { row.len() } else { 0 }).sum();
    match out.last_mut() {
        Some(Line::More(left)) => *left = total.saturating_sub(shown),
        // (chips left out of the plan are never dropped unsaid)
        _ if shown < total && !all => out.push(Line::More(total - shown)),
        _ => {}
    }
    out
}

/// Items `widths` wide laid out left to right in rows `avail` wide, `gap` apart: the items of each
/// row. An item wider than a row has a row to itself.
fn rows_of(widths: &[f32], avail: f32, gap: f32) -> Vec<std::ops::Range<usize>> {
    let mut rows = Vec::new();
    let (mut start, mut used) = (0, 0.0_f32);
    for (i, w) in widths.iter().enumerate() {
        let w = if w.is_finite() { w.max(0.0) } else { 0.0 };
        if i > start && used + gap + w > avail {
            rows.push(start..i);
            (start, used) = (i, w);
        } else {
            used = if i == start { w } else { used + gap + w };
        }
    }
    if start < widths.len() {
        rows.push(start..widths.len());
    }
    rows
}

/// A line of the box (the whole-name box has no headings).
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Line {
    /// The name of a group's parent.
    Heading(usize),
    /// Chips of a group (by their place in it).
    Chips(usize, std::ops::Range<usize>),
    /// "Show N More": this many chips are not shown.
    More(usize),
    /// "Show Fewer", under a list shown whole that would otherwise be shortened.
    Fewer,
}

/// The box shows this many lines of a long list (then "Show N More")…
const LINES: usize = 8;
/// …but a list only this many lines longer is shown whole: "Show 1 More" saves nothing.
const SLACK: usize = 2;

/// Whether the chip at `at` of group `group` is on one of `lines`.
pub(super) fn is_shown(lines: &[Line], group: usize, at: usize) -> bool {
    lines.iter().any(|line| matches!(line, Line::Chips(g, row) if *g == group && row.contains(&at)))
}

/// The lines of the grouped box: for each group whether it has a heading and how wide its chips
/// are, in rows `avail` wide with chips `gap` apart. A list longer than [`LINES`] + [`SLACK`]
/// lines stops after [`LINES`] and says how many chips are left, unless `all` of it is asked for.
pub(super) fn lines(groups: &[(bool, Vec<f32>)], avail: f32, gap: f32, all: bool) -> Vec<Line> {
    let mut out = Vec::new();
    for (g, (heading, widths)) in groups.iter().enumerate() {
        if widths.is_empty() {
            continue;
        }
        if *heading {
            out.push(Line::Heading(g));
        }
        out.extend(rows_of(widths, avail, gap).into_iter().map(|row| Line::Chips(g, row)));
    }
    if out.len() <= LINES + SLACK {
        return out;
    }
    if all {
        out.push(Line::Fewer);
        return out;
    }
    out.truncate(LINES);
    if matches!(out.last(), Some(Line::Heading(_))) {
        out.pop();
    }
    let count = |lines: &[Line]| lines.iter().map(|l| if let Line::Chips(_, row) = l { row.len() } else { 0 }).sum::<usize>();
    let total: usize = groups.iter().map(|(_, widths)| widths.len()).sum();
    let left = total.saturating_sub(count(&out));
    out.push(Line::More(left));
    out
}

#[cfg(test)]
mod tests {
    use lightcraft_catalog::Op;

    use super::super::on_photo::GAP;
    use super::super::tests_library::{library, shown};
    use super::super::will_export;
    use super::*;

    /// The chips are the keywords of every selected photo, by name, each saying how many of the
    /// selected photos have it.
    #[test]
    fn the_chips_are_the_selections_keywords() {
        let (c, ids) = library(&[&["travel|Italy", "beach"], &["beach", "Weddings"], &["sea"]]);
        assert_eq!(shown(&chips(&c, &ids[..2])), [("beach", 2, 2), ("travel|Italy", 1, 2), ("Weddings", 1, 2)]);
        assert!(chips(&c, &ids[..2])[0].on_all() && !chips(&c, &ids[..2])[1].on_all());
        assert_eq!(shown(&chips(&c, &ids[2..])), [("sea", 1, 1)]);
        assert!(chips(&c, &[]).is_empty());
    }

    /// A keyword two photos spell differently is one chip, spelled as the library spells it.
    #[test]
    fn a_keyword_spelled_two_ways_is_one_chip() {
        let (c, ids) = library(&[&["Beach"], &["beach"], &["BEACH", "beach"]]);
        assert_eq!(shown(&chips(&c, &ids)), [("Beach", 3, 3)]);
    }

    /// A chip too long for its row is cut from the front: the keyword's own name and the asterisk
    /// of a partial one stay.
    #[test]
    fn a_long_chip_keeps_its_name_and_asterisk() {
        let chars = |s: &str| s.chars().count() as f32;
        assert_eq!(chip_label("travel|Lisbon", false, 40.0, chars), "travel › Lisbon");
        assert_eq!(chip_label("travel|Lisbon", true, 40.0, chars), "travel › Lisbon *");
        let cut = chip_label("Places|Portugal|Lisbon|Belém tower", true, 24.0, chars);
        assert_eq!(cut, "…Lisbon › Belém tower *");
        assert!(chars(&cut) <= 24.0);
        assert!(chip_label("Places|Lisbon", false, 4.0, chars).starts_with('…'), "even with hardly any room");
    }

    /// A keyword too long for its row loses its upper levels first; its own name is cut only when it is too long by itself.
    #[test]
    fn a_long_path_loses_its_upper_levels_before_its_own_name() {
        let chars = |s: &str| s.chars().count() as f32;
        let shown = |room: f32| {
            let (above, own) = capsule_name("Places|Portugal|Lisbon|Belém tower", room, chars);
            assert!(chars(&above) + chars(&own) <= room, "{above}{own}");
            (above, own)
        };
        let whole = |above: &str| (above.to_owned(), "Belém tower".to_owned());
        assert_eq!(shown(40.0), whole("Places › Portugal › Lisbon › "));
        assert_eq!(shown(36.0), whole("… › Portugal › Lisbon › "));
        assert_eq!(shown(24.0), whole("… › Lisbon › "));
        assert_eq!(shown(16.0), whole("… › "));
        assert_eq!(shown(12.0), whole(""));
        assert_eq!(shown(6.0), (String::new(), "Belém…".to_owned()));
        assert_eq!(capsule_name("sea", 40.0, chars), (String::new(), "sea".to_owned()));
    }

    /// A photo listed twice in the selection counts once, and one that isn't in the library not at
    /// all: "On 1 of 2", not "On 2 of 4".
    #[test]
    fn the_counts_are_of_photos_not_ids() {
        let (c, ids) = library(&[&["beach"], &["sea"]]);
        let selection = [ids[0], ids[0], ids[1], PhotoId(999)];
        assert_eq!(shown(&chips(&c, &selection)), [("beach", 1, 2), ("sea", 1, 2)]);
        assert_eq!(shown(&will_export(&c, &selection)), [("beach", 1, 2), ("sea", 1, 2)]);
        let ticks = crate::panels::keyword_list::Ticks::of(&c, &selection);
        assert_eq!(ticks.tick("beach"), crate::panels::keyword_list::Tick::Some);
        assert_eq!(crate::panels::keyword_list::Ticks::of(&c, &[ids[0], ids[0]]).tick("beach"), crate::panels::keyword_list::Tick::All);
    }

    /// A keyword All Keywords has is spelled as it spells it.
    #[test]
    fn a_listed_keyword_is_spelled_as_listed() {
        use lightcraft_catalog::keywords::KeywordInfo;
        let (mut c, ids) = library(&[&["beach"]]);
        c.apply(Op::SetKeyword { path: "Beach".into(), info: Some(KeywordInfo::default()) }).unwrap();
        assert_eq!(shown(&chips(&c, &ids)), [("Beach", 1, 1)]);
    }

    fn chip_of(path: &str) -> Chip {
        Chip { path: path.into(), have: 1, of: 1 }
    }

    fn groups_of(paths: &[&str]) -> Vec<(String, Vec<String>)> {
        let chips: Vec<Chip> = paths.iter().map(|p| chip_of(p)).collect();
        grouped(&chips).into_iter().map(|g| (g.parent, g.chips.into_iter().map(|(name, _)| name).collect())).collect()
    }

    /// Given keywords inside the same keyword, when the box groups them, then they share a line
    /// naming that keyword and each says only what is below it; a keyword alone below its parent
    /// joins the nearest keyword it shares with another, and one that shares none comes first
    /// under no name.
    #[test]
    fn keywords_group_under_the_keyword_they_share() {
        let got = groups_of(&[
            "beach",
            "Places|Italy|Florence",
            "Places|Italy|Rome",
            "Places|Portugal|Lisbon",
            "Places|Portugal|Porto",
            "Transport|Ferry",
            "Transport|Rail|Night Train",
        ]);
        let want: Vec<(String, Vec<String>)> = [
            ("", vec!["beach"]),
            ("Places|Italy", vec!["Florence", "Rome"]),
            ("Places|Portugal", vec!["Lisbon", "Porto"]),
            ("Transport", vec!["Ferry", "Rail|Night Train"]),
        ]
        .into_iter()
        .map(|(p, c)| (p.to_string(), c.into_iter().map(str::to_string).collect()))
        .collect();
        assert_eq!(got, want);
    }

    /// A keyword and one inside it are both inside their shared parent; a hierarchy with one
    /// keyword stays whole, under no name; spelling differences of the parent don't split a group.
    #[test]
    fn grouping_holds_at_the_edges() {
        assert_eq!(groups_of(&["A|B", "A|B|C"]), [("A".to_string(), vec!["B".to_string(), "B|C".to_string()])]);
        assert_eq!(groups_of(&["Places|Portugal|Lisbon"]), [(String::new(), vec!["Places|Portugal|Lisbon".to_string()])]);
        assert_eq!(groups_of(&["Places|Rome", "places|Athens"]), [("Places".to_string(), vec!["Rome".to_string(), "Athens".to_string()])]);
        assert_eq!(groups_of(&["İstanbul|Köprü", "i̇stanbul|Kule"]).len(), 1, "a parent whose lower case is longer");
        assert!(groups_of(&[]).is_empty());
        // every chip is in exactly one group
        let paths = ["a", "a|b", "a|b|c", "a|d", "e|f", "g"];
        let n: usize = groups_of(&paths).iter().map(|(_, c)| c.len()).sum();
        assert_eq!(n, paths.len());
    }

    /// Chips fill a row until the next would not fit; one wider than the row has a row to itself,
    /// and widths that are not numbers don't break the layout.
    #[test]
    fn chips_fill_rows() {
        assert_eq!(rows_of(&[40.0, 40.0, 40.0], 100.0, 6.0), [0..2, 2..3]);
        assert_eq!(rows_of(&[40.0, 54.0], 100.0, 6.0).len(), 1, "exactly fits");
        assert_eq!(rows_of(&[300.0, 20.0], 100.0, 6.0), [0..1, 1..2]);
        assert_eq!(rows_of(&[20.0, 300.0, 20.0], 100.0, 6.0), [0..1, 1..2, 2..3]);
        assert!(rows_of(&[], 100.0, 6.0).is_empty());
        assert_eq!(rows_of(&[f32::NAN, f32::INFINITY, 10.0], 100.0, 6.0).iter().map(|r| r.len()).sum::<usize>(), 3);
        assert_eq!(rows_of(&[10.0, 10.0], 0.0, 6.0), [0..1, 1..2], "no room at all");
    }

    /// Given a whole-name list of 15,000 chips planned from only the first ones it can show, when
    /// it is shortened, then "Show N More" counts every chip not shown, planned or not; and a plan
    /// that fits its lines still says what was left out of it.
    #[test]
    fn a_shortened_whole_name_list_counts_the_chips_it_did_not_plan() {
        let total = 15_000;
        let (avail, narrow) = (300.0, 40.0);
        let planned = measured(avail);
        assert!(planned < total);
        let plan = path_lines(vec![narrow; planned], total, avail, GAP, false);
        let shown: usize = plan.iter().map(|l| if let Line::Chips(_, row) = l { row.len() } else { 0 }).sum();
        assert!(shown > 0 && shown < planned, "{shown} of {planned}");
        assert_eq!(plan.last(), Some(&Line::More(total - shown)), "{plan:?}");
        // a plan that would fit its lines (here: one chip) still counts the rest
        assert_eq!(path_lines(vec![narrow], 3, avail, GAP, false).last(), Some(&Line::More(2)));
        // asked for whole, every chip is planned and nothing is counted
        let whole = path_lines(vec![narrow; 200], 200, avail, GAP, true);
        assert!(!whole.iter().any(|l| matches!(l, Line::More(_))));
    }

    /// Given a list of more than LINES + SLACK lines, when it isn't asked for whole, then LINES
    /// lines show and the rest is counted; a heading is never the last line shown. Asked for
    /// whole, it ends in "Show Fewer". A shorter list is shown as it is.
    #[test]
    fn a_long_list_is_shortened_and_says_how_much_is_left() {
        // a heading and 3 chips, a heading and 9 (one chip a row): 14 lines
        let groups = vec![(true, vec![90.0; 3]), (true, vec![90.0; 9])];
        let short = lines(&groups, 100.0, 6.0, false);
        assert_eq!(short.len(), LINES + 1, "{short:?}");
        assert_eq!(short.last(), Some(&Line::More(6)), "3 + 3 chips shown: {short:?}");
        let whole = lines(&groups, 100.0, 6.0, true);
        assert_eq!(whole.len(), 15);
        assert_eq!(whole.last(), Some(&Line::Fewer));
        // the eighth line would be the second group's heading: it goes too
        let cut = lines(&[(false, vec![90.0; 7]), (true, vec![90.0; 6])], 100.0, 6.0, false);
        assert_eq!(cut.len(), LINES, "{cut:?}");
        assert_eq!(cut.last(), Some(&Line::More(6)));
        assert!(cut.iter().all(|l| !matches!(l, Line::Heading(_))), "{cut:?}");
        // within the slack: whole, with neither button
        let fits = lines(&[(true, vec![90.0; 9])], 100.0, 6.0, false);
        assert_eq!(fits.len(), 10);
        assert!(fits.iter().all(|l| matches!(l, Line::Heading(_) | Line::Chips(..))));
        assert_eq!(lines(&[(true, vec![90.0; 9])], 100.0, 6.0, true), fits, "nothing to show fewer of");
        assert!(lines(&[], 100.0, 6.0, false).is_empty());
        assert!(lines(&[(true, vec![])], 100.0, 6.0, false).is_empty(), "a group without chips has no heading");
    }

    /// Groups follow the tree: a keyword's groups come right after it, before a keyword whose name
    /// merely starts the same.
    #[test]
    fn groups_are_in_the_trees_order() {
        let parents: Vec<String> =
            groups_of(&["Portugal|a", "Portugal|b", "Port|Docks|j", "Port|Docks|k", "Port|x", "Port|y"]).into_iter().map(|(p, _)| p).collect();
        assert_eq!(parents, ["Port", "Port|Docks", "Portugal"]);
    }

    /// However wide the box, more chips are measured than a shortened list can show: the lines
    /// shown are planned with their real widths.
    #[test]
    fn enough_chips_are_measured_for_the_lines_shown() {
        for avail in [0.0, 60.0, 224.0, 474.0, 1500.0, 6000.0, f32::NAN, f32::INFINITY, -5.0] {
            let limit = measured(avail);
            assert!(limit > LINES + SLACK, "{avail}: {limit}");
            if avail.is_finite() && avail > 0.0 {
                // the narrowest chips there can be, a gap apart: those of the lines shown
                let narrowest = EDGES + 4.0;
                let fit = (LINES + SLACK + 1) * ((avail / (narrowest + GAP)) as usize + 1);
                assert!(limit >= fit, "{avail}: {limit} < {fit}");
            }
        }
        // a wide box: the lines shown are full rows, not one chip each past the 128th
        let widths = vec![40.0; 300];
        let limit = measured(1500.0);
        let planned: Vec<f32> = widths.iter().enumerate().map(|(i, w)| if i < limit { *w } else { 1500.0 }).collect();
        assert_eq!(lines(&[(false, planned)], 1500.0, GAP, false), lines(&[(false, widths)], 1500.0, GAP, false));
    }
}
