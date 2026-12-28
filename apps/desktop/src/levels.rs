//! What a fit is made of and what it has to do with others: main and variants, texts in two languages, relations
//! (docs/levels.md in EXFA-Format).
use crate::{lang, lang::t, model};
use exfa_format::{FitDocument, FitRelation, FitRelationTarget, FolderInfo, Library, Place, Translations};
use std::borrow::Cow;

/// The main of a fit, or one of its variants.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Key {
    pub fit: String,
    /// None is the main.
    pub variant: Option<String>,
}

impl Key {
    pub fn main(fit: impl Into<String>) -> Self {
        Self { fit: fit.into(), variant: None }
    }
    pub fn variant(fit: impl Into<String>, variant: impl Into<String>) -> Self {
        Self { fit: fit.into(), variant: Some(variant.into()) }
    }
}

/// The main or variant as a fit of its own: everything that works on a fit works on it.
pub fn loadout<'a>(library: &'a Library, key: &Key) -> Option<Cow<'a, FitDocument>> {
    exfa_format::referenced_fit(library, &key.fit, key.variant.as_deref())
}

/// Main and variants of a fit, in the order to show them.
pub fn keys(document: &FitDocument) -> Vec<Key> {
    std::iter::once(Key::main(&document.id)).chain(document.variants.iter().map(|variant| Key::variant(&document.id, &variant.id))).collect()
}

/// A text in the language of the interface, or as its author wrote it.
pub fn word<'a>(own: Option<&'a str>, i18n: &'a Option<Translations>, field: &str) -> Option<&'a str> {
    let code = lang::now().code();
    i18n.iter().flatten().filter(|(language, _)| language.split('-').next().is_some_and(|start| start.eq_ignore_ascii_case(code)))
        .find_map(|(_, texts)| texts.get(field)?.as_str()).filter(|text| !text.is_empty()).or(own.filter(|text| !text.is_empty()))
}

/// Writes a text where the user reads it: the translation when there is one for this language, the author's text otherwise.
fn set_word(own: &mut Option<String>, i18n: &mut Option<Translations>, field: &str, text: &str) {
    let code = lang::now().code();
    let translated = i18n.iter_mut().flatten().filter(|(language, _)| language.split('-').next().is_some_and(|start| start.eq_ignore_ascii_case(code)))
        .find_map(|(_, texts)| texts.get_mut(field));
    match translated {
        Some(translated) => *translated = text.into(),
        None => *own = Some(text.to_owned()).filter(|text| !text.is_empty()),
    }
}

/// What the user can write about a fit, its main or a variant.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Text {
    Name,
    Notes,
    Warning,
}

impl Text {
    fn field(self) -> &'static str {
        match self { Text::Name => "name", Text::Notes => "notes", Text::Warning => "warning" }
    }
}

pub fn fit_name(document: &FitDocument) -> &str {
    word(Some(&document.name), &document.i18n, "name").unwrap_or_default()
}

/// A text about the whole fit.
pub fn fit_text(document: &FitDocument, text: Text) -> &str {
    let own = match text { Text::Name => Some(document.name.as_str()), Text::Notes => document.notes.as_deref(), Text::Warning => document.warning.as_deref() };
    word(own, &document.i18n, text.field()).unwrap_or_default()
}
pub fn set_fit_text(document: &mut FitDocument, text: Text, value: &str) {
    match text {
        // A fit always has a name.
        Text::Name if value.is_empty() => {}
        Text::Name => {
            let mut name = Some(std::mem::take(&mut document.name));
            set_word(&mut name, &mut document.i18n, "name", value);
            document.name = name.unwrap_or_default();
        }
        Text::Notes => set_word(&mut document.notes, &mut document.i18n, "notes", value),
        Text::Warning => set_word(&mut document.warning, &mut document.i18n, "warning", value),
    }
}

/// A text about the main (`variant` is None) or about a variant only.
pub fn part_text<'a>(document: &'a FitDocument, variant: Option<&str>, text: Text) -> &'a str {
    let field = text.field();
    let found = match variant {
        None => document.main.as_ref().and_then(|main| word(match text { Text::Name => &main.name, Text::Notes => &main.notes, Text::Warning => &main.warning }.as_deref(), &main.i18n, field)),
        Some(id) => document.variants.iter().find(|own| own.id == id).and_then(|own| {
            word(match text { Text::Name => Some(own.name.as_str()), Text::Notes => own.notes.as_deref(), Text::Warning => own.warning.as_deref() }, &own.i18n, field)
        }),
    };
    found.unwrap_or_default()
}
pub fn set_part_text(document: &mut FitDocument, variant: Option<&str>, text: Text, value: &str) {
    let field = text.field();
    match variant {
        None => {
            let main = document.main.get_or_insert_default();
            set_word(match text { Text::Name => &mut main.name, Text::Notes => &mut main.notes, Text::Warning => &mut main.warning }, &mut main.i18n, field, value);
            if *main == Default::default() {
                document.main = None;
            }
        }
        Some(id) => {
            let Some(own) = document.variants.iter_mut().find(|own| own.id == id) else { return };
            match text {
                Text::Name if value.is_empty() => {}
                Text::Name => {
                    let mut name = Some(std::mem::take(&mut own.name));
                    set_word(&mut name, &mut own.i18n, field, value);
                    own.name = name.unwrap_or_default();
                }
                Text::Notes => set_word(&mut own.notes, &mut own.i18n, field, value),
                Text::Warning => set_word(&mut own.warning, &mut own.i18n, field, value),
            }
        }
    }
}

