//! Changes to fits. Every function takes a document and leaves the library folder and the screen to others.
use crate::{catalog::{self, Kind}, lang::t, levels::{self, Key}, tf};
use exfa_format::{
    Character, DamagePattern, Fit, FitCargo, FitDocument, FitDrone, FitFighter, FitModule, FitRefs, InstallOptions, Library, ModState, Presence, Slot,
    TargetProfile,
};
use serde_json::{json, Value};

pub fn new_id() -> String {
    (InstallOptions::now().new_id)()
}
pub fn now() -> String {
    InstallOptions::now().now
}

/// The records every EXFA program knows; they are never stored in a library folder.
pub fn add_builtins(library: &mut Library) {
    for (id, name, level) in [("all5", t("All skills V", "全部技能 5 级"), 5), ("all4", t("All skills IV", "全部技能 4 级"), 4), ("all0", t("No skills", "没有技能"), 0)] {
        library.characters.insert(id.to_owned(), Character {
            id: id.to_owned(), name: name.to_owned(), default_level: level, builtin: Some(true), ..Default::default()
        });
    }
    let damage = [("uniform", t("Uniform", "平均伤害"), [25.0; 4]), ("em", t("EM", "电磁"), [100.0, 0.0, 0.0, 0.0]), ("thermal", t("Thermal", "热能"), [0.0, 100.0, 0.0, 0.0]),
        ("kinetic", t("Kinetic", "动能"), [0.0, 0.0, 100.0, 0.0]), ("explosive", t("Explosive", "爆炸"), [0.0, 0.0, 0.0, 100.0])];
    for (id, name, [em, thermal, kinetic, explosive]) in damage {
        library.damage_patterns.insert(id.to_owned(), DamagePattern {
            id: id.to_owned(), name: name.to_owned(), em, thermal, kinetic, explosive, builtin: Some(true), ..Default::default()
        });
    }
    let targets = [("none", t("Ideal target", "理想目标"), None), ("frigate", t("Frigate", "护卫舰"), Some([35.0, 400.0, 40.0])), ("cruiser", t("Cruiser", "巡洋舰"), Some([125.0, 250.0, 150.0])),
        ("battleship", t("Battleship", "战列舰"), Some([400.0, 100.0, 400.0]))];
    for (id, name, size) in targets {
        let field = |index: usize| size.map_or(Presence::Missing, |size: [f64; 3]| Presence::Value(size[index]));
        library.target_profiles.insert(id.to_owned(), TargetProfile {
            id: id.to_owned(), name: name.to_owned(), signature_radius: field(0), max_velocity: field(1), radius: field(2), builtin: Some(true),
            ..Default::default()
        });
    }
}

pub fn new_fit(ship: u64, name: &str) -> FitDocument {
    let now = now();
    let mut document = FitDocument {
        format: "exfa/fit@1".to_owned(), id: new_id(), name: name.to_owned(), created: Some(now.clone()), modified: Some(now),
        refs: FitRefs { character_id: "all5".to_owned(), damage_pattern_id: "uniform".to_owned(), target_profile_id: "none".to_owned(), ..Default::default() },
        ..Default::default()
    };
    document.fit.ship.type_id = ship;
    document
}

