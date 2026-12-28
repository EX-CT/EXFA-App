//! The library folder and what is in memory of it (docs/library-folder.md in EXFA-Format).
use crate::model;
use exfa_format::{
    merge_libraries, sync_directory, FitDocument, FormatError, Group, InstallOptions, InstallResult, Library, LibraryFolder, Package, Prefer, SyncReport,
};
use std::path::{Path, PathBuf};

const MAX_UNDO: usize = 100;

/// What a record was before a change.
#[derive(Clone, Debug)]
enum Before {
    Fit(String, Option<Box<FitDocument>>),
    Group(String, Option<Box<Group>>),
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
    pub fn edit_fit(&mut self, id: &str, change: impl FnOnce(&mut FitDocument)) {
        if let Some(mut document) = self.library.fits.get(id).cloned() {
            let before = document.clone();
            change(&mut document);
            if document != before {
                self.put_fit(document);
            }
        }
    }
    pub fn remove_fit(&mut self, id: &str) {
        if let Some(document) = self.library.fits.remove(id) {
            self.remember(vec![Before::Fit(id.to_owned(), Some(Box::new(document)))]);
        }
    }
    pub fn copy_fit(&mut self, id: &str) -> Option<String> {
        let mut copy = self.library.fits.get(id)?.clone();
        copy.id = model::new_id();
        copy.name.push_str("（副本）");
        copy.created = Some(model::now());
        copy.extra.remove("origin");
        let id = copy.id.clone();
        self.put_fit(copy);
        Some(id)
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
            copy.name.push_str("（我的改动）");
            self.library.fits.insert(copy.id.clone(), copy);
            self.changes += 1;
        }
        copies
    }
}
