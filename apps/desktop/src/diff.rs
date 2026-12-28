//! What is different between two fits, in the order players read a fit.
use crate::{catalog, lang::t, model, tf};
use exfa_format::{Fit, ModState, Slot};
use std::collections::BTreeMap;

#[derive(Clone, Debug, PartialEq)]
pub enum Change {
    Swap { out: u64, into: u64, count: u64 },
    Added { item: u64, count: u64 },
    Removed { item: u64, count: u64 },
    /// Drones, fighters and cargo that stay, but not as many.
    Count { item: u64, from: u64, to: u64 },
    Charge { out: Option<u64>, into: Option<u64>, count: u64 },
    State { item: u64, state: ModState, count: u64 },
}

fn many(item: u64, count: u64) -> String {
    if count > 1 { format!("{count}× {}", catalog::name(item)) } else { catalog::name(item) }
}

pub fn state_name(state: &ModState) -> &'static str {
    match state {
        ModState::Offline => t("Offline", "离线"),
        ModState::Online => t("Online", "在线"),
        ModState::Active => t("Active", "启动"),
        ModState::Overheated => t("Overheated", "超载"),
    }
}

impl Change {
    pub fn text(&self) -> String {
        match self {
            Change::Swap { out, into, count } => format!("{} → {}", many(*out, *count), catalog::name(*into)),
            Change::Added { item, count } => format!("+ {}", many(*item, *count)),
            Change::Removed { item, count } => format!("− {}", many(*item, *count)),
            Change::Count { item, from, to } => format!("{} ×{from} → ×{to}", catalog::name(*item)),
            Change::Charge { out, into, .. } => {
                let name = |charge: &Option<u64>| charge.map_or_else(|| t("no ammo", "不装弹药").to_owned(), catalog::name);
                tf!("Ammo: {} → {}", "弹药：{} → {}", name(out), name(into))
            }
            Change::State { item, state, count } => tf!("{}: {}", "{}：{}", many(*item, *count), state_name(state)),
        }
    }
    /// The item to show in front of the text.
    pub fn item(&self) -> u64 {
        match self {
            Change::Swap { into: item, .. } | Change::Added { item, .. } | Change::Removed { item, .. } | Change::Count { item, .. } | Change::State { item, .. } => *item,
            Change::Charge { out, into, .. } => into.or(*out).unwrap_or(0),
        }
    }
}

type Counts = BTreeMap<u64, u64>;

fn count(items: impl IntoIterator<Item = (u64, u64)>) -> Counts {
    let mut counts = Counts::new();
    for (item, number) in items {
        *counts.entry(item).or_default() += number;
    }
    counts
}

/// What left and what came, each with its number.
fn moved(before: &Counts, after: &Counts) -> (Vec<(u64, u64)>, Vec<(u64, u64)>) {
    let more = |left: &Counts, right: &Counts| left.iter().filter_map(|(item, count)| {
        let rest = count.saturating_sub(right.get(item).copied().unwrap_or(0));
        (rest > 0).then_some((*item, rest))
    }).collect::<Vec<_>>();
    (more(before, after), more(after, before))
}

/// Things that left and things that came in the same place are one swap, as far as they go.
fn swaps(mut out: Vec<(u64, u64)>, mut into: Vec<(u64, u64)>, changes: &mut Vec<Change>) {
    while let (Some(left), Some(right)) = (out.first_mut(), into.first_mut()) {
        let count = left.1.min(right.1);
        changes.push(Change::Swap { out: left.0, into: right.0, count });
        left.1 -= count;
        right.1 -= count;
        out.retain(|own| own.1 > 0);
        into.retain(|own| own.1 > 0);
    }
    changes.extend(out.into_iter().map(|(item, count)| Change::Removed { item, count }));
    changes.extend(into.into_iter().map(|(item, count)| Change::Added { item, count }));
}

