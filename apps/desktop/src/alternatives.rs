//! Items of a fit that others may stand in for, and why (docs/levels.md §4 in EXFA-Format).
use crate::{catalog::{self, Kind}, lang::t, levels, model::{self, List, Picked}, tf};
use exfa_format::{Alternative, AlternativeOption, Fit, FitDocument, ModState, Picks, Presence};

/// Why somebody takes the other item. Other words are shown as they are written.
pub const REASONS: [&str; 4] = ["budget", "skills", "upgrade", "situation"];

pub fn reason_name(reason: &str) -> &str {
    match reason {
        "budget" => t("Cheaper", "省钱"),
        "skills" => t("Lower skills", "技能不够"),
        "upgrade" => t("Better", "更好"),
        "situation" => t("Depends", "看情况"),
        other => other,
    }
}

/// The alternatives of a row, with the option that is fitted now.
pub fn of(document: &FitDocument, at: Picked) -> Option<&Alternative> {
    let fit = &document.fit;
    let held = match at.list {
        List::Module => fit.modules.get(at.index)?.alt_id.as_ref(),
        List::Drone => fit.drones.get(at.index)?.alt_id.as_ref(),
        List::Fighter => fit.fighters.get(at.index)?.alt_id.as_ref(),
        List::Cargo => fit.cargo.get(at.index)?.alt_id.as_ref(),
        List::Implant | List::Booster => {
            let item = model::item_at(fit, at)?;
            return document.alternatives.iter().find(|own| own.list.as_deref() == Some(at.list.name()) && own.options.iter().any(|option| option.type_id == item));
        }
    }?;
    document.alternatives.iter().find(|own| own.id == *held)
}

/// Rows of the fit that belong to an alternative; the first one stands for all of them.
pub fn rows(document: &FitDocument, id: &str) -> Vec<Picked> {
    let fit = &document.fit;
    [(List::Module, fit.modules.len()), (List::Drone, fit.drones.len()), (List::Fighter, fit.fighters.len()), (List::Cargo, fit.cargo.len()), (List::Implant, fit.implants.len()), (List::Booster, fit.boosters.len())]
        .into_iter().flat_map(|(list, count)| (0..count).map(move |index| Picked { list, index })).filter(|at| of(document, *at).is_some_and(|own| own.id == id)).collect()
}

/// Whether an item could be there instead: the same slot, or the same kind of thing.
pub fn could_be(fit: &Fit, at: Picked, item: u64) -> bool {
    let Some(own) = model::item_at(fit, at).filter(|own| *own != item) else { return false };
    let (now, other) = (catalog::kind(own), catalog::kind(item));
    match at.list {
        List::Module => other == Kind::Module && catalog::slot(own) == catalog::slot(item),
        List::Cargo => other != Kind::Ship,
        _ => now == other,
    }
}

/// Lets an item stand in for the row. What does not work with it, ammo above all, is left out.
pub fn add(document: &mut FitDocument, at: Picked, item: u64) {
    let mut option = AlternativeOption { type_id: item, ..Default::default() };
    let charge = (at.list == List::Module).then(|| document.fit.modules.get(at.index)?.charge_type_id.as_ref().copied()).flatten();
    if charge.is_some_and(|charge| !catalog::charges(item).contains(&charge)) {
        option.charge_type_id = Presence::Null;
    }
    if let Ok(changed) = exfa_format::add_alternative(document, at.list.name(), at.index, vec![option], None) {
        *document = changed;
    }
}

/// Fits the chosen options. A module that comes in is switched on the way it usually is, unless the one before was off.
pub fn choose(document: &mut FitDocument, picks: &Picks) {
    let before = document.fit.modules.clone();
    *document = exfa_format::apply_picks(document, picks);
    for (old, new) in before.iter().zip(&mut document.fit.modules).filter(|(old, new)| old.type_id != new.type_id) {
        if old.state == new.state && old.state != Some(ModState::Offline) && old.state.as_ref().is_none_or(|state| *state == catalog::default_state(old.type_id) || !catalog::states(new.type_id).contains(state)) {
            new.state = Some(catalog::default_state(new.type_id));
        }
    }
}

/// The option that is fitted; None when something else is there or the rows differ.
pub fn current(document: &FitDocument, id: &str) -> Option<usize> {
    exfa_format::current_picks(document).get(id).copied()
}

/// An option in words: item, number, ammo.
pub fn option_name(option: &AlternativeOption) -> String {
    let mut name = catalog::name(option.type_id);
    if let Some(count) = option.quantity.as_ref().filter(|count| **count > 1) {
        name = format!("{count}× {name}");
    }
    if let Some(charge) = option.charge_type_id.as_ref() {
        name = tf!("{name} with {}", "{name}（{}）", catalog::name(*charge));
    }
    name
}
pub fn option_note(option: &AlternativeOption) -> &str {
    levels::word(option.note.as_deref(), &option.i18n, "note").unwrap_or_default()
}
/// An option on one line, with the reason to take it.
pub fn option_line(option: &AlternativeOption) -> String {
    let reason = option.reason.as_deref().map(reason_name).unwrap_or_default();
    [option_name(option), reason.to_owned(), option_note(option).to_owned()].into_iter().filter(|part| !part.is_empty()).collect::<Vec<_>>().join(" · ")
}
