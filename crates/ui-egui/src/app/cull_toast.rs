//! The one confirmation for a rating, flag, color label or keywords that changed, a keyword set chosen or
//! metadata pasted: [`LightcraftApp::run`] calls it for the command that just succeeded, so a key (plain, Shift,
//! an alias, `[` / `]`, the backtick), a menu row, a button and the control channel all say the same thing and no
//! key handler needs a toast of its own.
//!
//! The text names what the photos hold *now* ("Rated ★★★", "Flagged as Pick", "Red Label"), read before
//! Auto Advance or Shift moves on, and says how many photos it acted on when that is more than one.
//! Keywords say what was done ("Added Museum", "Removed Museum"), by their own name without the levels above it.

use lightcraft_catalog::{ColorLabel, Flag, PhotoId};
use serde_json::Value;

use super::LightcraftApp;
use crate::i18n;

/// Whether `id` is a command whose success this module confirms.
fn confirms(id: &str) -> bool {
    matches!(
        id,
        "photo.rate"
            | "photo.increaseRating"
            | "photo.decreaseRating"
            | "photo.flag"
            | "photo.pick"
            | "photo.reject"
            | "photo.unflag"
            | "photo.cycleFlag"
            | "photo.increaseFlag"
            | "photo.decreaseFlag"
            | "photo.label"
            | "photo.clearLabel"
            | "photo.setMeta"
            | "photo.pasteMetadata"
            | "keyword.toggleFromSet"
            | "keyword.toggleShortcut"
            | "keyword.create"
    ) || chooses_set(id)
}

/// Whether `id` chooses a keyword set. It acts on no photo, so it is confirmed without one.
fn chooses_set(id: &str) -> bool {
    matches!(id, "keyword.useSet" | "keyword.nextSet" | "keyword.previousSet")
}

/// The photos `id` is about to act on (before it runs: it may move the selection), or `None` for a command
/// this module does not confirm or a target that is not photo ids (the command refuses that itself).
pub(super) fn targets(app: &LightcraftApp, id: &str, params: &Value) -> Option<Vec<PhotoId>> {
    if !confirms(id) {
        return None;
    }
    if chooses_set(id) {
        return Some(Vec::new());
    }
    let mut targets = app.session.targets(params).ok()?;
    // The selection never repeats a photo, but a call's own `ids` may (control channel, agents): a photo named
    // twice is one photo, so the count says so, and one the library doesn't have is none. Only that case pays for the set.
    if ["ids", "id"].iter().any(|k| params.get(k).is_some_and(|v| !v.is_null())) {
        let mut seen = std::collections::HashSet::with_capacity(targets.len());
        targets.retain(|photo| app.session.catalog.photo(*photo).is_some() && seen.insert(*photo));
    }
    Some(targets)
}

/// The toast text, and the label color it is tinted with, for `id` having just succeeded on `targets` with `result`.
pub(super) fn feedback(app: &LightcraftApp, id: &str, params: &Value, result: &Value, targets: &[PhotoId]) -> Option<(String, Option<ColorLabel>)> {
    if chooses_set(id) {
        let name = set_name(result.get("current")?.as_str()?, i18n::tr("No set"));
        return Some((i18n::tr_format!("Keyword set: {name}", name = name), None));
    }
    // nothing was targeted (`ids: []`): nothing changed, so nothing is confirmed
    if targets.is_empty() {
        return None;
    }
    let (text, color) = match id {
        "photo.label" | "photo.clearLabel" => label_text(app, id, params),
        "photo.rate" | "photo.increaseRating" | "photo.decreaseRating" => (rating_text(app, targets)?, None),
        "photo.flag" | "photo.pick" | "photo.reject" | "photo.unflag" | "photo.cycleFlag" | "photo.increaseFlag" | "photo.decreaseFlag" => {
            (flag_text(app, targets)?, None)
        }
        "photo.pasteMetadata" => (i18n::tr("Pasted metadata").into(), None),
        "keyword.toggleFromSet" if result.get("keyword").is_none() => return Some((empty_place_text(result)?, None)),
        "photo.setMeta" if changed_none(result) => return Some((already_text(params, targets.len())?, None)),
        _ => (keywords_text(id, params, result)?, None),
    };
    // the photos the key acted on, whether or not each already held the value
    let text = if targets.len() > 1 { i18n::tr_format!("{toast} · {n} photos", toast = text, n = targets.len()) } else { text };
    Some((text, color))
}

/// A keyword set's name as it is shown; `none` stands for the name the engine gives the recently added keywords.
fn set_name<'a>(name: &'a str, none: &'a str) -> &'a str {
    if name == lightcraft_engine::cmd::keywords::RECENT { none } else { name }
}

/// ⌥N on a place of the set that holds no keyword.
fn empty_place_text(result: &Value) -> Option<String> {
    let set = set_name(result.get("set")?.as_str()?, i18n::tr("Recently added"));
    Some(i18n::tr_format!("Place {n} of {set} is empty", n = result.get("index")?.as_u64()?, set = set))
}

/// The keywords in `list`, each once whatever its case, by their own names (the last level) on one line.
fn names(list: Option<&Value>) -> Vec<String> {
    use lightcraft_catalog::keywords::{SEP, clean, one_line};
    let mut seen = std::collections::HashSet::new();
    let paths = list.and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_str).map(clean);
    paths.filter(|k| !k.is_empty() && seen.insert(k.to_lowercase())).map(|k| one_line(k.rsplit(SEP).next().unwrap_or(&k)).into_owned()).collect()
}

