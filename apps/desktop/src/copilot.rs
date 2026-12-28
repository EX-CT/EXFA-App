//! Working on a fit together with an agent. The agent writes down its steps, the program plays them on drafts and calculates them;
//! only the user's choice changes the fit. Both files are described in docs/copilot.md.
use crate::{catalog::{self, Kind}, compare, diff::{self, Change}, lang::t, levels::{self, Key}, model, stats, tf};
use exfa_format::{Fit, FitDocument, Library, ModState, Presence};
use serde::Deserialize;
use serde_json::{json, Map, Value};
use std::{collections::HashSet, fs, path::{Path, PathBuf}, time::SystemTime};

/// Written by the agent.
pub fn file(library: &Path) -> PathBuf {
    library.join(".exfa").join("copilot.json")
}
/// Written by this program: what the user has open and what became of the agent's steps.
pub fn state_file(library: &Path) -> PathBuf {
    library.join(".exfa").join("desktop.json")
}
pub fn written(library: &Path) -> Option<SystemTime> {
    fs::metadata(file(library)).ok()?.modified().ok()
}

/// Puts a file in place at once, so nobody reads half of it.
pub fn write(target: &Path, text: &str) -> std::io::Result<()> {
    if let Some(folder) = target.parent() {
        fs::create_dir_all(folder)?;
    }
    let part = target.with_extension("part");
    fs::write(&part, text)?;
    fs::rename(&part, target)
}

/// The draft everything starts from.
pub const ORIGINAL: &str = "";

#[derive(Clone, Debug, Default, Deserialize)]
pub struct Document {
    #[serde(default)]
    pub format: String,
    /// New with every write; the answer names it.
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub session: String,
    pub agent: Option<String>,
    /// A fit of the library, or a hull for a fit from nothing.
    pub fit: Option<String>,
    /// A variant of that fit; without it the main.
    pub variant: Option<String>,
    pub ship: Option<u64>,
    #[serde(default)]
    pub goal: String,
    #[serde(default)]
    pub options: Vec<RawOption>,
    #[serde(default)]
    pub steps: Vec<RawStep>,
    pub ask: Option<Ask>,
}

#[derive(Clone, Debug, Default, Deserialize)]
pub struct RawOption {
    pub key: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub text: String,
    /// An option before this one to go on from; the original otherwise.
    pub from: Option<String>,
}

#[derive(Clone, Debug, Default, Deserialize)]
pub struct RawStep {
    #[serde(default)]
    pub option: String,
    #[serde(default)]
    pub text: String,
    #[serde(default)]
    pub changes: Vec<Value>,
}

/// The agent is done and wants the user to choose.
#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
pub struct Ask {
    #[serde(default)]
    pub text: String,
    pub best: Option<String>,
}

#[derive(Deserialize)]
#[serde(tag = "op", rename_all = "lowercase")]
enum Op {
    /// Puts another item in the place of one that is fitted.
    Swap { out: u64, into: u64, count: Option<u64> },
    Add { item: u64, count: Option<u64>, charge: Option<u64>, state: Option<ModState> },
    Remove { item: u64, count: Option<u64> },
    /// Ammo for every module of a kind; none unloads.
    Load { item: u64, charge: Option<u64> },
    State { item: u64, state: ModState, count: Option<u64> },
    /// How many drones, fighters or cargo items there are, and how many drones are out.
    Quantity { item: u64, count: u64, active: Option<u64> },
    Mode { item: u64 },
    /// A complete fit as EFT text.
    Fit { eft: String },
}

/// Every module and drone gets an id, so it can be followed from step to step.
fn with_ids(fit: &mut Fit) {
    for id in fit.modules.iter_mut().map(|module| &mut module.id).chain(fit.drones.iter_mut().map(|drones| &mut drones.id)) {
        id.get_or_insert_with(model::new_id);
    }
}

