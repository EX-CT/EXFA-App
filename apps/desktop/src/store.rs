//! The library folder and what is in memory of it (docs/library-folder.md in EXFA-Format).
use crate::{lang::t, model, series};
use exfa_format::{
    merge_libraries, record_history, sync_directory, FitDocument, FormatError, Group, HistoryEntry, InstallOptions, InstallResult, Library, LibraryFolder, Package, Prefer, Series, SyncReport, MAX_HISTORY,
};
use std::path::{Path, PathBuf};

const MAX_UNDO: usize = 100;

/// What a record was before a change.
#[derive(Clone, Debug)]
enum Before {
    Fit(String, Option<Box<FitDocument>>),
    Group(String, Option<Box<Group>>),
    Series(String, Option<Box<Series>>),
}

pub struct Store {
    path: PathBuf,
    base: LibraryFolder,
    pub library: Library,
    /// Counts changes, so a save knows whether something happened while it ran.
    changes: u64,
    saved: u64,
    undo: Vec<Vec<Before>>,
}

/// Everything a save needs, to run away from the screen.
pub struct Save {
    path: PathBuf,
    base: LibraryFolder,
    mine: Library,
    changes: u64,
}

pub struct Saved {
    report: SyncReport,
    mine: Library,
    changes: u64,
}

impl Save {
    pub fn run(self) -> Result<Saved, FormatError> {
        let report = sync_directory(&self.path, Some(&self.base), &self.mine, Prefer::Disk)?;
        Ok(Saved { report, mine: self.mine, changes: self.changes })
    }
}

impl Store {
    /// Opens a library folder; an empty or new folder becomes one.
    pub fn open(path: &Path) -> Result<Self, FormatError> {
        let folder = sync_directory(path, None, &Library { format: "exfa/library@1".to_owned(), ..Default::default() }, Prefer::Disk)?.folder;
        let mut library = folder.library.clone();
        model::add_builtins(&mut library);
        Ok(Self { path: path.to_owned(), base: folder, library, changes: 0, saved: 0, undo: Vec::new() })
    }

    /// After a change of the language.
    pub fn name_builtins(&mut self) {
        model::add_builtins(&mut self.library);
    }

    pub fn path(&self) -> &Path {
        &self.path
    }
    pub fn is_saved(&self) -> bool {
        self.changes == self.saved
    }
    /// Files in the folder that cannot be read. They are never touched.
    pub fn unreadable(&self) -> Vec<String> {
        self.base.problems.iter().filter(|problem| problem.code != "DUPLICATE_ID").map(|problem| problem.path.clone()).collect()
    }

    fn remember(&mut self, before: Vec<Before>) {
        self.changes += 1;
        self.undo.push(before);
        if self.undo.len() > MAX_UNDO {
            self.undo.remove(0);
        }
    }

