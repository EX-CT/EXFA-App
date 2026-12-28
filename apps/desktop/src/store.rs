//! The library folder and what is in memory of it (docs/library-folder.md in EXFA-Format).
use crate::{lang::t, levels::{self, Key}, model, tf};
use exfa_format::{
    merge_libraries, record_history, sync_directory, Fit, FitDocument, FolderInfo, FormatError, Group, HistoryEntry, InstallOptions, InstallResult, Library, LibraryFolder, Package, Prefer,
    ReleaseOptions, SyncReport, Variant, MAX_HISTORY,
};
use std::{collections::BTreeMap, path::{Path, PathBuf}};

const MAX_UNDO: usize = 100;

/// What a record was before a change.
#[derive(Clone, Debug)]
enum Before {
    Fit(String, Option<Box<FitDocument>>),
    Group(String, Option<Box<Group>>),
    /// The collections and sets, and what is written about them.
    Folders(Vec<String>, BTreeMap<String, FolderInfo>),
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
    /// Goes up with every change.
    pub fn changes(&self) -> u64 {
        self.changes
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
    /// A change by the user to a fit or its main. What the main was before goes into its history.
    pub fn edit_fit(&mut self, id: &str, change: impl FnOnce(&mut FitDocument)) {
        self.edit(&Key::main(id), change);
    }
    /// A change by the user to the main or a variant. Name, folder, skills and the like are the same for the whole fit.
    pub fn edit(&mut self, key: &Key, change: impl FnOnce(&mut FitDocument)) {
        self.with(key, |open| {
            let before = open.fit.clone();
            change(open);
            record_history(&before, open, &model::now(), None);
        });
    }
    /// Hands out the main or variant as a fit of its own and puts back what became of it.
    fn with(&mut self, key: &Key, change: impl FnOnce(&mut FitDocument)) {
        let Some(document) = self.library.fits.get(&key.fit) else { return };
        let Some(variant) = key.variant.as_deref() else {
            let mut changed = document.clone();
            change(&mut changed);
            if changed != *document {
                self.put_fit(changed);
            }
            return;
        };
        let Some(mut open) = levels::loadout(&self.library, key).map(|open| open.into_owned()) else { return };
        change(&mut open);
        // The main is not what was handed out: it stays what it was.
        let whole = exfa_format::put_loadout(&open, None, document);
        let Ok(mut changed) = whole.and_then(|whole| exfa_format::put_loadout(&whole, Some(variant), &open)) else { return };
        if changed != *document {
            if let Some(own) = changed.variants.iter_mut().find(|own| own.id == variant) {
                own.modified = Some(model::now());
            }
            self.put_fit(changed);
        }
    }
    /// A finished piece of work, by an agent or not. It always gets an entry of its own.
    pub fn take_over(&mut self, key: &Key, fit: Fit, by: Option<&str>, note: &str) {
        self.with(key, |open| {
            if open.fit == fit {
                return;
            }
            let before = std::mem::replace(&mut open.fit, fit);
            open.history.push(HistoryEntry {
                at: model::now(), by: by.map(str::to_owned), fit: before, note: Some(note.to_owned()).filter(|note| !note.is_empty()), ..Default::default()
            });
            let over = open.history.len().saturating_sub(MAX_HISTORY);
            open.history.drain(..over);
        });
    }
    /// Goes back to entry `index` of the history; the present fit becomes the newest entry.
    pub fn go_back(&mut self, key: &Key, index: usize) {
        self.with(key, |open| { exfa_format::restore_history(open, index, &model::now(), None); });
    }

    /// Keeps the fit as it is now as V1, V2 and so on. Says what it is called.
    pub fn release(&mut self, key: &Key) -> Option<String> {
        let name = exfa_format::next_version_name(&levels::loadout(&self.library, key)?.versions);
        self.with(key, |open| *open = exfa_format::release_version(open, ReleaseOptions { name: Some(name.clone()), now: Some(model::now()), ..Default::default() }));
        Some(name)
    }
    /// Goes back to a kept version; the present fit goes into the history.
    pub fn go_back_to(&mut self, key: &Key, version: &str) {
        self.with(key, |open| if let Ok(back) = exfa_format::restore_version(open, version, &model::now(), None) { *open = back; });
    }
    pub fn describe_version(&mut self, key: &Key, version: &str, name: Option<&str>, notes: Option<&str>) {
        self.with(key, |open| if let Some(own) = open.versions.iter_mut().find(|own| own.id == version) {
            if let Some(name) = name.filter(|name| !name.is_empty()) { own.name = name.to_owned(); }
            if let Some(notes) = notes { own.notes = Some(notes.to_owned()).filter(|notes| !notes.is_empty()); }
        });
    }
    pub fn remove_version(&mut self, key: &Key, version: &str) {
        self.with(key, |open| open.versions.retain(|own| own.id != version));
    }

    /// A copy of the main or a variant to go on from, in the same fit.
    pub fn new_variant(&mut self, from: &Key) -> Option<Key> {
        let open = levels::loadout(&self.library, from)?;
        let copy = Variant { fit: open.fit.clone(), alternatives: open.alternatives.clone(), branches: open.branches.clone(), active_branch: open.active_branch.clone(), ..Default::default() };
        self.put_variants(&from.fit, vec![(t("New variant", "新变体").to_owned(), copy)]).pop()
    }
    /// Fits made from this one become its variants, each named after what it is for. One undo takes all of it back.
    pub fn add_variants(&mut self, key: &Key, fits: Vec<(String, Fit)>) -> Vec<Key> {
        let Some(open) = levels::loadout(&self.library, key).map(|open| open.into_owned()) else { return Vec::new() };
        self.put_variants(&key.fit, fits.into_iter().map(|(name, fit)| {
            // What the new fit no longer has cannot be exchanged in it.
            let held: Vec<&String> = fit.modules.iter().filter_map(|item| item.alt_id.as_ref()).chain(fit.drones.iter().filter_map(|item| item.alt_id.as_ref()))
                .chain(fit.fighters.iter().filter_map(|item| item.alt_id.as_ref())).chain(fit.cargo.iter().filter_map(|item| item.alt_id.as_ref())).collect();
            let alternatives = open.alternatives.iter().filter(|own| own.list.is_some() || held.contains(&&own.id)).cloned().collect();
            (name, Variant { alternatives, fit, ..Default::default() })
        }).collect())
    }
    fn put_variants(&mut self, id: &str, variants: Vec<(String, Variant)>) -> Vec<Key> {
        let Some(mut document) = self.library.fits.get(id).cloned() else { return Vec::new() };
        let now = model::now();
        let mut keys = Vec::new();
        for (name, variant) in variants {
            let taken = |name: &str| document.variants.iter().any(|own| own.name == name);
            let name = std::iter::once(name.clone()).chain((2..).map(|number| format!("{name} {number}"))).find(|name| !taken(name)).unwrap_or(name);
            let own = Variant { id: model::new_id(), name, created: Some(now.clone()), modified: Some(now.clone()), ..variant };
            keys.push(Key::variant(id, &own.id));
            document.variants.push(own);
        }
        self.put_fit(document);
        keys
    }
    pub fn remove_variant(&mut self, key: &Key) {
        if let Some(variant) = &key.variant {
            self.edit_fit(&key.fit, |document| document.variants.retain(|own| own.id != *variant));
        }
    }

    pub fn remove_fit(&mut self, id: &str) {
        if let Some(document) = self.library.fits.remove(id) {
            self.remember(vec![Before::Fit(id.to_owned(), Some(Box::new(document)))]);
        }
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
    /// A fit of its own: a copy with all its variants, or of one variant alone.
    pub fn copy_fit(&mut self, key: &Key) -> Option<String> {
        let mut copy = levels::loadout(&self.library, key)?.into_owned();
        if key.variant.is_some() {
            copy.name = levels::title(&self.library, key)?;
            copy.i18n = None;
            copy.main = None;
            copy.variants.clear();
        } else {
            let mut name = levels::fit_name(&copy).to_owned();
            name.push_str(t(" (copy)", "（副本）"));
            levels::set_fit_text(&mut copy, levels::Text::Name, &name);
        }
        copy.id = model::new_id();
        copy.created = Some(model::now());
        copy.extra.remove("origin");
        copy.history.clear();
        copy.variants.iter_mut().for_each(|own| own.history.clear());
        let id = copy.id.clone();
        self.put_fit(copy);
        Some(id)
    }

    /// Changes many records at once; one undo takes all of it back.
    fn change_library<R>(&mut self, act: impl FnOnce(&mut Library) -> R) -> R {
        let before = self.library.clone();
        let result = act(&mut self.library);
        let mut step = Vec::new();
        for id in before.fits.keys().chain(self.library.fits.keys().filter(|id| !before.fits.contains_key(*id))) {
            if before.fits.get(id) != self.library.fits.get(id) {
                step.push(Before::Fit(id.clone(), before.fits.get(id).cloned().map(Box::new)));
            }
        }
        for id in before.groups.keys().chain(self.library.groups.keys().filter(|id| !before.groups.contains_key(*id))) {
            if before.groups.get(id) != self.library.groups.get(id) {
                step.push(Before::Group(id.clone(), before.groups.get(id).cloned().map(Box::new)));
            }
        }
        if (&before.folders, &before.folder_info) != (&self.library.folders, &self.library.folder_info) {
            step.push(Before::Folders(before.folders, before.folder_info));
        }
        if !step.is_empty() {
            self.remember(step);
        }
        result
    }

    /// A new collection, or a new set in one. Says where it is.
    pub fn new_folder(&mut self, collection: Option<&str>) -> String {
        let name = if collection.is_some() { t("New set", "新组") } else { t("New collection", "新合集") };
        let path = |name: &str| collection.map_or_else(|| name.to_owned(), |collection| format!("{collection}/{name}"));
        let taken = places(&self.library);
        let folder = std::iter::once(path(name)).chain((2..).map(|number| path(&format!("{name} {number}")))).find(|folder| !holds(&taken, folder)).unwrap_or_default();
        self.change_library(|library| library.folders.push(folder.clone()));
        folder
    }
    /// A new name for a collection or set. Its directory follows, so the name must be free. Says where it is now.
    pub fn rename_folder(&mut self, folder: &str, name: &str) -> Result<String, String> {
        let own = name.replace(['/', '\\'], "-");
        let to = safe(&folder.rsplit_once('/').map_or_else(|| own.clone(), |(above, _)| format!("{above}/{own}")));
        self.move_folder(folder, &to)?;
        // What a directory cannot be called is written down in it.
        let plain = to.rsplit('/').next() == Some(name);
        self.describe_folder(&to, |info| info.name = (!plain).then(|| name.to_owned()));
        Ok(to)
    }
    /// Moves a set to another collection, or a collection or set to another name.
    pub fn move_folder(&mut self, folder: &str, to: &str) -> Result<(), String> {
        if to != folder && to.to_lowercase() != folder.to_lowercase() && holds(&places(&self.library), to) {
            return Err(tf!("There is a {to} already", "已经有 {to} 了"));
        }
        self.change_library(|library| exfa_format::move_folder(library, folder, to)).map_err(|error| match error.code.as_str() {
            "FOLDER_TOO_DEEP" => t("A collection holds sets, and a set holds fits; this one still has sets in it", "合集里放组，组里放配置，再往下就没有了；这个里面还有组").to_owned(),
            _ => error.message,
        })
    }
    /// Takes a collection or set away; what is in it moves one level up.
    pub fn dissolve_folder(&mut self, folder: &str) -> Result<(), String> {
        let above = folder.rsplit_once('/').map_or("", |(above, _)| above);
        self.change_library(|library| exfa_format::move_folder(library, folder, above)).map_err(|error| error.message)
    }
    /// Takes a collection or set away with everything in it. Says how many fits that were.
    pub fn remove_folder(&mut self, folder: &str) -> usize {
        self.change_library(|library| {
            let inside = |own: &Option<String>| own.as_deref().is_some_and(|own| within(&safe(own), folder));
            let count = library.fits.values().filter(|fit| inside(&fit.folder)).count();
            library.fits.retain(|_, fit| !inside(&fit.folder));
            library.groups.retain(|_, group| !inside(&group.folder));
            library.folders.retain(|own| !within(&safe(own), folder));
            // A collection stays when its last set goes.
            if let Some((above, _)) = folder.rsplit_once('/').filter(|(above, _)| !holds(&library.folders, above)) {
                library.folders.push(above.to_owned());
            }
            library.folder_info.retain(|own, _| !within(&safe(own), folder));
            count
        })
    }
    pub fn describe_folder(&mut self, folder: &str, change: impl FnOnce(&mut FolderInfo)) {
        self.change_library(|library| {
            let key = library.folder_info.keys().find(|own| safe(own).to_lowercase() == folder.to_lowercase()).cloned().unwrap_or_else(|| folder.to_owned());
            let before = library.folder_info.get(&key).cloned();
            let mut info = before.clone().unwrap_or_else(|| FolderInfo { format: "exfa/folder@1".to_owned(), created: Some(model::now()), ..Default::default() });
            let start = info.clone();
            change(&mut info);
            if info != start {
                info.modified = Some(model::now());
                library.folder_info.insert(key, info);
            }
        });
    }
    /// Puts a fit into a collection or set, or into none.
    pub fn file_fit(&mut self, id: &str, folder: Option<&str>) {
        self.edit_fit(id, |document| document.folder = folder.map(str::to_owned));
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
                Before::Folders(folders, info) => { self.library.folders = folders; self.library.folder_info = info; }
            }
        }
        self.changes += 1;
        true
    }

    /// Installs a package from somebody else (docs/sharing.md in EXFA-Format).
    pub fn install(&mut self, package: &Package) -> Result<InstallResult, FormatError> {
        self.change_library(|library| exfa_format::install_package(library, package, &mut InstallOptions::now()))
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

/// How a folder is written once it is a directory.
fn safe(folder: &str) -> String {
    let places = exfa_format::list_collections(&Library { folders: vec![folder.to_owned()], ..Default::default() });
    places.collections.first().map(|own| own.sets.first().map_or(&own.place, |set| set)).map(|place| place.folder.clone()).unwrap_or_default()
}
/// All collections and sets, as directories.
fn places(library: &Library) -> Vec<String> {
    exfa_format::list_collections(library).collections.into_iter().flat_map(|own| std::iter::once(own.place).chain(own.sets)).map(|place| place.folder).collect()
}
fn holds(places: &[String], folder: &str) -> bool {
    places.iter().any(|own| own.to_lowercase() == folder.to_lowercase())
}
fn within(folder: &str, root: &str) -> bool {
    let (folder, root) = (folder.to_lowercase(), root.to_lowercase());
    folder == root || folder.starts_with(&format!("{root}/"))
}