/// Puts an item where it belongs, as many times as asked. False when it cannot be fitted.
pub fn add_item(fit: &mut Fit, item: u64) -> bool {
    match catalog::kind(item) {
        Kind::Module => {
            let Some(slot) = catalog::slot(item) else { return false };
            if slot == Slot::Subsystem {
                let place = |id: u64| catalog::attribute(id, exfa_core::data::a::subSystemSlot);
                fit.modules.retain(|module| module.slot != Some(Slot::Subsystem) || place(module.type_id) != place(item));
            }
            fit.modules.push(FitModule {
                id: Some(new_id()), type_id: item, slot: Some(slot), state: Some(catalog::default_state(item)), ..Default::default()
            });
        }
        Kind::Charge => {
            let mut loaded = false;
            for module in &mut fit.modules {
                if catalog::charges(module.type_id).contains(&item) {
                    module.charge_type_id = Presence::Value(item);
                    loaded = true;
                }
            }
            if !loaded {
                match fit.cargo.iter_mut().find(|cargo| cargo.type_id == item) {
                    Some(cargo) => cargo.quantity += 1,
                    None => fit.cargo.push(FitCargo { id: Some(new_id()), type_id: item, quantity: 1, ..Default::default() }),
                }
            }
        }
        Kind::Drone => match fit.drones.iter_mut().find(|drones| drones.type_id == item) {
            Some(drones) => { drones.quantity += 1; drones.active += 1; }
            None => fit.drones.push(FitDrone { id: Some(new_id()), type_id: item, quantity: 1, active: 1, ..Default::default() }),
        },
        Kind::Fighter => {
            let size = catalog::attribute(item, exfa_core::data::a::fighterSquadronMaxSize).unwrap_or(1.0);
            fit.fighters.push(FitFighter { id: Some(new_id()), type_id: item, quantity: size as u64, active: true, ..Default::default() });
        }
        Kind::Implant => {
            let place = |id: u64| catalog::attribute(id, exfa_core::data::a::implantness);
            fit.implants.retain(|other| place(*other) != place(item));
            fit.implants.push(item);
        }
        Kind::Booster => {
            let place = |id: u64| catalog::attribute(id, exfa_core::data::a::boosterness);
            fit.boosters.retain(|other| place(other["type_id"].as_u64().unwrap_or(0)) != place(item));
            fit.boosters.push(json!({ "type_id": item }));
        }
        Kind::Ship | Kind::Other => return false,
    }
    true
}

/// EFT, DNA, ESI, XML and the other text formats, read by the engine's own importer.
pub fn import_text(text: &str) -> Result<Vec<FitDocument>, String> {
    let read = exfa_formats::format_import(&json!({ "text": text, "format": "auto" }));
    if let Some(message) = read.pointer("/error/message").and_then(Value::as_str) {
        return Err(message.to_owned());
    }
    let fits: Vec<FitDocument> = read["fits"].as_array().into_iter().flatten().filter_map(from_request).collect();
    if fits.is_empty() { Err(t("there is no fit in it", "里面没有配置").to_owned()) } else { Ok(fits) }
}

fn from_request(request: &Value) -> Option<FitDocument> {
    let ship = request["ship"]["type_id"].as_u64()?;
    let mut document = new_fit(ship, request["name"].as_str().filter(|name| !name.is_empty()).unwrap_or(t("Imported fit", "导入的配置")));
    document.notes = request["notes"].as_str().filter(|notes| !notes.is_empty()).map(str::to_owned);
    if let Some(mode) = request["ship"]["mode_type_id"].as_u64() {
        document.fit.ship.mode_type_id = Presence::Value(mode);
    }
    let items = |key: &str| request[key].as_array().cloned().unwrap_or_default();
    let fit = &mut document.fit;
    for item in items("modules") {
        let mut module: FitModule = serde_json::from_value(json!({
            "type_id": item["type_id"], "slot": item["slot"], "state": item["state"], "charge_type_id": item["charge_type_id"], "mutation": item["mutation"],
        })).ok()?;
        module.id = Some(new_id());
        module.slot = module.slot.clone().or_else(|| catalog::slot(module.type_id));
        module.state = module.state.or_else(|| Some(catalog::default_state(module.type_id)));
        fit.modules.push(module);
    }
    for item in items("drones") {
        let quantity = item["quantity"].as_u64().unwrap_or(1);
        fit.drones.push(FitDrone {
            id: Some(new_id()), type_id: item["type_id"].as_u64()?, quantity, active: item["active"].as_u64().unwrap_or(0),
            mutation: serde_json::from_value(item["mutation"].clone()).unwrap_or_default(), ..Default::default()
        });
    }
    // The text formats do not say which drones are out; like the web app, take all of them then.
    if fit.drones.iter().all(|drones| drones.active == 0) {
        for drones in &mut fit.drones {
            drones.active = drones.quantity;
        }
    }
    for item in items("fighters") {
        fit.fighters.push(FitFighter {
            id: Some(new_id()), type_id: item["type_id"].as_u64()?, quantity: item["quantity"].as_u64().unwrap_or(1),
            active: item["active"].as_bool().unwrap_or(true), ..Default::default()
        });
    }
    for item in items("cargo") {
        fit.cargo.push(FitCargo { id: Some(new_id()), type_id: item["type_id"].as_u64()?, quantity: item["quantity"].as_u64().unwrap_or(1), ..Default::default() });
    }
    fit.implants = items("implants").iter().filter_map(Value::as_u64).collect();
    fit.boosters = items("boosters");
    Some(document)
}