fn apply(fit: &mut Fit, op: Op) -> Result<(), String> {
    let missing = |item: u64| tf!("{} is not in the fit", "配置里没有 {}", catalog::name(item));
    let load = |module: &mut exfa_format::FitModule, charge: Option<u64>| -> Result<(), String> {
        match charge {
            Some(charge) if !catalog::charges(module.type_id).contains(&charge) => Err(tf!("{} does not take {}", "{} 装不了 {}", catalog::name(module.type_id), catalog::name(charge))),
            charge => { module.charge_type_id = charge.map_or(Presence::Null, Presence::Value); Ok(()) }
        }
    };
    match op {
        Op::Swap { out, into, count } => {
            if catalog::kind(out) != catalog::kind(into) {
                return Err(tf!("{} cannot take the place of {}", "{} 不能换到 {} 的位置上", catalog::name(into), catalog::name(out)));
            }
            let most = count.unwrap_or(u64::MAX) as usize;
            let mut done = 0;
            if catalog::kind(out) == Kind::Module {
                if catalog::slot(out) != catalog::slot(into) {
                    return Err(tf!("{} goes into a different slot than {}", "{} 和 {} 不是同一种槽位", catalog::name(into), catalog::name(out)));
                }
                let charges = catalog::charges(into);
                for module in fit.modules.iter_mut().filter(|module| module.type_id == out).take(most) {
                    module.type_id = into;
                    if module.state != Some(ModState::Offline) {
                        module.state = Some(catalog::default_state(into));
                    }
                    if !module.charge_type_id.as_ref().is_some_and(|charge| charges.contains(charge)) {
                        module.charge_type_id = Presence::Null;
                    }
                    module.mutation = Presence::Missing;
                    done += 1;
                }
            }
            for drones in fit.drones.iter_mut().filter(|drones| drones.type_id == out) {
                drones.type_id = into;
                drones.mutation = Presence::Missing;
                done += 1;
            }
            for fighter in fit.fighters.iter_mut().filter(|fighter| fighter.type_id == out).take(most) {
                fighter.type_id = into;
                done += 1;
            }
            for cargo in fit.cargo.iter_mut().filter(|cargo| cargo.type_id == out && matches!(catalog::kind(out), Kind::Charge | Kind::Other)) {
                cargo.type_id = into;
                done += 1;
            }
            for implant in fit.implants.iter_mut().filter(|implant| **implant == out) {
                *implant = into;
                done += 1;
            }
            for booster in fit.boosters.iter_mut().filter(|booster| booster["type_id"] == out) {
                *booster = json!({ "type_id": into });
                done += 1;
            }
            if done == 0 { Err(missing(out)) } else { Ok(()) }
        }
        Op::Add { item, count, charge, state } => {
            for _ in 0..count.unwrap_or(1).min(1000) {
                if !model::add_item(fit, item) {
                    return Err(tf!("{} cannot be fitted", "{} 装不上去", catalog::name(item)));
                }
                if let Some(module) = fit.modules.last_mut().filter(|module| module.type_id == item) {
                    if charge.is_some() {
                        load(module, charge)?;
                    }
                    if let Some(state) = &state {
                        module.state = Some(state.clone());
                    }
                }
            }
            Ok(())
        }
        Op::Remove { item, count } => {
            let mut left = count.unwrap_or(u64::MAX);
            let before = left;
            let mut take = |own: u64| { let gone = own == item && left > 0; left -= u64::from(gone); gone };
            // The last ones go first, so the rows above stay where they are.
            for index in (0..fit.modules.len()).rev() {
                if take(fit.modules[index].type_id) { fit.modules.remove(index); }
            }
            for index in (0..fit.fighters.len()).rev() {
                if take(fit.fighters[index].type_id) { fit.fighters.remove(index); }
            }
            fit.implants.retain(|own| !take(*own));
            fit.boosters.retain(|own| !take(own["type_id"].as_u64().unwrap_or(0)));
            let mut fewer = |own: u64, quantity: &mut u64| if own == item {
                let gone = left.min(*quantity);
                *quantity -= gone;
                left -= gone;
            };
            for drones in &mut fit.drones {
                fewer(drones.type_id, &mut drones.quantity);
                drones.active = drones.active.min(drones.quantity);
            }
            fit.cargo.iter_mut().for_each(|cargo| fewer(cargo.type_id, &mut cargo.quantity));
            fit.drones.retain(|drones| drones.quantity > 0);
            fit.cargo.retain(|cargo| cargo.quantity > 0);
            if left == before { Err(missing(item)) } else { Ok(()) }
        }
        Op::Load { item, charge } => {
            let mut done = false;
            for module in fit.modules.iter_mut().filter(|module| module.type_id == item) {
                load(module, charge)?;
                done = true;
            }
            if done { Ok(()) } else { Err(missing(item)) }
        }
        Op::State { item, state, count } => {
            if !catalog::states(item).contains(&state) {
                return Err(tf!("{} cannot be {}", "{} 没有“{}”这个状态", catalog::name(item), diff::state_name(&state).to_lowercase()));
            }
            let mut done = false;
            for module in fit.modules.iter_mut().filter(|module| module.type_id == item && module.state.as_ref() != Some(&state)).take(count.unwrap_or(u64::MAX) as usize) {
                module.state = Some(state.clone());
                done = true;
            }
            if done || fit.modules.iter().any(|module| module.type_id == item) { Ok(()) } else { Err(missing(item)) }
        }
        Op::Quantity { item, count, active } => {
            let count = count.max(1);
            if let Some(drones) = fit.drones.iter_mut().find(|drones| drones.type_id == item) {
                drones.quantity = count;
                drones.active = active.unwrap_or(drones.active).min(count);
            } else if let Some(fighter) = fit.fighters.iter_mut().find(|fighter| fighter.type_id == item) {
                fighter.quantity = count;
            } else if let Some(cargo) = fit.cargo.iter_mut().find(|cargo| cargo.type_id == item) {
                cargo.quantity = count;
            } else {
                return Err(missing(item));
            }
            Ok(())
        }
        Op::Mode { item } => {
            if !catalog::modes(fit.ship.type_id).contains(&item) {
                return Err(tf!("{} has no mode {}", "{} 没有 {} 这个模式", catalog::name(fit.ship.type_id), catalog::name(item)));
            }
            fit.ship.mode_type_id = Presence::Value(item);
            Ok(())
        }
        Op::Fit { eft } => {
            *fit = model::import_text(&eft)?.remove(0).fit;
            Ok(())
        }
    }
}

