//! Everything a main or variant was: the versions the user kept, and the history that is recorded by itself, as one list.
use crate::{diff::{self, Change}, lang::{self, t, Lang}, levels, stats};
use exfa_format::{Fit, FitDocument, Library};
use serde_json::Value;

/// Where a line of the list can be found again.
#[derive(Clone, Debug, PartialEq)]
pub enum Place {
    Now,
    /// An entry of the history, by its index.
    History(usize),
    /// A kept version whose time the history no longer reaches.
    Kept,
}

/// A name the user gave to what the fit was: V1, V2.
#[derive(Clone, Debug, PartialEq)]
pub struct Kept {
    pub id: String,
    pub name: String,
    pub notes: Option<String>,
}

#[derive(Clone)]
pub struct Version {
    pub place: Place,
    pub kept: Option<Kept>,
    /// When this version came to be; the first one is as old as the fit.
    pub at: Option<String>,
    /// Who made it; None is the user.
    pub by: Option<String>,
    pub note: Option<String>,
    pub fit: Fit,
    /// What is different from the version before.
    pub changes: Vec<Change>,
    pub stats: Option<Result<Value, String>>,
}

/// Oldest first; the last one is the fit as it is. An entry of the history holds the fit before a change, and when and by whom that
/// change was made, so a version is described by the entry before it.
pub fn list(document: &FitDocument) -> Vec<Version> {
    let count = document.history.len();
    let fits = document.history.iter().map(|entry| &entry.fit).chain([&document.fit]);
    let mut versions: Vec<Version> = fits.enumerate().map(|(index, fit)| {
        let entry = index.checked_sub(1).map(|index| &document.history[index]);
        Version {
            place: if index == count { Place::Now } else { Place::History(index) }, kept: None,
            at: entry.map_or_else(|| document.created.clone(), |entry| Some(entry.at.clone())),
            by: entry.and_then(|entry| entry.by.clone()), note: entry.and_then(|entry| entry.note.clone()), changes: Vec::new(), fit: fit.clone(), stats: None,
        }
    }).collect();
    for kept in &document.versions {
        let name = Kept {
            id: kept.id.clone(), name: levels::word(Some(&kept.name), &kept.i18n, "name").unwrap_or_default().to_owned(),
            notes: levels::word(kept.notes.as_deref(), &kept.i18n, "notes").map(str::to_owned),
        };
        // How long a line was the present one; the fit as it is still is.
        let ended = |version: &Version| match version.place { Place::History(index) => document.history[index].at <= kept.at, Place::Kept => true, Place::Now => false };
        // The line that was there when the version was kept gets its name. The history leaves out steps in quick succession and does not
        // go back for ever, so a version may need a line of its own.
        let at = versions.iter().position(|version| !ended(version)).unwrap_or(0);
        if versions[at].fit == kept.fit && versions[at].kept.is_none() {
            versions[at].kept = Some(name);
        } else {
            versions.insert(at, Version { place: Place::Kept, kept: Some(name), at: Some(kept.at.clone()), by: kept.by.clone(), note: None, fit: kept.fit.clone(), changes: Vec::new(), stats: None });
        }
    }
    for index in 1..versions.len() {
        versions[index].changes = diff::changes(&versions[index - 1].fit, &versions[index].fit);
    }
    versions
}

pub fn requests(library: &Library, document: &FitDocument, versions: &[Version]) -> Vec<Result<String, String>> {
    let mut library = library.clone();
    versions.iter().map(|version| {
        library.fits.insert(document.id.clone(), FitDocument { fit: version.fit.clone(), history: Vec::new(), ..document.clone() });
        stats::request(&library, &document.id)
    }).collect()
}

/// A stored time on the user's clock, the day only when it is not today.
pub fn clock(at: &str) -> String {
    let Ok(time) = at.parse::<jiff::Timestamp>() else { return at.to_owned() };
    let zone = jiff::tz::TimeZone::system();
    let (time, now) = (jiff::ZonedDateTime::new(time, zone.clone()), jiff::ZonedDateTime::new(jiff::Timestamp::now(), zone));
    let format = if time.date() == now.date() { "%H:%M" } else { match lang::now() { Lang::English => "%b %-d, %H:%M", Lang::Chinese => "%-m月%-d日 %H:%M" } };
    time.strftime(format).to_string()
}

pub fn author(by: Option<&String>) -> String {
    by.cloned().unwrap_or_else(|| t("You", "你").to_owned())
}