/// The fit as EFT text, which the game and every other tool can read.
pub fn eft_text(library: &Library, key: &Key) -> Result<String, String> {
    let options = exfa_format::ResolveOptions { variant: key.variant.clone(), ..Default::default() };
    let request = exfa_format::resolve_with_options(library, &key.fit, options).map_err(|error| error.message)?;
    let text = exfa_formats::format_export(&json!({ "fit": request, "name": levels::title(library, key), "format": "eft" }), None);
    text["text"].as_str().map(str::to_owned).ok_or_else(|| text["error"]["message"].as_str().unwrap_or(t("It cannot be exported", "无法导出")).to_owned())
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum List {
    Module,
    Drone,
    Fighter,
    Cargo,
    Implant,
    Booster,
}

impl List {
    /// Its name in the document.
    pub fn name(self) -> &'static str {
        match self { List::Module => "modules", List::Drone => "drones", List::Fighter => "fighters", List::Cargo => "cargo", List::Implant => "implants", List::Booster => "boosters" }
    }
}

/// The row of a fit the user has chosen.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Picked {
    pub list: List,
    pub index: usize,
}

pub fn item_at(fit: &Fit, picked: Picked) -> Option<u64> {
    match picked.list {
        List::Module => fit.modules.get(picked.index).map(|module| module.type_id),
        List::Drone => fit.drones.get(picked.index).map(|drones| drones.type_id),
        List::Fighter => fit.fighters.get(picked.index).map(|fighter| fighter.type_id),
        List::Cargo => fit.cargo.get(picked.index).map(|cargo| cargo.type_id),
        List::Implant => fit.implants.get(picked.index).copied(),
        List::Booster => fit.boosters.get(picked.index)?["type_id"].as_u64(),
    }
}

/// What picking an item from the market does while a row of the fit is chosen; the same three ways as in the web app.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum How {
    /// Replaces the chosen row when the item goes in the same place, adds it otherwise.
    #[default]
    Smart,
    Replace,
    Add,
}

pub fn slot_of(module: &FitModule) -> Option<Slot> {
    module.slot.clone().or_else(|| catalog::slot(module.type_id))
}

/// The modules that change together with this one: its weapon group, or itself.
pub fn together(fit: &Fit, index: usize) -> Vec<usize> {
    match fit.modules.get(index).and_then(|module| module.group.as_ref()) {
        Some(group) => (0..fit.modules.len()).filter(|&other| fit.modules[other].group.as_ref() == Some(group)).collect(),
        None => vec![index],
    }
}

