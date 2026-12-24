//! Suspect faces: `faces.suspects`, and the table the filters, the search and the smart albums read them from
//! ([`lightcraft_catalog::suspects`]). A suspect face is a named one that is probably named or boxed wrongly: a magnet face
//! ([`crate::faces_magnets`]), or one that lies among somebody else's faces ([`crate::faces_joining::Disagrees`]).
//!
//! The first come out of the run that compares the unnamed faces ([`crate::faces_arrange::Jobs`]), the others out of the gathering that
//! follows it ([`crate::faces_suggested::Jobs`]). They are only looked for while somebody asks: the view shown, a smart album, or a
//! command. [`refresh`] starts the runs when they are needed and leaves what they found in the catalog, with what is still missing from
//! it, so that an answer can say so.

use lightcraft_catalog::{Filter, SuspectsGap};
use serde_json::{Value, json};

use super::CommandSpec;
use crate::{LibrarySource, Session};

#[cfg(target_arch = "wasm32")]
use wasm as imp;
#[cfg(target_arch = "wasm32")]
mod wasm {
    use serde_json::Value;

    use crate::{Result, Session};

    pub fn refresh(_: &mut Session, _: bool) {}

    pub fn suspects(_: &mut Session, _: &Value) -> Result<Value> {
        Err(super::super::bad("faces.suspects", "this build cannot run face recognition"))
    }
}

#[cfg(not(target_arch = "wasm32"))]
mod imp {
    use std::collections::HashMap;
    use std::time::{Duration, Instant};

    use lightcraft_catalog::suspects::FaceKey;
    use lightcraft_catalog::{Catalog, PhotoId, SuspectReason, SuspectsGap};
    use serde_json::{Value, json};

    use super::super::bad;
    use super::super::face_recognize::{collect, counting_setting, current_with, enabled_cached, have_run, last_run, pending, rect_json};
    use super::super::person_ref::id_of;
    use crate::faces_arrange::{Ask, Key};
    use crate::faces_joining::MIN_COUNTED;
    use crate::faces_library::LibraryFaces;
    use crate::{Result, Session};

    const C: &str = "faces.suspects";
    /// While the scan goes on adding faces, the faces are compared again for the suspects this often at most.
    const WHILE_SCANNING: Duration = Duration::from_secs(10);

    /// Whether there is nothing to compare: nobody unnamed whom a face could attract, and too few named faces to say of any group that it
    /// is one person.
    fn is_nothing(library: &LibraryFaces) -> bool {
        !library.has_unnamed() && library.named_count() < MIN_COUNTED
    }

    /// Bring the catalog's table up to date with the last runs, and start them in the background when those were not for the library as
    /// it is. `again`: somebody asks anew, so a run that was cancelled is made after all. Cheap when nothing changed.
    pub fn refresh(s: &mut Session, again: bool) {
        let on = s.face_models_dir.clone().is_some_and(|dir| enabled_cached(s, &dir));
        // (a model that would not load is left alone for as long as the pump leaves it)
        let resting = s.faces.retry_at.is_some_and(|t| Instant::now() < t);
        let embedder = if on && !resting { current_with(s, C, false).ok() } else { None };
        let Some(embedder) = embedder else {
            s.catalog.set_suspects(None, Some(SuspectsGap::RecognitionOff));
            return;
        };
        collect(s);
        s.faces.arrange.take_in(false);
        s.faces.arrange.gather(&s.activity, false, false);
        let scanning = is_scanning(s);
        let recent = s.faces.suspects_at.is_some_and(|t| t.elapsed() < WHILE_SCANNING);
        if scanning && recent && !again && s.catalog.suspects().gap() == Some(SuspectsGap::Scanning) {
            return;
        }
        s.faces.suspects_at = Some(Instant::now());
        let counting = counting_setting(s, &embedder);
        let library = s.faces.arrange.list(&s.catalog, &s.faces.index);
        let (nothing, unnamed) = (is_nothing(&library), library.has_unnamed());
        let compared = nothing || s.faces.arrange.is_setting_current(counting, &library);
        let current = compared && (nothing || s.faces.arrange.disagreeing(counting, &library).1);
        let gap = if current {
            scanning.then_some(SuspectsGap::Scanning)
        } else if compared {
            let gathering = &mut s.faces.arrange.gathering;
            if again {
                gathering.restart();
            }
            gathering.start_for_names(&s.activity, false);
            Some(if gathering.is_running() { SuspectsGap::Comparing } else { SuspectsGap::Stopped })
        } else {
            let ask = Ask::new(counting, library.clone(), s.faces.arrange.view());
            if again {
                s.faces.arrange.forget_stop(ask.sig());
            }
            if let Err(e) = have_run(s, ask, false, C) {
                log::warn!("{e}");
            }
            Some(if s.faces.arrange.is_running() { SuspectsGap::Comparing } else { SuspectsGap::Stopped })
        };
        let magnets = s.faces.arrange.magnets(counting.model);
        let known = current || magnets.is_some();
        let mut found: HashMap<PhotoId, Vec<(FaceKey, Vec<SuspectReason>)>> = HashMap::new();
        let mut add = |(photo, bits, ord): Key, reason: SuspectReason| {
            let faces = found.entry(PhotoId(photo)).or_default();
            match faces.iter_mut().find(|(key, _)| *key == (bits, ord)) {
                Some((_, reasons)) => reasons.push(reason),
                None => faces.push(((bits, ord), vec![reason])),
            }
        };
        // (nobody unnamed, nobody to attract)
        for m in magnets.filter(|_| unnamed).into_iter().flat_map(|f| &f.magnets) {
            add(m.at, SuspectReason::AttractsStrangers { suggestions: m.suggestions, used: m.used, named: m.named, likeness: m.likeness });
        }
        for d in s.faces.arrange.disagreeing(counting, &library).0.iter().filter(|_| !nothing) {
            add(d.at, SuspectReason::AmongOthers { person: d.among, theirs: d.theirs, own: d.own });
        }
        s.catalog.set_suspects(known.then_some(found), gap);
    }

