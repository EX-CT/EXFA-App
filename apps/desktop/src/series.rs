//! Series of fits: which was made from which, and what a series has to do with others (docs/series.md in EXFA-Format).
use crate::{lang::t, model};
use exfa_format::{Library, Series, SeriesMember, SeriesRelation, SeriesTarget};
use std::collections::HashSet;

pub const KINDS: [&str; 4] = ["counters", "supports", "replaces", "related"];

/// A relation in words, from the side of the series or from the side of its target. Words of other programs are shown as they are.
pub fn kind_name(kind: &str, from_target: bool) -> String {
    match (kind, from_target) {
        ("counters", false) => t("Beats", "克制"),
        ("counters", true) => t("Loses to", "被克制"),
        ("supports", false) => t("Supports", "支援"),
        ("supports", true) => t("Supported by", "受支援"),
        ("replaces", false) => t("Replaces", "替代"),
        ("replaces", true) => t("Replaced by", "被替代"),
        ("related", _) => t("Related to", "有关"),
        (other, _) => return other.to_owned(),
    }.to_owned()
}

/// A member at its place in the tree.
#[derive(Clone, Debug, PartialEq)]
pub struct Node {
    pub fit: String,
    /// The member it was made from, when that one is there.
    pub from: Option<String>,
    pub depth: usize,
    pub note: Option<String>,
}

/// The members whose fits are in the library: each one below the one it was made from, otherwise in the order of the document.
pub fn tree(library: &Library, series: &Series) -> Vec<Node> {
    fn walk(from: Option<&str>, depth: usize, members: &[&SeriesMember], seen: &mut HashSet<String>, out: &mut Vec<Node>) {
        for member in members {
            let parent = member.from.as_deref().filter(|from| members.iter().any(|other| other.fit_id == **from) && *from != member.fit_id);
            if parent == from && seen.insert(member.fit_id.clone()) {
                out.push(Node { fit: member.fit_id.clone(), from: parent.map(str::to_owned), depth, note: member.note.clone() });
                walk(Some(&member.fit_id), depth + 1, members, seen, out);
            }
        }
    }
    let members: Vec<_> = series.members.iter().filter(|member| library.fits.contains_key(&member.fit_id)).collect();
    let (mut seen, mut out) = (HashSet::new(), Vec::new());
    walk(None, 0, &members, &mut seen, &mut out);
    // What is left names each other in a circle.
    for member in members {
        if seen.insert(member.fit_id.clone()) {
            out.push(Node { fit: member.fit_id.clone(), from: None, depth: 0, note: member.note.clone() });
        }
    }
    out
}

pub fn has(series: &Series, fit: &str) -> bool {
    series.members.iter().any(|member| member.fit_id == fit)
}

pub fn add(series: &mut Series, fit: &str, from: Option<&str>) {
    if !has(series, fit) {
        series.members.push(SeriesMember { fit_id: fit.to_owned(), from: from.map(str::to_owned), ..Default::default() });
    }
}

/// Takes a fit out; what was made from it hangs on where it came from.
pub fn remove(series: &mut Series, fit: &str) {
    let Some(at) = series.members.iter().position(|member| member.fit_id == fit) else { return };
    let gone = series.members.remove(at);
    for member in series.members.iter_mut().filter(|member| member.from.as_deref() == Some(fit)) {
        member.from = gone.from.clone().filter(|from| *from != member.fit_id);
    }
}

pub fn relate(series: &mut Series, kind: &str, target_kind: &str, target: &str) {
    let same = |relation: &SeriesRelation| relation.kind == kind && relation.target.kind == target_kind && relation.target.id == target;
    if !series.relations.iter().any(same) {
        series.relations.push(SeriesRelation {
            id: model::new_id(), kind: kind.to_owned(), target: SeriesTarget { kind: target_kind.to_owned(), id: target.to_owned(), ..Default::default() }, ..Default::default()
        });
    }
}

pub fn target_name(library: &Library, target: &SeriesTarget) -> Option<String> {
    match target.kind.as_str() {
        "series" => library.series.get(&target.id).map(|series| series.name.clone()),
        "fit" => library.fits.get(&target.id).map(|fit| fit.name.clone()),
        "group" => library.groups.get(&target.id).map(|group| group.name.clone()),
        _ => None,
    }
}

/// A line about a series and something else, whichever side wrote it down.
#[derive(Clone, Debug, PartialEq)]
pub struct Relative {
    pub kind: String,
    pub name: String,
    pub target: SeriesTarget,
    pub note: Option<String>,
    /// Its id when it is written in this series, and can be removed here.
    pub own: Option<String>,
}

pub fn relatives(library: &Library, id: &str) -> Vec<Relative> {
    let Some(series) = library.series.get(id) else { return Vec::new() };
    let own = series.relations.iter().filter_map(|relation| Some(Relative {
        kind: kind_name(&relation.kind, false), name: target_name(library, &relation.target)?, target: relation.target.clone(), note: relation.note.clone(), own: Some(relation.id.clone()),
    }));
    let others = library.series.values().filter(|other| other.id != id).flat_map(|other| other.relations.iter()
        .filter(|relation| relation.target.kind == "series" && relation.target.id == id)
        .map(|relation| Relative {
            kind: kind_name(&relation.kind, true), name: other.name.clone(), note: relation.note.clone(), own: None,
            target: SeriesTarget { kind: "series".to_owned(), id: other.id.clone(), ..Default::default() },
        }));
    own.chain(others).collect()
}
