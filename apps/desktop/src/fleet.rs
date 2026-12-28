//! Fleets and opponents: a group document, calculated in one batch.
use crate::{lang::t, levels::{self, Key}, tf};
use exfa_format::{
    compile_group, summarize_group, CompiledGroup, FitDocument, Group, GroupActor, GroupDiagnostic, GroupDiagnosticSeverity, GroupRelation, GroupRelationKind, GroupSide, GroupSummary,
    Library, Presence, ResolveOptions,
};
use serde_json::Value;
use std::borrow::Cow;

pub struct FleetResult {
    pub summary: GroupSummary,
    /// Stats per actor id.
    pub ships: Vec<(String, Value)>,
    pub notes: Vec<String>,
}

/// Everything the calculation needs, so it can run in the background.
pub struct Prepared {
    compiled: CompiledGroup,
    notes: Vec<String>,
}

pub fn prepare(library: &Library, group: &Group) -> Result<Prepared, String> {
    let compiled = compile_group(library, group, &ResolveOptions::default()).map_err(|error| error.message)?;
    let notes = compiled.diagnostics.iter().filter(|note| note.severity != GroupDiagnosticSeverity::Info).map(|note| describe(group, note)).collect();
    Ok(Prepared { compiled, notes })
}

impl Prepared {
    pub fn run(self) -> Result<FleetResult, String> {
        let response: Value = serde_json::from_str(&exfa_core::batch_json(&self.compiled.request.to_string())).map_err(|error| error.to_string())?;
        let ships = response["results"].as_array().into_iter().flatten()
            .filter_map(|row| Some((row["id"].as_str()?.to_owned(), row["stats"].clone()))).collect();
        let mut notes = self.notes;
        if let Some(problem) = response.pointer("/error/message").and_then(Value::as_str) {
            return Err(problem.to_owned());
        }
        for row in response["results"].as_array().into_iter().flatten() {
            if let Some(problem) = row.pointer("/error/message").and_then(Value::as_str) {
                let name = self.compiled.actors.iter().find(|actor| row["id"] == actor.id.as_str()).map_or(t("?", "？"), |actor| actor.label.as_str());
                notes.push(tf!("{name} cannot be calculated: {problem}", "{name} 算不了：{problem}"));
            }
        }
        Ok(FleetResult { summary: summarize_group(&self.compiled.actors, &self.compiled.attacks, &response), ships, notes })
    }
}

fn describe(group: &Group, note: &GroupDiagnostic) -> String {
    let actor = note.actor_id.as_ref().and_then(|id| group.actors.iter().find(|actor| &actor.id == id)).and_then(|actor| actor.label.clone());
    let text = match note.code.as_str() {
        "VARIANT_MISSING" => t("the variant it uses is gone, so it flies the main", "用到的变体已经没有了，先按主体算"),
        "FIT_MISSING" => t("its fit is no longer in the library", "用到的配置已经不在库里"),
        "ATTACK_OVER_ASSIGNED" => t("more ships attack than there are", "分配出去的攻击舰数比实际多"),
        "ITEM_OVER_ASSIGNED" => t("one module is used on too many targets", "同一件装备分配给了太多目标"),
        "ITEM_MISSING" => t("a module used here is no longer fitted", "关系里用到的装备已经不在船上"),
        "SOURCE_MISSING" | "TARGET_MISSING" => t("a ship named here is no longer in the fleet", "有一条关系里的船已经不在舰队里"),
        "ATTACK_SAME_SIDE" => t("attacks its own side", "在攻击自己人"),
        "COMMAND_ACROSS_SIDES" => t("command bursts go to the other side", "指挥加成给了对面"),
        "SELF_TARGET" => t("targets itself", "有一条关系的目标是自己"),
        "BAD_COUNT" | "BAD_AMOUNT" => t("the number is not valid", "数量不对"),
        _ => return note.message.clone(),
    };
    actor.map_or_else(|| text.to_owned(), |actor| tf!("{actor}: {text}", "{actor}：{text}"))
}

/// What a fit has that could act on other ships: item ids and types.
pub fn items(document: &FitDocument) -> Vec<(String, u64)> {
    let fit = &document.fit;
    fit.modules.iter().filter(|module| crate::catalog::states(module.type_id).len() > 2).filter_map(|module| Some((module.id.clone()?, module.type_id)))
        .chain(fit.drones.iter().filter_map(|drones| Some((drones.id.clone()?, drones.type_id))))
        .chain(fit.fighters.iter().filter_map(|fighter| Some((fighter.id.clone()?, fighter.type_id)))).collect()
}

/// The fit a ship of a fleet flies: the main or the variant it names. Without that variant it is the main, as in the calculation.
pub fn fit_of<'a>(library: &'a Library, actor: &GroupActor) -> Option<Cow<'a, FitDocument>> {
    levels::loadout(library, &key_of(actor)).or_else(|| levels::loadout(library, &Key::main(&actor.fit_id)))
}
pub fn key_of(actor: &GroupActor) -> Key {
    Key { fit: actor.fit_id.clone(), variant: actor.variant_id.clone() }
}

pub fn add_actor(group: &mut Group, library: &Library, key: &Key, side: GroupSide) {
    let name = levels::title(library, key).unwrap_or_default();
    group.actors.push(GroupActor {
        id: crate::model::new_id(), fit_id: key.fit.clone(), variant_id: key.variant.clone(), label: Some(name), side: Some(side), count: Some(1.0), ..Default::default()
    });
}

/// Removes ships and everything that refers to them.
pub fn remove_actor(group: &mut Group, id: &str) {
    group.actors.retain(|actor| actor.id != id);
    for relation in &mut group.relations {
        relation.targets.retain(|target| target != id);
    }
    group.relations.retain(|relation| relation.source != id && !relation.targets.is_empty());
}

pub fn side(actor: &GroupActor) -> GroupSide {
    actor.side.unwrap_or_default()
}

pub fn add_relation(group: &mut Group, kind: GroupRelationKind, source: &str, targets: Vec<String>) {
    let distance = if kind == GroupRelationKind::Command { Presence::Missing } else { Presence::Value(10_000.0) };
    group.relations.push(GroupRelation {
        id: crate::model::new_id(), kind, source: source.to_owned(), targets, distance_m: distance, enabled: Some(true), ..Default::default()
    });
}

/// Every ship shoots at the first ship of the other side: a start that shows numbers at once.
pub fn attack_each_other(group: &mut Group) {
    group.relations.retain(|relation| relation.kind != GroupRelationKind::Attack);
    let first = |wanted: GroupSide| group.actors.iter().find(|actor| side(actor) == wanted).map(|actor| actor.id.clone());
    let (friend, foe) = (first(GroupSide::Friendly), first(GroupSide::Hostile));
    let attacks: Vec<(String, String)> = group.actors.iter().filter_map(|actor| {
        let target = if side(actor) == GroupSide::Friendly { &foe } else { &friend };
        Some((actor.id.clone(), target.clone()?))
    }).collect();
    for (source, target) in attacks {
        add_relation(group, GroupRelationKind::Attack, &source, vec![target]);
    }
}