/// Whether a `photo.setMeta` that gave only keywords left every photo's as they were.
fn changed_none(result: &Value) -> bool {
    result.get("changedIds").and_then(Value::as_array).is_some_and(Vec::is_empty)
}

/// Keywords were added that every photo has already. Taking off what no photo has says nothing.
fn already_text(params: &Value, photos: usize) -> Option<String> {
    let add = names(params.get("addKeywords"));
    if params.get("keywords").is_some() || !names(params.get("removeKeywords")).is_empty() {
        return None;
    }
    Some(match (add.as_slice(), photos) {
        ([], _) => return None,
        ([name], 1) => i18n::tr_format!("{name} is already on this photo", name = name),
        ([name], n) => i18n::tr_format!("{name} is already on these {n} photos", name = name, n = n),
        (_, 1) => i18n::tr("These keywords are already on this photo").into(),
        (_, n) => i18n::tr_format!("These keywords are already on these {n} photos", n = n),
    })
}

/// The keywords (whole paths) a command that adds or removes some gave to a photo that lacked them. None for a call that
/// gives a photo's whole list.
pub(super) fn keywords_added(id: &str, params: &Value, result: &Value) -> Vec<String> {
    let added = || result.get("added").and_then(Value::as_bool) == Some(true);
    let given = match id {
        "photo.setMeta" if params.get("keywords").is_none() => result.get("keywordsAdded"),
        "keyword.toggleFromSet" if added() => result.get("keyword"),
        "keyword.toggleShortcut" if added() => result.get("keywords"),
        "keyword.create" if params.get("addToSelected").and_then(Value::as_bool) == Some(true) => result.get("keyword"),
        _ => None,
    };
    let several = given.and_then(Value::as_array).into_iter().flatten();
    several.chain(given).filter_map(Value::as_str).map(str::to_owned).collect()
}

/// What a command did to the photos' keywords, or `None` when it wasn't (only) keywords it changed.
fn keywords_text(id: &str, params: &Value, result: &Value) -> Option<String> {
    let added = |added: bool, what: &str| {
        if added { i18n::tr_format!("Added {keyword}", keyword = what) } else { i18n::tr_format!("Removed {keyword}", keyword = what) }
    };
    let one = |k: &Value| names(Some(&Value::Array(vec![k.clone()]))).pop();
    match id {
        "keyword.toggleFromSet" => Some(added(result.get("added")?.as_bool()?, &one(result.get("keyword")?)?)),
        "keyword.toggleShortcut" => {
            let names = names(result.get("keywords"));
            if names.is_empty() { None } else { Some(added(result.get("added")?.as_bool()?, &names.join(", "))) }
        }
        "keyword.create" if params.get("addToSelected").and_then(Value::as_bool) == Some(true) => Some(added(true, &one(result.get("keyword")?)?)),
        "photo.setMeta" => {
            // (named only for a call that gives keywords and nothing else)
            result.get("changedIds")?;
            // what changed, not what was given: a keyword every photo had already wasn't added
            let (add, remove) = (names(result.get("keywordsAdded")), names(result.get("keywordsRemoved")));
            Some(match (add.as_slice(), remove.as_slice()) {
                _ if params.get("keywords").is_some() => i18n::tr("Changed keywords").into(),
                ([name], []) => added(true, name),
                ([], [name]) => added(false, name),
                (several, []) => i18n::tr_format!("Added {n} keywords", n = several.len()),
                ([], several) => i18n::tr_format!("Removed {n} keywords", n = several.len()),
                _ => i18n::tr("Changed keywords").into(),
            })
        }
        _ => None,
    }
}

/// A color label never reads the photos back: a given label is what was asked for. Clear Color Label takes no
/// color, whatever `label` it is given.
fn label_text(app: &LightcraftApp, id: &str, params: &Value) -> (String, Option<ColorLabel>) {
    let label = params.get("label").and_then(Value::as_str).and_then(ColorLabel::parse).filter(|_| id == "photo.label");
    let text = match label {
        Some(label) => {
            let name = app.session.catalog.custom_label_name(label).map(str::to_owned).unwrap_or_else(|| i18n::tr(&format!("{label:?}")).into());
            i18n::tr_format!("{name} Label", name = name)
        }
        None => i18n::tr("Color label cleared").into(),
    };
    (text, label)
}

/// The value every target now holds, or `None` when they differ (a relative step on a mixed selection) or
/// there is none to read.
fn common<T: PartialEq>(app: &LightcraftApp, targets: &[PhotoId], read: impl Fn(&lightcraft_catalog::Photo) -> T) -> Option<Option<T>> {
    let mut values = targets.iter().filter_map(|id| app.session.catalog.photo(*id)).map(|p| read(p));
    let first = values.next()?;
    Some(values.all(|v| v == first).then_some(first))
}

fn rating_text(app: &LightcraftApp, targets: &[PhotoId]) -> Option<String> {
    Some(match common(app, targets, |p| p.rating)? {
        Some(0) => i18n::tr("Rating cleared").into(),
        Some(stars) => i18n::tr_format!("Rated {}", "★".repeat(usize::from(stars))),
        None => i18n::tr("Rating changed").into(),
    })
}

fn flag_text(app: &LightcraftApp, targets: &[PhotoId]) -> Option<String> {
    Some(
        i18n::tr(match common(app, targets, |p| p.flag)? {
            Some(Flag::Pick) => "Flagged as Pick",
            Some(Flag::Reject) => "Flagged as Reject",
            Some(Flag::None) => "Unflagged",
            None => "Flag changed",
        })
        .into(),
    )
}