    pub fn put_fit(&mut self, mut document: FitDocument) {
        document.modified = Some(model::now());
        let id = document.id.clone();
        let before = self.library.fits.insert(id.clone(), document).map(Box::new);
        self.remember(vec![Before::Fit(id, before)]);
    }
    /// A change by the user. What the fit was before goes into its history.
    pub fn edit_fit(&mut self, id: &str, change: impl FnOnce(&mut FitDocument)) {
        if let Some(mut document) = self.library.fits.get(id).cloned() {
            let before = document.clone();
            change(&mut document);
            if document != before {
                record_history(&before.fit, &mut document, &model::now(), None);
                self.put_fit(document);
            }
        }
    }
    /// A finished piece of work, by an agent or not. It always gets an entry of its own.
    pub fn take_over(&mut self, id: &str, fit: exfa_format::Fit, by: Option<&str>, note: &str) {
        let Some(mut document) = self.library.fits.get(id).cloned().filter(|document| document.fit != fit) else { return };
        let before = std::mem::replace(&mut document.fit, fit);
        document.history.push(HistoryEntry {
            at: model::now(), by: by.map(str::to_owned), fit: before, note: Some(note.to_owned()).filter(|note| !note.is_empty()), ..Default::default()
        });
        let over = document.history.len().saturating_sub(MAX_HISTORY);
        document.history.drain(..over);
        self.put_fit(document);
    }
    /// Goes back to entry `index` of the history; the present fit becomes the newest entry.
    pub fn go_back(&mut self, id: &str, index: usize) {
        if let Some(mut document) = self.library.fits.get(id).cloned() {
            if exfa_format::restore_history(&mut document, index, &model::now(), None) {
                self.put_fit(document);
            }
        }
    }
    /// Removes a fit, from its series too.
    pub fn remove_fit(&mut self, id: &str) {
        self.together(|store| {
            let named: Vec<String> = store.library.series.values().filter(|own| series::has(own, id)).map(|own| own.id.clone()).collect();
            for own in named {
                store.edit_series(&own, |own| series::remove(own, id));
            }
            if let Some(document) = store.library.fits.remove(id) {
                store.remember(vec![Before::Fit(id.to_owned(), Some(Box::new(document)))]);
            }
        });
    }
    /// Several changes that one undo takes back.
    pub fn together<R>(&mut self, act: impl FnOnce(&mut Self) -> R) -> R {
        let held = std::mem::take(&mut self.undo);
        let result = act(self);
        let steps: Vec<Before> = std::mem::replace(&mut self.undo, held).into_iter().flatten().collect();
        if !steps.is_empty() {
            self.remember(steps);
        }
        result
    }
    pub fn copy_fit(&mut self, id: &str) -> Option<String> {
        let mut copy = self.library.fits.get(id)?.clone();
        copy.id = model::new_id();
        copy.name.push_str(t(" (copy)", "（副本）"));
        copy.created = Some(model::now());
        copy.extra.remove("origin");
        copy.history.clear();
        let id = copy.id.clone();
        self.put_fit(copy);
        Some(id)
    }

    /// A copy to go on from, next to the original in its series. Without a series it starts one.
    pub fn new_version(&mut self, id: &str) -> Option<String> {
        let fit = self.library.fits.get(id)?.fit.clone();
        self.add_versions(id, vec![(None, fit)]).pop()
    }
    /// Puts fits made from this one into its series, each named after what it is for. One undo takes all of it back.
    pub fn add_versions(&mut self, id: &str, fits: Vec<(Option<String>, exfa_format::Fit)>) -> Vec<String> {
        let Some(original) = self.library.fits.get(id).cloned() else { return Vec::new() };
        self.together(|store| {
            let mut ids = Vec::new();
            for (what, fit) in fits {
                let taken = |name: &str| store.library.fits.values().any(|fit| fit.name == name);
                let name = what.map_or_else(|| original.name.clone(), |what| format!("{} · {what}", original.name));
                let name = std::iter::once(name.clone()).chain((2..).map(|number| format!("{name} {number}"))).find(|name| !taken(name)).unwrap_or(name);
                let mut version = FitDocument { id: model::new_id(), name, fit, created: Some(model::now()), history: Vec::new(), ..original.clone() };
                version.extra.remove("origin");
                ids.push(version.id.clone());
                store.put_fit(version);
            }
            let series = store.library.series.values().find(|own| series::has(own, id)).map(|own| own.id.clone()).unwrap_or_else(|| {
                let mut own = exfa_format::new_series(Some(&original.name), None);
                series::add(&mut own, id, None);
                let id = own.id.clone();
                store.put_series(own);
                id
            });
            store.edit_series(&series, |own| for version in &ids { series::add(own, version, Some(id)); });
            ids
        })
    }

    pub fn put_group(&mut self, group: Group) {
        let id = group.id.clone();
        let before = self.library.groups.insert(id.clone(), group).map(Box::new);
        self.remember(vec![Before::Group(id, before)]);
    }
    pub fn edit_group(&mut self, id: &str, change: impl FnOnce(&mut Group)) {
        if let Some(mut group) = self.library.groups.get(id).cloned() {
            let before = group.clone();
            change(&mut group);
            if group != before {
                self.put_group(group);
            }
        }
    }
    pub fn remove_group(&mut self, id: &str) {
        if let Some(group) = self.library.groups.remove(id) {
            self.remember(vec![Before::Group(id.to_owned(), Some(Box::new(group)))]);
        }
    }

