//! Changes to fits. Every function takes a document and leaves the library folder and the screen to others.
use crate::catalog::{self, Kind};
use exfa_format::{
    Character, DamagePattern, Fit, FitCargo, FitDocument, FitDrone, FitFighter, FitModule, FitRefs, InstallOptions, Library, Presence, Slot,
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
    for (id, name, level) in [("all5", "全部技能 5 级", 5), ("all4", "全部技能 4 级", 4), ("all0", "没有技能", 0)] {
        library.characters.insert(id.to_owned(), Character {
            id: id.to_owned(), name: name.to_owned(), default_level: level, builtin: Some(true), ..Default::default()
        });
    }
    let damage = [("uniform", "平均伤害", [25.0; 4]), ("em", "电磁", [100.0, 0.0, 0.0, 0.0]), ("thermal", "热能", [0.0, 100.0, 0.0, 0.0]),
        ("kinetic", "动能", [0.0, 0.0, 100.0, 0.0]), ("explosive", "爆炸", [0.0, 0.0, 0.0, 100.0])];
    for (id, name, [em, thermal, kinetic, explosive]) in damage {
        library.damage_patterns.insert(id.to_owned(), DamagePattern {
            id: id.to_owned(), name: name.to_owned(), em, thermal, kinetic, explosive, builtin: Some(true), ..Default::default()
        });
    }
    let targets = [("none", "理想目标", None), ("frigate", "护卫舰", Some([35.0, 400.0, 40.0])), ("cruiser", "巡洋舰", Some([125.0, 250.0, 150.0])),
        ("battleship", "战列舰", Some([400.0, 100.0, 400.0]))];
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

/// Loads a charge into every module of the same type, the way players think of a weapon group.
pub fn load_charge(fit: &mut Fit, module: usize, charge: Option<u64>) {
    let Some(kind) = fit.modules.get(module).map(|module| module.type_id) else { return };
    for module in fit.modules.iter_mut().filter(|module| module.type_id == kind) {
        module.charge_type_id = charge.map_or(Presence::Null, Presence::Value);
    }
}

/// EFT, DNA, ESI, XML and the other text formats, read by the engine's own importer.
pub fn import_text(text: &str) -> Result<Vec<FitDocument>, String> {
    let read = exfa_formats::format_import(&json!({ "text": text, "format": "auto" }));
    if let Some(message) = read.pointer("/error/message").and_then(Value::as_str) {
        return Err(message.to_owned());
    }
    let fits: Vec<FitDocument> = read["fits"].as_array().into_iter().flatten().filter_map(from_request).collect();
    if fits.is_empty() { Err("里面没有配置".to_owned()) } else { Ok(fits) }
}

fn from_request(request: &Value) -> Option<FitDocument> {
    let ship = request["ship"]["type_id"].as_u64()?;
    let mut document = new_fit(ship, request["name"].as_str().filter(|name| !name.is_empty()).unwrap_or("导入的配置"));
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
        module.slot = module.slot.or_else(|| catalog::slot(module.type_id));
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
pub fn eft_text(library: &Library, id: &str) -> Result<String, String> {
    let request = exfa_format::resolve(library, id).map_err(|error| error.message)?;
    let text = exfa_formats::format_export(&json!({ "fit": request, "name": library.fits[id].name, "format": "eft" }), None);
    text["text"].as_str().map(str::to_owned).ok_or_else(|| text["error"]["message"].as_str().unwrap_or("无法导出").to_owned())
}