pub fn changes(before: &Fit, after: &Fit) -> Vec<Change> {
    let mut changes = Vec::new();
    if before.ship.type_id != after.ship.type_id {
        changes.push(Change::Swap { out: before.ship.type_id, into: after.ship.type_id, count: 1 });
    } else if let (Some(out), Some(into)) = (before.ship.mode_type_id.as_ref(), after.ship.mode_type_id.as_ref()) {
        if out != into {
            changes.push(Change::Swap { out: *out, into: *into, count: 1 });
        }
    }
    for slot in [Slot::High, Slot::Mid, Slot::Low, Slot::Rig, Slot::Subsystem, Slot::Service] {
        let rack = |fit: &Fit| count(fit.modules.iter().filter(|module| model::slot_of(module).as_ref() == Some(&slot)).map(|module| (module.type_id, 1)));
        let (out, into) = moved(&rack(before), &rack(after));
        swaps(out, into, &mut changes);
    }
    // Ammo is worth a line when a module that stayed is loaded with something else.
    let types = |fit: &Fit| count(fit.modules.iter().map(|module| (module.type_id, 1)));
    let (old, new) = (types(before), types(after));
    let mut charges: Vec<(Option<u64>, Option<u64>, u64)> = Vec::new();
    for (item, _) in old.iter().filter(|(item, number)| new.get(item) == Some(number)) {
        let loaded = |fit: &Fit| count(fit.modules.iter().filter(|module| module.type_id == *item).map(|module| (module.charge_type_id.as_ref().copied().unwrap_or(0), 1)));
        let (out, into) = moved(&loaded(before), &loaded(after));
        for ((out, number), (into, _)) in out.into_iter().zip(into) {
            let real = |charge: u64| (charge != 0).then_some(charge);
            match charges.iter_mut().find(|own| (own.0, own.1) == (real(out), real(into))) {
                Some(own) => own.2 += number,
                None => charges.push((real(out), real(into), number)),
            }
        }
    }
    changes.extend(charges.into_iter().map(|(out, into, count)| Change::Charge { out, into, count }));
    for (item, _) in old.iter().filter(|(item, number)| new.get(item) == Some(number)) {
        for state in [ModState::Offline, ModState::Online, ModState::Active, ModState::Overheated] {
            let number = |fit: &Fit| fit.modules.iter().filter(|module| module.type_id == *item && module.state.clone().unwrap_or_else(|| catalog::default_state(*item)) == state).count() as u64;
            let more = number(after).saturating_sub(number(before));
            if more > 0 {
                changes.push(Change::State { item: *item, state, count: more });
            }
        }
    }
    let bays: [fn(&Fit) -> Counts; 3] = [
        |fit| count(fit.drones.iter().map(|drones| (drones.type_id, drones.quantity))),
        |fit| count(fit.fighters.iter().map(|fighter| (fighter.type_id, fighter.quantity))),
        |fit| count(fit.cargo.iter().map(|cargo| (cargo.type_id, cargo.quantity))),
    ];
    for bay in bays {
        let (left, right) = (bay(before), bay(after));
        let gone = left.iter().filter(|(item, _)| !right.contains_key(item)).map(|(item, count)| (*item, *count)).collect::<Vec<_>>();
        let new = right.iter().filter(|(item, _)| !left.contains_key(item)).map(|(item, count)| (*item, *count)).collect::<Vec<_>>();
        if gone.len() == new.len() && gone.iter().zip(&new).all(|(gone, new)| gone.1 == new.1) { swaps(gone, new, &mut changes) } else {
            changes.extend(gone.into_iter().map(|(item, count)| Change::Removed { item, count }));
            changes.extend(new.into_iter().map(|(item, count)| Change::Added { item, count }));
        }
        changes.extend(left.iter().filter_map(|(item, from)| right.get(item).filter(|to| *to != from).map(|to| Change::Count { item: *item, from: *from, to: *to })));
    }
    let pills: [fn(&Fit) -> Counts; 2] = [
        |fit| count(fit.implants.iter().map(|implant| (*implant, 1))),
        |fit| count(fit.boosters.iter().filter_map(|booster| Some((booster["type_id"].as_u64()?, 1)))),
    ];
    for list in pills {
        let (out, into) = moved(&list(before), &list(after));
        swaps(out, into, &mut changes);
    }
    changes
}

/// All changes on one line; what does not fit is counted.
pub fn summary(changes: &[Change], most: usize) -> String {
    let mut parts: Vec<_> = changes.iter().take(most).map(Change::text).collect();
    if changes.len() > most {
        parts.push(tf!("{} more", "还有 {} 处", changes.len() - most));
    }
    parts.join(" · ")
}