/// Puts a market item into the fit and says what happened, or why it cannot be done.
pub fn place(fit: &mut Fit, picked: Option<Picked>, item: u64, how: How) -> Result<String, String> {
    let name = catalog::name(item);
    let row = |list: List| picked.filter(|picked| picked.list == list).map(|picked| picked.index);
    // In the cargo hold anything can take the place of anything; without being asked only its own kind does.
    if let Some(cargo) = row(List::Cargo).filter(|_| how != How::Add).and_then(|index| fit.cargo.get_mut(index)) {
        if how == How::Replace || catalog::group_name(cargo.type_id) == catalog::group_name(item) {
            let before = catalog::name(std::mem::replace(&mut cargo.type_id, item));
            return Ok(tf!("{before} replaced with {name}", "{before} 换成了 {name}"));
        }
    }
    match catalog::kind(item) {
        Kind::Module => {
            let chosen = row(List::Module).filter(|index| *index < fit.modules.len());
            let fits = chosen.is_some_and(|index| catalog::slot(item).is_some() && slot_of(&fit.modules[index]) == catalog::slot(item));
            if how == How::Replace && !fits {
                return Err(if chosen.is_some() { t("That goes into a different slot", "槽位不同，换不了") } else { t("First select a module in the same kind of slot", "先选中一件同槽位的装备") }.to_owned());
            }
            if let (Some(index), true, true) = (chosen, fits, how != How::Add) {
                let before = catalog::name(fit.modules[index].type_id);
                let charges = catalog::charges(item);
                for index in together(fit, index) {
                    let module = &mut fit.modules[index];
                    module.type_id = item;
                    if module.state != Some(ModState::Offline) {
                        module.state = Some(catalog::default_state(item));
                    }
                    if !module.charge_type_id.as_ref().is_some_and(|charge| charges.contains(charge)) {
                        module.charge_type_id = Presence::Null;
                    }
                    module.mutation = Presence::Missing;
                }
                return Ok(tf!("{before} replaced with {name}", "{before} 换成了 {name}"));
            }
        }
        Kind::Charge if how != How::Add => {
            if let Some(index) = row(List::Module).filter(|&index| fit.modules.get(index).is_some_and(|module| catalog::charges(module.type_id).contains(&item))) {
                for index in together(fit, index) {
                    fit.modules[index].charge_type_id = Presence::Value(item);
                }
                return Ok(tf!("Loaded {name}", "装上了 {name}"));
            }
        }
        Kind::Drone if how != How::Add => {
            if let Some(drones) = row(List::Drone).and_then(|index| fit.drones.get_mut(index)) {
                let before = catalog::name(std::mem::replace(&mut drones.type_id, item));
                drones.mutation = Presence::Missing;
                return Ok(tf!("{before} replaced with {name}", "{before} 换成了 {name}"));
            }
        }
        Kind::Fighter if how != How::Add => {
            if let Some(fighter) = row(List::Fighter).and_then(|index| fit.fighters.get_mut(index)) {
                let before = catalog::name(std::mem::replace(&mut fighter.type_id, item));
                let most = catalog::attribute(item, exfa_core::data::a::fighterSquadronMaxSize).unwrap_or(1.0) as u64;
                fighter.quantity = fighter.quantity.min(most);
                return Ok(tf!("{before} replaced with {name}", "{before} 换成了 {name}"));
            }
        }
        _ => {}
    }
    if add_item(fit, item) { Ok(tf!("Added {name}", "加上了 {name}")) } else { Err(tf!("{name} does not fit here", "{name} 不能装在这里")) }
}

/// Puts the loose modules of this type into one group, or takes the group apart again.
pub fn group_or_split(fit: &mut Fit, index: usize) {
    let Some(module) = fit.modules.get(index).cloned() else { return };
    if module.group.as_ref().is_some() {
        for index in together(fit, index) {
            fit.modules[index].group = Presence::Missing;
        }
        return;
    }
    let next = 1 + fit.modules.iter().filter_map(|module| module.group.as_ref().copied()).max().unwrap_or(0);
    for other in fit.modules.iter_mut().filter(|other| other.type_id == module.type_id && other.group.as_ref().is_none()) {
        other.group = Presence::Value(next);
    }
}

pub fn remove_modules(fit: &mut Fit, index: usize) {
    let gone = together(fit, index);
    let mut at = 0;
    fit.modules.retain(|_| { at += 1; !gone.contains(&(at - 1)) });
}
