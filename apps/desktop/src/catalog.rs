//! Names and fitting rules of the items, read from the game data inside the engine.
use exfa_core::data;
use exfa_format::{ModState, Slot};
use std::collections::BTreeSet;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Ship,
    Module,
    Charge,
    Drone,
    Fighter,
    Implant,
    Booster,
    Other,
}

fn index(id: u64) -> Option<usize> {
    data::type_index(u32::try_from(id).ok()?)
}

pub fn attribute(id: u64, attribute: u16) -> Option<f64> {
    data::type_attr(index(id)?, attribute)
}

/// Chinese name, English where the game has none.
pub fn name(id: u64) -> String {
    match index(id) {
        Some(ix) => data::type_name_zh(ix).unwrap_or_else(|| data::type_name(ix)).to_owned(),
        None => format!("未知物品 {id}"),
    }
}

pub fn english_name(id: u64) -> &'static str {
    index(id).map(data::type_name).unwrap_or_default()
}

pub fn kind(id: u64) -> Kind {
    let Some(ix) = index(id) else { return Kind::Other };
    let record = data::ty(ix);
    match record.category {
        6 => Kind::Ship,
        7 | 32 => Kind::Module,
        8 => Kind::Charge,
        18 => Kind::Drone,
        87 => Kind::Fighter,
        20 if data::group_name(record.group).is_some_and(|group| group.contains("Booster")) => Kind::Booster,
        20 => Kind::Implant,
        _ => Kind::Other,
    }
}

pub fn slot(id: u64) -> Option<Slot> {
    data::type_effects(index(id)?).iter().find_map(|effect| match data::EFF_IDS[(effect >> 1) as usize] {
        12 => Some(Slot::High),
        13 => Some(Slot::Mid),
        11 => Some(Slot::Low),
        2663 => Some(Slot::Rig),
        3772 => Some(Slot::Subsystem),
        6306 => Some(Slot::Service),
        _ => None,
    })
}

/// States an item can be put in, the same rule as the engine and the web app.
pub fn states(id: u64) -> Vec<ModState> {
    let mut states = vec![ModState::Offline, ModState::Online];
    let Some(ix) = index(id) else { return states };
    let has = |categories: &[u8]| data::type_effects(ix).iter().any(|effect| categories.contains(&data::EFF_META[(effect >> 1) as usize].cat));
    if has(&[1, 2]) && data::type_attr(ix, data::a::activationBlocked).unwrap_or(0.0) <= 0.0 {
        states.push(ModState::Active);
        if has(&[5]) {
            states.push(ModState::Overheated);
        }
    }
    states
}

pub fn default_state(id: u64) -> ModState {
    if states(id).contains(&ModState::Active) { ModState::Active } else { ModState::Online }
}

/// Charges that fit a module, by group and name.
pub fn charges(module: u64) -> Vec<u64> {
    use data::a;
    let Some(ix) = index(module) else { return Vec::new() };
    let groups: BTreeSet<u32> = [a::chargeGroup1, a::chargeGroup2, a::chargeGroup3, a::chargeGroup4, a::chargeGroup5].into_iter()
        .filter_map(|attribute| data::type_attr(ix, attribute)).map(|group| group as u32).filter(|group| *group > 0).collect();
    if groups.is_empty() {
        return Vec::new();
    }
    let size = data::type_attr(ix, a::chargeSize).filter(|size| *size > 0.0);
    let capacity = data::type_capacity(ix);
    let mut charges: Vec<(u32, String, u64)> = (0..data::type_count())
        .filter(|&charge| data::type_published(charge) && groups.contains(&data::ty(charge).group))
        .filter(|&charge| match (size, data::type_attr(charge, a::chargeSize)) { (Some(own), Some(other)) => own == other, _ => true })
        .filter(|&charge| capacity <= 0.0 || data::type_volume(charge) <= capacity)
        .map(|charge| { let id = u64::from(data::type_id_at(charge)); (data::ty(charge).group, name(id), id) })
        .collect();
    charges.sort();
    charges.into_iter().map(|(_, _, id)| id).collect()
}

/// Items whose Chinese or English name contains the text, best matches first.
pub fn search(text: &str, kinds: &[&str], limit: usize) -> Vec<u64> {
    let kinds: Vec<String> = kinds.iter().map(|kind| (*kind).to_owned()).collect();
    let found = exfa_core::search_kinds(text, limit, Some(&kinds));
    found.as_array().into_iter().flatten().filter_map(|item| item["type_id"].as_u64()).collect()
}

pub const FITTABLE: &[&str] = &["module", "subsystem", "charge", "drone", "fighter", "implant", "booster"];
pub const SHIPS: &[&str] = &["ship"];

pub fn takes_charges(module: u64) -> bool {
    attribute(module, data::a::chargeGroup1).is_some_and(|group| group > 0.0)
}

/// Tactical modes of a ship; empty for all but the tactical destroyers.
pub fn modes(ship: u64) -> Vec<u64> {
    const SHIP_MODIFIERS: u32 = 1306;
    let name = english_name(ship);
    (0..data::type_count()).filter(|&ix| data::ty(ix).group == SHIP_MODIFIERS && !name.is_empty() && data::type_name(ix).starts_with(name))
        .map(|ix| u64::from(data::type_id_at(ix))).collect()
}