    pub fn put_series(&mut self, mut series: Series) {
        series.modified = Some(model::now());
        let id = series.id.clone();
        let before = self.library.series.insert(id.clone(), series).map(Box::new);
        self.remember(vec![Before::Series(id, before)]);
    }
    pub fn edit_series(&mut self, id: &str, change: impl FnOnce(&mut Series)) {
        if let Some(mut series) = self.library.series.get(id).cloned() {
            let before = series.clone();
            change(&mut series);
            if series != before {
                self.put_series(series);
            }
        }
    }
    /// Removes a series; its fits stay.
    pub fn remove_series(&mut self, id: &str) {
        if let Some(series) = self.library.series.remove(id) {
            self.remember(vec![Before::Series(id.to_owned(), Some(Box::new(series)))]);
        }
    }

    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }
    pub fn undo(&mut self) -> bool {
        let Some(step) = self.undo.pop() else { return false };
        for before in step.into_iter().rev() {
            match before {
                Before::Fit(id, Some(document)) => { self.library.fits.insert(id, *document); }
                Before::Fit(id, None) => { self.library.fits.remove(&id); }
                Before::Group(id, Some(group)) => { self.library.groups.insert(id, *group); }
                Before::Group(id, None) => { self.library.groups.remove(&id); }
                Before::Series(id, Some(series)) => { self.library.series.insert(id, *series); }
                Before::Series(id, None) => { self.library.series.remove(&id); }
            }
        }
        self.changes += 1;
        true
    }

    /// Installs a package from somebody else (docs/sharing.md in EXFA-Format).
    pub fn install(&mut self, package: &Package) -> Result<InstallResult, FormatError> {
        let before = self.library.clone();
        let result = exfa_format::install_package(&mut self.library, package, &mut InstallOptions::now())?;
        let mut step = Vec::new();
        for (id, fit) in &self.library.fits {
            if before.fits.get(id) != Some(fit) {
                step.push(Before::Fit(id.clone(), before.fits.get(id).cloned().map(Box::new)));
            }
        }
        for (id, group) in &self.library.groups {
            if before.groups.get(id) != Some(group) {
                step.push(Before::Group(id.clone(), before.groups.get(id).cloned().map(Box::new)));
            }
        }
        if !step.is_empty() {
            self.remember(step);
        }
        Ok(result)
    }

    pub fn save(&self) -> Save {
        Save { path: self.path.clone(), base: self.base.clone(), mine: self.library.clone(), changes: self.changes }
    }

    /// Takes over the result of a save: what others changed on disk, without losing what the user did meanwhile.
    /// Returns the names of fits that were changed on both sides; the user's version is kept as a copy.
    pub fn saved(&mut self, saved: Saved) -> Vec<String> {
        let Saved { report, mine, changes } = saved;
        let mut library = if self.changes == changes {
            report.folder.library.clone()
        } else {
            merge_libraries(Some(&mine), &report.folder.library, &self.library, Prefer::Mine).0
        };
        model::add_builtins(&mut library);
        self.library = library;
        self.base = report.folder;
        self.saved = changes;
        let mut copies = Vec::new();
        for conflict in report.conflicts.into_iter().filter(|conflict| conflict.kind == "fits") {
            let Some(mut copy) = conflict.mine.and_then(|mine| serde_json::from_value::<FitDocument>(mine).ok()) else { continue };
            copies.push(copy.name.clone());
            copy.id = model::new_id();
            copy.name.push_str(t(" (my changes)", "（我的改动）"));
            self.library.fits.insert(copy.id.clone(), copy);
            self.changes += 1;
        }
        copies
    }
}