    /// Whether recognition still has photos to go through. Where the pump runs, its queue says so; else the photos are looked at
    /// (once for each state of the library).
    fn is_scanning(s: &mut Session) -> bool {
        if s.faces.queue_stamp.is_some() {
            return !s.faces.queue.is_empty() || !s.faces.in_flight.is_empty();
        }
        let of = (s.catalog.revision, s.faces.index.len(), s.faces.scanned.len(), s.faces.scan_failed.len());
        if let Some((at, waiting)) = s.faces.waiting_seen
            && at == of
        {
            return waiting;
        }
        let search = super::super::face_detect::detector(s).is_ok();
        let waiting = !pending(s, &[], &Default::default(), search).is_empty();
        s.faces.waiting_seen = Some((of, waiting));
        waiting
    }

    /// Have both runs made for the library as it is, and wait for them. Recognition is on.
    fn finish(s: &mut Session) -> Result<()> {
        let embedder = current_with(s, C, false)?;
        let counting = counting_setting(s, &embedder);
        let library = s.faces.arrange.list(&s.catalog, &s.faces.index);
        if is_nothing(&library) {
            return Ok(());
        }
        if !s.faces.arrange.is_setting_current(counting, &library) {
            let ask = Ask::new(counting, library.clone(), s.faces.arrange.view());
            have_run(s, ask, true, C)?;
        }
        let jobs = &mut s.faces.arrange;
        jobs.gathering.restart();
        jobs.gather(&s.activity, false, true);
        jobs.gathering.start_for_names(&s.activity, true);
        while !jobs.disagreeing(counting, &library).1 {
            if !jobs.gathering.is_running() {
                return Err(bad(C, "comparing the faces was cancelled or stopped before it finished"));
            }
            jobs.gather(&s.activity, true, true);
            jobs.gathering.start_for_names(&s.activity, true);
        }
        Ok(())
    }

    /// `faces.suspects`: the suspect faces of the library, each with its person and its reasons.
    pub fn suspects(s: &mut Session, p: &Value) -> Result<Value> {
        let ready = last_run(s, p, C)?.is_some();
        if ready && p.get("wait") != Some(&Value::Bool(false)) {
            finish(s)?;
        }
        refresh(s, true);
        let mut faces = Vec::new();
        for photo in s.catalog.photos().filter(|p| p.in_library()) {
            for (index, reasons) in s.catalog.suspect_faces(photo) {
                let Some(region) = photo.meta.regions.get(index) else { continue };
                faces.push(json!({
                    "person": region.name,
                    "personId": region.name.as_deref().map(|n| id_of(&s.catalog, n)),
                    "photo": photo.id.0,
                    "index": index,
                    "rect": rect_json(&region.rect),
                    "view": rect_json(&s.face_view(photo.id, region.rect)),
                    "reasons": reasons.iter().map(|r| reason_json(&s.catalog, r)).collect::<Vec<_>>(),
                }));
            }
        }
        let mut out = super::status_json(s);
        out["ready"] = json!(ready);
        out["faces"] = json!(faces);
        Ok(out)
    }

    fn reason_json(cat: &Catalog, reason: &SuspectReason) -> Value {
        let text = reason.with_name(reason.text(), cat);
        match reason {
            SuspectReason::AttractsStrangers { suggestions, used, named, likeness } => json!({
                "reason": reason.id(),
                "text": text,
                "suggestions": suggestions,
                "used": used,
                "namedFaces": named,
                "likeness": likeness,
            }),
            SuspectReason::AmongOthers { person, theirs, own } => json!({
                "reason": reason.id(),
                "text": text,
                "person": cat.person_name(*person),
                "personId": person.0,
                "theirFaces": theirs,
                "ownFaces": own,
            }),
        }
    }
}

/// Whether the answer is the whole one, and if not why: what a command says beside an answer that goes by the suspect faces.
fn status_json(s: &Session) -> Value {
    let gap = s.catalog.suspects().gap();
    json!({"complete": gap.is_none(), "why": gap.map(SuspectsGap::id), "message": gap.map(SuspectsGap::text)})
}