pub struct Choice {
    pub key: String,
    pub name: String,
    pub text: String,
    /// What it starts from.
    start: Fit,
}

pub struct Step {
    pub option: String,
    pub text: String,
    pub before: Fit,
    pub after: Fit,
    pub changes: Vec<Change>,
    pub problems: Vec<String>,
    /// Rows of the fit it works on: ids of modules and drones, in `before` or `after`.
    pub touched: Vec<String>,
}

pub struct Session {
    pub call: String,
    pub id: String,
    pub agent: String,
    pub goal: String,
    /// The variant it works on; None is the main.
    pub variant: Option<String>,
    /// The fit as it was when the agent began, with that variant in the place of the main. It is not in the library when the agent starts from a bare hull.
    pub base: FitDocument,
    pub options: Vec<Choice>,
    pub steps: Vec<Step>,
    pub ask: Option<Ask>,
}

/// Reads what the agent wrote. `known` is the session on screen: the same one goes on from the same fit, whatever happened to it since.
pub fn read(text: &str, library: &Library, known: Option<&Session>) -> Result<Session, String> {
    let document: Document = serde_json::from_str(text).map_err(|error| tf!("The steps cannot be read: {error}", "步骤读不了：{error}"))?;
    if document.format != "exfa/copilot@1" {
        return Err(tf!("Unknown kind of document: {}", "不认识这种内容：{}", document.format));
    }
    let mut base = match (known.filter(|known| known.id == document.session), &document.fit, document.ship) {
        (Some(known), ..) => known.base.clone(),
        (None, Some(id), _) if !library.fits.contains_key(id) => return Err(tf!("the library has no fit with id {id}", "库里没有编号是 {id} 的配置")),
        (None, Some(id), _) => levels::loadout(library, &Key { fit: id.clone(), variant: document.variant.clone() })
            .ok_or_else(|| tf!("this fit has no variant with id {}", "这个配置没有编号是 {} 的变体", document.variant.as_deref().unwrap_or_default()))?.into_owned(),
        (None, None, Some(ship)) if catalog::kind(ship) == Kind::Ship => model::new_fit(ship, &catalog::name(ship)),
        _ => return Err(t("it names neither a fit nor a ship", "没有写是哪个配置或者哪艘船").to_owned()),
    };
    let variant = match known.filter(|known| known.id == document.session) { Some(known) => known.variant.clone(), None => document.variant.clone() };
    with_ids(&mut base.fit);
    let mut session = Session {
        call: document.id, id: document.session, agent: document.agent.unwrap_or_else(|| "Claude".to_owned()), goal: document.goal,
        variant, base, options: Vec::new(), steps: Vec::new(), ask: document.ask,
    };
    // An option may start where an earlier one ends, so its steps are done first.
    let mut options = document.options;
    for step in &document.steps {
        if !options.iter().any(|option| option.key == step.option) {
            options.push(RawOption { key: step.option.clone(), ..Default::default() });
        }
    }
    let mut ends: Vec<(String, Fit)> = Vec::new();
    let mut steps: Vec<(usize, Step)> = Vec::new();
    for (place, option) in options.into_iter().enumerate() {
        let start = option.from.as_ref().and_then(|from| ends.iter().find(|(key, _)| key == from)).map_or_else(|| session.base.fit.clone(), |(_, fit)| fit.clone());
        let mut now = start.clone();
        for (index, raw) in document.steps.iter().enumerate().filter(|(_, step)| step.option == option.key) {
            let before = now.clone();
            let mut problems = Vec::new();
            for change in &raw.changes {
                let mut next = now.clone();
                let result = serde_json::from_value::<Op>(change.clone()).map_err(|error| tf!("unknown change: {error}", "不认识这个改动：{error}")).and_then(|op| apply(&mut next, op));
                match result {
                    Ok(()) => { with_ids(&mut next); now = next; }
                    Err(problem) => problems.push(problem),
                }
            }
            steps.push((index, Step { option: option.key.clone(), text: raw.text.clone(), changes: diff::changes(&before, &now), touched: touched(&before, &now), before, after: now.clone(), problems }));
        }
        ends.push((option.key.clone(), now));
        let name = if option.name.is_empty() { tf!("Option {}", "方案 {}", if option.key.is_empty() { (place + 1).to_string() } else { option.key.clone() }) } else { option.name };
        session.options.push(Choice { key: option.key, name, text: option.text, start });
    }
    steps.sort_by_key(|(index, _)| *index);
    session.steps = steps.into_iter().map(|(_, step)| step).collect();
    Ok(session)
}

