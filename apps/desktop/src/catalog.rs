//! Names and fitting rules of the items, read from the game data inside the engine.
use crate::{lang::{self, t, Lang}, tf};
use exfa_core::data;
use exfa_format::{ModState, Slot};
use serde_json::{json, Value};
use std::{collections::{BTreeSet, HashMap, HashSet}, sync::OnceLock};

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

/// The name in the language of the interface; English where the game has no Chinese one.
pub fn name(id: u64) -> String {
    match index(id) {
        Some(ix) => name_at(ix).to_owned(),
        None => tf!("Unknown item {id}", "未知物品 {id}"),
    }
}

fn name_at(ix: usize) -> &'static str {
    if lang::now() == Lang::Chinese { data::type_name_zh(ix).unwrap_or_else(|| data::type_name(ix)) } else { data::type_name(ix) }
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

/// Items whose Chinese or English name contains the text, best matches first, then those the player slang means (mwd, lse, dc 2).
pub fn search(text: &str, kinds: &[Kind], limit: usize) -> Vec<u64> {
    let named = exfa_core::search_kinds(text, 400, None);
    let slang = exfa_core::lookup::market_search(&json!({ "query": text, "filter": "everything" }));
    let ids = named.as_array().into_iter().flatten().filter_map(|item| item["type_id"].as_u64())
        .chain(slang["type_ids"].as_array().into_iter().flatten().filter_map(Value::as_u64));
    let mut seen = HashSet::new();
    ids.filter(|&id| { let kind = kind(id); kind != Kind::Other && (kinds.is_empty() || kinds.contains(&kind)) && seen.insert(id) }).take(limit).collect()
}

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

/// English and Chinese.
type Pair = (&'static str, &'static str);

/// Names of market groups, item groups and attributes (see build.rs).
struct Names {
    /// Parent (0 for the top) and name.
    market: HashMap<u32, (u32, Pair)>,
    groups: HashMap<u32, Pair>,
    attributes: HashMap<u32, Pair>,
    /// By attribute.
    units: HashMap<u32, Pair>,
}

fn names() -> &'static Names {
    static NAMES: OnceLock<Names> = OnceLock::new();
    NAMES.get_or_init(|| {
        let mut names = Names { market: HashMap::new(), groups: HashMap::new(), attributes: HashMap::new(), units: HashMap::new() };
        for line in include_str!(concat!(env!("OUT_DIR"), "/names.tsv")).lines() {
            let mut parts = line.split('\t');
            let (Some(kind), Some(id), Some(parent), Some(english), Some(chinese)) = (parts.next(), parts.next().and_then(|id| id.parse::<u32>().ok()), parts.next(), parts.next(), parts.next()) else { continue };
            let name = (english, chinese);
            match kind {
                "m" => { names.market.insert(id, (parent.parse().unwrap_or(0), name)); }
                "g" => { names.groups.insert(id, name); }
                "a" => { names.attributes.insert(id, name); }
                _ => { names.units.insert(id, name); }
            }
        }
        names
    })
}

pub fn group_name(id: u64) -> &'static str {
    index(id).and_then(|ix| names().groups.get(&data::ty(ix).group)).map(|name| t(name.0, name.1)).unwrap_or_default()
}

/// How an item differs from the plain version: a short mark and what it stands for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Meta {
    Tech2,
    Storyline,
    Faction,
    Officer,
    Deadspace,
    Level(i16),
}
impl Meta {
    pub fn mark(self) -> String {
        match self {
            Meta::Tech2 => "T2".to_owned(),
            Meta::Storyline => "S".to_owned(),
            Meta::Faction => "F".to_owned(),
            Meta::Officer => "O".to_owned(),
            Meta::Deadspace => "D".to_owned(),
            Meta::Level(level) => format!("M{level}"),
        }
    }
}

pub fn meta(id: u64) -> Option<Meta> {
    let ix = index(id)?;
    match data::type_meta_group(ix) {
        Some(1) => None,
        Some(2) => Some(Meta::Tech2),
        Some(3) => Some(Meta::Storyline),
        Some(4) => Some(Meta::Faction),
        Some(5) => Some(Meta::Officer),
        Some(6) => Some(Meta::Deadspace),
        _ => data::type_meta_level(ix).filter(|level| *level > 0).map(Meta::Level),
    }
}

pub fn meta_level(id: u64) -> i16 {
    index(id).and_then(data::type_meta_level).unwrap_or(0)
}

/// Other versions of an item, itself included, from the plain one up.
pub fn variations(id: u64) -> Vec<u64> {
    let Some(ix) = index(id) else { return Vec::new() };
    let mut items: Vec<u64> = exfa_core::lookup::variations_ix(ix).into_iter().filter(|&ix| data::type_published(ix)).map(|ix| u64::from(data::type_id_at(ix))).collect();
    if !items.contains(&id) {
        items.push(id);
    }
    items.sort_by_cached_key(|&item| (meta_level(item), name(item)));
    items
}