/// "Main" or what the user called it; the name of a variant.
pub fn part_name<'a>(document: &'a FitDocument, variant: Option<&str>) -> &'a str {
    match part_text(document, variant, Text::Name) { "" => t("Main", "主体"), name => name }
}

/// The name to show where a fit stands alone: a variant says whose it is.
pub fn title(library: &Library, key: &Key) -> Option<String> {
    let document = library.fits.get(&key.fit)?;
    let name = fit_name(document);
    Some(match &key.variant { None => name.to_owned(), Some(_) => format!("{name} · {}", part_name(document, key.variant.as_deref())) })
}

pub const KINDS: [&str; 4] = ["counters", "supports", "replaces", "related"];

/// A relation in words, from the side of the fit or from the side of its target. Words of other programs are shown as they are.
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

pub fn relate(document: &mut FitDocument, kind: &str, target_kind: &str, target: &str) {
    let same = |relation: &FitRelation| relation.kind == kind && relation.target.kind == target_kind && relation.target.id == target;
    if !document.relations.iter().any(same) {
        document.relations.push(FitRelation {
            id: model::new_id(), kind: kind.to_owned(), target: FitRelationTarget { kind: target_kind.to_owned(), id: target.to_owned(), ..Default::default() }, ..Default::default()
        });
    }
}

/// A line about a fit and something else, whichever side wrote it down.
#[derive(Clone, Debug, PartialEq)]
pub struct Relative {
    pub kind: String,
    pub name: String,
    pub target: FitRelationTarget,
    pub note: Option<String>,
    /// Its id when it is written in this fit, and can be changed here.
    pub own: Option<String>,
}

/// What a fit has to do with others. Targets that are not in the library are left out.
pub fn relatives(library: &Library, id: &str) -> Vec<Relative> {
    let Some(document) = library.fits.get(id) else { return Vec::new() };
    let name = |target: &FitRelationTarget| match target.kind.as_str() {
        "fit" => title(library, &Key { fit: target.id.clone(), variant: target.variant_id.clone() }),
        "group" => library.groups.get(&target.id).map(|group| group.name.clone()),
        _ => None,
    };
    let own = document.relations.iter().filter_map(|relation| Some(Relative {
        kind: kind_name(&relation.kind, false), name: name(&relation.target)?, target: relation.target.clone(), note: relation.note.clone(), own: Some(relation.id.clone()),
    }));
    let others = library.fits.values().filter(|other| other.id != id).flat_map(|other| other.relations.iter()
        .filter(|relation| relation.target.kind == "fit" && relation.target.id == id)
        .map(|relation| Relative {
            kind: kind_name(&relation.kind, true), name: fit_name(other).to_owned(), note: relation.note.clone(), own: None,
            target: FitRelationTarget { kind: "fit".to_owned(), id: other.id.clone(), ..Default::default() },
        }));
    own.chain(others).collect()
}

/// The collection or set at a folder.
pub fn place(library: &Library, folder: &str) -> Option<Place> {
    exfa_format::list_collections(library).collections.into_iter().flat_map(|own| std::iter::once(own.place).chain(own.sets)).find(|place| place.folder.to_lowercase() == folder.to_lowercase())
}
pub fn place_name(place: &Place) -> &str {
    match &place.info { Some(info) => word(Some(&place.name), &info.i18n, "name").unwrap_or_default(), None => &place.name }
}
pub fn place_notes(place: &Place) -> &str {
    place.info.as_ref().and_then(|info| word(info.notes.as_deref(), &info.i18n, "notes")).unwrap_or_default()
}
pub fn set_place_notes(info: &mut FolderInfo, text: &str) {
    set_word(&mut info.notes, &mut info.i18n, "notes", text);
}
/// Changes the name where the user reads it. True when it was a translation, so the directory stays as it is.
pub fn translate_place(info: &mut FolderInfo, text: &str) -> bool {
    let mut own = info.name.clone();
    set_word(&mut own, &mut info.i18n, "name", text);
    own == info.name
}
/// The note of something small, like an option.
pub fn set_note(own: &mut Option<String>, i18n: &mut Option<Translations>, text: &str) {
    set_word(own, i18n, "note", text);
}
