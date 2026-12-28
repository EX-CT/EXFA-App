//! The history of a fit as versions: what it was, since when, and who made it so.
use crate::{diff::{self, Change}, lang::{self, t, Lang}, stats};
use exfa_format::{Fit, FitDocument, Library};
use serde_json::Value;

#[derive(Clone)]
pub struct Version {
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
    let fits = document.history.iter().map(|entry| &entry.fit).chain([&document.fit]);
    let mut versions: Vec<Version> = Vec::new();
    for (index, fit) in fits.enumerate() {
        let entry = index.checked_sub(1).map(|index| &document.history[index]);
        versions.push(Version {
            at: entry.map_or_else(|| document.created.clone(), |entry| Some(entry.at.clone())),
            by: entry.and_then(|entry| entry.by.clone()), note: entry.and_then(|entry| entry.note.clone()),
            changes: versions.last().map(|before| diff::changes(&before.fit, fit)).unwrap_or_default(), fit: fit.clone(), stats: None,
        });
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