/// Have the suspect faces looked for when `filter` (or a smart album it tests) asks for them, and put how complete they are in
/// the command's answer as `suspectFaces`. Call it before the filter is asked.
pub(super) fn status(s: &mut Session, filter: &Filter) -> Option<Value> {
    s.asks_for_suspects(filter).then(|| {
        imp::refresh(s, false);
        status_json(s)
    })
}

/// [`status`] of the view shown.
pub(super) fn view_status(s: &mut Session) -> Option<Value> {
    s.view_asks_for_suspects().then(|| {
        imp::refresh(s, false);
        // (a view that has just come to ask has a cancelled run made after all)
        s.view_suspects();
        status_json(s)
    })
}

/// `answer` with a [`status`], if there is one.
pub(super) fn with(mut answer: Value, status: Option<Value>) -> Value {
    if let Some(status) = status {
        answer["suspectFaces"] = status;
    }
    answer
}

/// Recognition is off: nothing is known any more.
pub(super) fn recognition_off(s: &mut Session) {
    s.catalog.set_suspects(None, Some(SuspectsGap::RecognitionOff));
}

/// From the pump: keep what was found up to date while the view or a smart album asks for it.
pub(super) fn pump(s: &mut Session) {
    if s.view_asks_for_suspects() || s.catalog.albums().any(|a| a.smart.as_deref().is_some_and(Filter::tests_suspect_faces)) {
        imp::refresh(s, false);
    }
}

impl Session {
    /// Whether `filter`, or a smart album it tests, asks for suspect faces.
    pub fn asks_for_suspects(&self, filter: &Filter) -> bool {
        filter.any_tested(&self.catalog, Filter::tests_suspect_faces)
    }

    /// Whether what the view shows depends on the suspect faces: its filter or its smart album.
    pub fn view_asks_for_suspects(&self) -> bool {
        let shown = match self.source {
            LibrarySource::Album(a) => self.catalog.album(a).and_then(|a| a.smart.as_deref()),
            _ => None,
        };
        self.asks_for_suspects(&self.filter) || shown.is_some_and(|rules| self.asks_for_suspects(rules))
    }

    /// Have the suspect faces looked for if `filter` asks for them: whether it does, and what is still missing.
    pub fn look_for_suspects(&mut self, filter: &Filter) -> (bool, Option<SuspectsGap>) {
        let asks = self.asks_for_suspects(filter);
        if asks {
            imp::refresh(self, false);
        }
        (asks, self.catalog.suspects().gap().filter(|_| asks))
    }

    /// The [`generation`](lightcraft_catalog::Suspects::generation) the view goes by, when it depends on the suspect faces. When it
    /// has just come to, they are looked for (also when that was cancelled before).
    pub(crate) fn view_suspects(&mut self) -> Option<u64> {
        if !self.view_asks_for_suspects() {
            self.suspects_question = None;
            return None;
        }
        let question = self.view_question();
        if self.suspects_question.as_ref() != Some(&question) {
            self.suspects_question = Some(question);
            imp::refresh(self, true);
        }
        Some(self.catalog.suspects().generation())
    }
}

pub fn specs() -> Vec<CommandSpec> {
    vec![super::cmd!(
        query "faces.suspects",
        "Suspected Face Mistakes",
        [],
        None,
        "{wait?: true} → {ready, complete, why, message, faces: [{person, personId, photo, index, rect, view, reasons: [{reason, text, …}]}]} — the named faces of the library that are probably wrong: named as the wrong person, or with a badly placed box. It finds some mistakes, not all, and cannot tell a wrong name from a bad box; a face listed can also be right. Each has one or more `reasons`, `text` in words. `attractsStrangers`: a magnet face (`faces.magnets`, whose numbers it carries): unlike its person's other faces, and strangers are suggested that person because of it (`suggestions`, `used`, `namedFaces`, `likeness`). `amongOthers`: it lies among faces of someone else, `person` (`personId`), as they are called now. All faces of the library, named and unnamed, are gathered as for `faces.suggestedPeople`, by the same rule and joining bar and without its checks; in a group of 20 or more with named faces of two people or more, all named faces but those of the person with the most are suspect, and those of everybody who ties for the most too (`theirFaces` and `ownFaces`: how many named faces that person and the face's own have there). It takes as many named faces as `needs` of `faces.suggestionSetting` says, but no unnamed ones; without a joining bar it finds nothing. A face with both reasons is listed once. These are the faces the filter `suspectFaces`, the search `faces:suspect` and the smart album rule `suspectFaces` go by. Nothing is stored: naming the face as someone else, or a run after any other change, takes it off when no reason is left; clearing its name, or removing or changing its box, does at once. By default the call has the faces compared when that is needed and waits for it; with `wait: false` that goes on in the background and the answer is the last one. `complete: false`: it is not the whole answer, and `why` (`message` in words) is `recognitionOff` (`ready` is false too), `scanning` (faces are still being indexed: `faces.index`), `comparing` (the unnamed faces are being scored, `faceOrder` in `activity.list`, or the look-alikes gathered, `faceGather`; what was found so far is listed) or `stopped` (one of those was cancelled)",
        super::always,
        imp::suspects
    )]
}