/// Rows that are new, gone or not what they were.
fn touched(before: &Fit, after: &Fit) -> Vec<String> {
    fn rows(fit: &Fit) -> Vec<(&str, Value)> {
        fit.modules.iter().filter_map(|module| Some((module.id.as_deref()?, json!([module.type_id, module.charge_type_id.as_ref(), module.state]))))
            .chain(fit.drones.iter().filter_map(|drones| Some((drones.id.as_deref()?, json!([drones.type_id, drones.quantity, drones.active]))))).collect()
    }
    let (old, new) = (rows(before), rows(after));
    let gone = old.iter().filter(|(id, _)| !new.iter().any(|(own, _)| own == id));
    let other = new.iter().filter(|(id, row)| !old.iter().any(|(own, before)| own == id && before == row));
    gone.chain(other).map(|(id, _)| (*id).to_owned()).collect()
}

impl Session {
    /// Where its work goes.
    pub fn key(&self) -> Key {
        Key { fit: self.base.id.clone(), variant: self.variant.clone() }
    }
    /// The fit of an option when the first `played` steps are done.
    pub fn fit(&self, option: &str, played: usize) -> &Fit {
        self.steps.iter().take(played).rev().find(|step| step.option == option).map(|step| &step.after)
            .or_else(|| self.options.iter().find(|own| own.key == option && option != ORIGINAL).map(|own| &own.start)).unwrap_or(&self.base.fit)
    }
    pub fn name(&self, option: &str) -> String {
        self.options.iter().find(|own| own.key == option).map_or_else(|| t("Original", "原来的").to_owned(), |own| own.name.clone())
    }
    /// The base document with another fit in it, to calculate or keep.
    pub fn document(&self, fit: &Fit) -> FitDocument {
        FitDocument { fit: fit.clone(), ..self.base.clone() }
    }

    /// Requests for the original and for every step, in this order.
    pub fn requests(&self, library: &Library) -> Vec<Result<String, String>> {
        let mut library = library.clone();
        std::iter::once(&self.base.fit).chain(self.steps.iter().map(|step| &step.after)).map(|fit| {
            library.fits.insert(self.base.id.clone(), self.document(fit));
            stats::request(&library, &self.base.id)
        }).collect()
    }
}