/// The attributes a player looks at first, with unit.
pub fn quick_attributes(id: u64) -> Vec<(&'static str, String)> {
    const QUICK: [&str; 22] = ["cpu", "power", "capacitorNeed", "rateOfFire", "duration", "damageMultiplier", "optimalRange", "maxRange", "falloff", "trackingSpeed",
        "speedFactor", "missileVelocity", "maxVelocity", "energyNeutralizerAmount", "powerTransferAmount", "shieldBonus", "armorDamageAmount", "capacityBonus",
        "armorHPBonusAdd", "signatureRadius", "hiSlots", "droneBandwidth"];
    QUICK.iter().filter_map(|key| {
        let attribute = data::attr_by_name(key)?;
        let value = data::type_attr(index(id)?, attribute).filter(|value| *value != 0.0)?;
        let (name, unit) = (names().attributes.get(&u32::from(attribute))?, names().units.get(&u32::from(attribute)).copied().unwrap_or_default());
        // The game stores times in milliseconds and shows seconds.
        let value = if matches!(*key, "rateOfFire" | "duration") { value / 1000.0 } else { value };
        // Counts have an English word for a unit.
        let unit = if unit.0 == "Fitting slots" { "" } else { t(unit.0, unit.1) };
        let digits = if value.fract() == 0.0 { 0 } else { 2 };
        Some((t(name.0, name.1), format!("{} {unit}", crate::stats::text(value, digits)).trim().to_owned()))
    }).collect()
}

#[derive(Clone, Debug, PartialEq)]
pub enum MarketRow {
    Group { id: u32, name: &'static str, depth: usize, open: bool, count: usize },
    Item { id: u64, depth: usize },
}

/// The market in the order of one language.
struct Market {
    /// Groups below a group, by name; 0 is the top.
    children: HashMap<u32, Vec<u32>>,
    items: HashMap<u32, Vec<u64>>,
}

fn market() -> &'static Market {
    static MARKETS: [OnceLock<Market>; 2] = [OnceLock::new(), OnceLock::new()];
    let lang = lang::now();
    MARKETS[usize::from(lang == Lang::Chinese)].get_or_init(|| {
        let mut market = Market { children: HashMap::new(), items: HashMap::new() };
        for (&id, &(parent, _)) in &names().market {
            market.children.entry(parent).or_default().push(id);
        }
        for children in market.children.values_mut() {
            children.sort_by_key(|id| group_title(*id));
        }
        for ix in (0..data::type_count()).filter(|&ix| data::type_published(ix)) {
            let id = u64::from(data::type_id_at(ix));
            if let Some(group) = data::type_market_group(ix).filter(|_| kind(id) != Kind::Other) {
                market.items.entry(group).or_default().push(id);
            }
        }
        for items in market.items.values_mut() {
            items.sort_by_cached_key(|&id| (meta_level(id), name(id)));
        }
        market
    })
}

fn group_title(id: u32) -> &'static str {
    names().market.get(&id).map(|(_, name)| t(name.0, name.1)).unwrap_or_default()
}

/// The market tree as far as it is unfolded. `kinds` limits it to some kinds of items; empty means all.
pub fn market_rows(open: &HashSet<u32>, kinds: &[Kind]) -> Vec<MarketRow> {
    fn count(group: u32, kinds: &[Kind]) -> usize {
        let market = market();
        market.items.get(&group).map_or(0, |items| items.iter().filter(|&&id| kinds.is_empty() || kinds.contains(&kind(id))).count())
            + market.children.get(&group).into_iter().flatten().map(|&child| count(child, kinds)).sum::<usize>()
    }
    fn walk(group: u32, depth: usize, open: &HashSet<u32>, kinds: &[Kind], rows: &mut Vec<MarketRow>) {
        for &id in market().children.get(&group).into_iter().flatten() {
            let count = count(id, kinds);
            if count == 0 {
                continue;
            }
            let is_open = open.contains(&id);
            rows.push(MarketRow::Group { id, name: group_title(id), depth, open: is_open, count });
            if is_open {
                walk(id, depth + 1, open, kinds, rows);
                rows.extend(market().items.get(&id).into_iter().flatten().filter(|&&id| kinds.is_empty() || kinds.contains(&kind(id)))
                    .map(|&id| MarketRow::Item { id, depth: depth + 1 }));
            }
        }
    }
    let mut rows = Vec::new();
    walk(0, 0, open, kinds, &mut rows);
    rows
}

/// The groups to unfold to see an item.
pub fn market_path(id: u64) -> Vec<u32> {
    let mut path = Vec::new();
    let mut group = index(id).and_then(data::type_market_group);
    while let Some(id) = group.filter(|id| *id != 0) {
        path.push(id);
        group = names().market.get(&id).map(|(parent, _)| *parent);
    }
    path
}

/// What an item is for, which decides the numbers worth comparing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Role {
    Propulsion,
    Weapon,
    Tank,
    Ewar,
    Capacitor,
    General,
}

pub fn role(id: u64) -> Role {
    let group = index(id).and_then(|ix| data::group_name(data::ty(ix).group)).unwrap_or_default();
    let text = format!("{} {group}", english_name(id)).to_lowercase();
    let has = |words: &[&str]| words.iter().any(|word| text.contains(word));
    if has(&["afterburn", "microwarp", "micro jump", "propulsion"]) { Role::Propulsion }
    else if has(&["energy weapon", "projectile weapon", "hybrid weapon", "precursor weapon", "missile launcher", "launcher", "gyrostab", "heat sink", "magnetic field stab", "ballistic control",
        "entropic radiation", "tracking enhancer", "tracking computer", "missile guidance", "drone damage", "drone"]) { Role::Weapon }
    else if has(&["shield", "armor", "hull", "damage control"]) { Role::Tank }
    else if has(&["stasis", "webifier", "scrambler", "disrupt", "neutralizer", "nosferatu", "dampener", "painter", "ecm", "jammer", "grappler"]) { Role::Ewar }
    else if has(&["capacitor", "cap battery", "cap recharger", "power diagnostic"]) { Role::Capacitor }
    else { Role::General }
}