/// What the engine says about the original and after every step.
pub type Results = Vec<Result<Value, String>>;

impl Session {
    pub fn result<'a>(&self, results: &'a Results, option: &str, played: usize) -> Option<&'a Result<Value, String>> {
        match self.steps.iter().take(played).rposition(|step| step.option == option) {
            Some(step) => results.get(step + 1),
            None => {
                // An option without steps yet is where it starts.
                let start = self.options.iter().find(|own| own.key == option && option != ORIGINAL).map_or(&self.base.fit, |own| &own.start);
                let step = self.steps.iter().position(|step| step.after == *start);
                results.get(step.map_or(0, |step| step + 1))
            }
        }
    }

    /// The answer for the agent: numbers and problems of every option, and of each step what did not work.
    pub fn answer(&self, results: &Results) -> Value {
        let numbers = |result: Option<&Result<Value, String>>| match result {
            Some(Ok(stats)) => {
                let numbers: Map<String, Value> = compare::METRICS.iter().filter_map(|metric| {
                    let value = metric.value(stats, None)?;
                    Some((metric.key.to_owned(), json!((value * 100.0).round() / 100.0)))
                }).collect();
                json!({ "numbers": numbers, "problems": stats::problems(stats) })
            }
            Some(Err(problem)) => json!({ "problems": [problem] }),
            None => json!({}),
        };
        let all = self.steps.len();
        let options: Vec<_> = self.options.iter().map(|option| {
            let mut answer = numbers(self.result(results, &option.key, all));
            answer["key"] = json!(option.key);
            answer["name"] = json!(option.name);
            answer["changes"] = json!(diff::changes(&self.base.fit, self.fit(&option.key, all)).iter().map(Change::text).collect::<Vec<_>>());
            answer
        }).collect();
        let failed: Vec<_> = self.steps.iter().enumerate().filter(|(_, step)| !step.problems.is_empty()).map(|(index, step)| json!({ "step": index + 1, "problems": step.problems })).collect();
        json!({ "session": self.id, "call": self.call, "original": numbers(results.first()), "options": options, "failed": failed })
    }
}

/// How a row of the draft differs from the original.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Mark {
    pub new: bool,
    /// The item that was here before.
    pub was: Option<u64>,
    pub charge: bool,
    pub other: bool,
}

pub struct Marks {
    base: Fit,
    /// The rows the agent works on right now.
    pub acting: HashSet<String>,
}
impl Marks {
    pub fn new(base: &Fit, acting: &[String]) -> Self {
        Self { base: base.clone(), acting: acting.iter().cloned().collect() }
    }
    pub fn module(&self, module: &exfa_format::FitModule) -> Mark {
        match self.base.modules.iter().find(|own| own.id == module.id) {
            None => Mark { new: true, ..Mark::default() },
            Some(own) => Mark {
                new: false, was: (own.type_id != module.type_id).then_some(own.type_id), charge: own.charge_type_id != module.charge_type_id, other: own.state != module.state,
            },
        }
    }
    pub fn drones(&self, drones: &exfa_format::FitDrone) -> Mark {
        match self.base.drones.iter().find(|own| own.id == drones.id) {
            None => Mark { new: true, ..Mark::default() },
            Some(own) => Mark { new: false, was: (own.type_id != drones.type_id).then_some(own.type_id), charge: false, other: (own.quantity, own.active) != (drones.quantity, drones.active) },
        }
    }
    /// Modules of the original that the draft does not have, by slot.
    pub fn gone(&self, fit: &Fit, slot: &exfa_format::Slot) -> Vec<&exfa_format::FitModule> {
        self.base.modules.iter().filter(|own| model::slot_of(own).as_ref() == Some(slot) && !fit.modules.iter().any(|module| module.id == own.id)).collect()
    }
    pub fn gone_drones(&self, fit: &Fit) -> Vec<&exfa_format::FitDrone> {
        self.base.drones.iter().filter(|own| !fit.drones.iter().any(|drones| drones.id == own.id)).collect()
    }
    pub fn is_acting(&self, id: Option<&String>) -> bool {
        id.is_some_and(|id| self.acting.contains(id))
    }
}
