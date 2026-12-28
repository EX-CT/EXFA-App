//! Pages an agent shows to the user. The agent writes text and fits; every number comes from the engine in here, so a page
//! cannot claim what a fit does not do. The document is described in docs/show.md.
use crate::{catalog, compare::{self, Graph, Metric}, fleet::{self, FleetResult}, lang::t, model, stats, tf};
use exfa_format::{FitDocument, Group, GroupActor, GroupRelation, GroupRelationKind, GroupSide, Library, Presence};
use serde::Deserialize;
use serde_json::{json, Value};
use std::{collections::{BTreeMap, HashMap}, fs, path::{Path, PathBuf}, time::SystemTime};

/// In the library folder, where any program can write. Library rules leave directories with a dot alone.
pub fn file(library: &Path) -> PathBuf {
    library.join(".exfa").join("show.json")
}

/// When the page was written; None when there is none.
pub fn written(library: &Path) -> Option<SystemTime> {
    fs::metadata(file(library)).ok()?.modified().ok()
}

/// Tells the agent what became of its page.
pub fn answer(library: &Path, id: Option<&str>, problems: &[String]) {
    let target = file(library).with_file_name("shown.json");
    let part = target.with_extension("part");
    let text = json!({ "format": "exfa/shown@1", "id": id, "problems": problems }).to_string();
    if fs::write(&part, text).is_ok() {
        let _ = fs::rename(&part, target);
    }
}

#[derive(Deserialize)]
struct Document {
    format: String,
    id: Option<String>,
    #[serde(default)]
    title: String,
    #[serde(default)]
    text: String,
    #[serde(default)]
    fits: BTreeMap<String, Source>,
    #[serde(default)]
    blocks: Vec<Value>,
}

/// Where a fit of the page comes from: the library, or right here.
#[derive(Deserialize)]
struct Source {
    id: Option<String>,
    eft: Option<String>,
    document: Option<Value>,
    name: Option<String>,
}

#[derive(Deserialize)]
#[serde(tag = "type", rename_all = "lowercase")]
enum RawBlock {
    Text { text: String },
    Fit { fit: String, #[serde(default)] text: String },
    Compare { fits: Vec<String>, #[serde(default)] metrics: Vec<String>, best: Option<String>, #[serde(default)] text: String },
    Graph { graph: String, fits: Vec<String>, #[serde(default)] text: String },
    Fleet { group: Option<String>, #[serde(default)] ships: Vec<Ship>, #[serde(default)] relations: Vec<Relation>, #[serde(default)] text: String },
}

#[derive(Deserialize)]
struct Ship {
    id: Option<String>,
    fit: String,
    label: Option<String>,
    side: Option<GroupSide>,
    count: Option<f64>,
}

#[derive(Deserialize)]
struct Relation {
    kind: GroupRelationKind,
    source: String,
    targets: Vec<String>,
    /// Names or type ids of what is used; nothing means all that can be.
    #[serde(default)]
    items: Vec<Value>,
    amount: Option<f64>,
    distance_m: Option<f64>,
}

#[derive(Clone, Debug)]
pub enum Block {
    Text(String),
    /// Fits are ids in `Page::library`.
    Fit { fit: String, text: String },
    Compare { fits: Vec<String>, metrics: Vec<&'static str>, best: Option<String>, text: String },
    Graph { graph: Graph, fits: Vec<String>, text: String },
    Fleet { group: Box<Group>, text: String },
    /// A block that cannot be shown, and why.
    Problem(String),
}

pub struct Page {
    pub id: Option<String>,
    pub title: String,
    pub text: String,
    /// The user's library and the fits of the page.
    pub library: Library,
    pub blocks: Vec<Block>,
}

const DEFAULT_METRICS: &[&str] = &["dps", "volley", "weapon_range", "ehp", "tank", "cap_delta", "speed", "align", "sig", "price"];

struct Reader {
    library: Library,
    ids: HashMap<String, String>,
}

impl Reader {
    /// A key of the page's `fits`, an id of the library, or a name that only one fit has.
    fn fit(&self, reference: &str) -> Result<String, String> {
        if let Some(id) = self.ids.get(reference) {
            return Ok(id.clone());
        }
        if self.library.fits.contains_key(reference) {
            return Ok(reference.to_owned());
        }
        let named: Vec<_> = self.library.fits.values().filter(|fit| fit.name == reference).collect();
        match named.as_slice() {
            [fit] => Ok(fit.id.clone()),
            [] => Err(tf!("there is no fit called {reference}", "没有叫 {reference} 的配置")),
            _ => Err(tf!("{} fits are called {reference}, use an id", "有 {} 个配置都叫 {reference}，要用编号", named.len())),
        }
    }
    fn fits(&self, references: &[String]) -> Result<Vec<String>, String> {
        if references.is_empty() { Err(t("no fits are named", "没有写要用哪些配置").to_owned()) } else { references.iter().map(|reference| self.fit(reference)).collect() }
    }

    fn block(&self, raw: Value) -> Result<Block, String> {
        Ok(match serde_json::from_value(raw).map_err(|error| error.to_string())? {
            RawBlock::Text { text } => Block::Text(text),
            RawBlock::Fit { fit, text } => Block::Fit { fit: self.fit(&fit)?, text },
            RawBlock::Compare { fits, metrics, best, text } => {
                let metrics = if metrics.is_empty() { DEFAULT_METRICS.to_vec() } else {
                    metrics.iter().map(|key| compare::metric(key).map(|metric| metric.key).ok_or_else(|| {
                        tf!("there is no metric {key}; use one of: {}", "没有 {key} 这个指标，可以用：{}", compare::METRICS.iter().map(|metric| metric.key).collect::<Vec<_>>().join(t(", ", "、")))
                    })).collect::<Result<_, _>>()?
                };
                Block::Compare { fits: self.fits(&fits)?, metrics, best: best.map(|best| self.fit(&best)).transpose()?, text }
            }
            RawBlock::Graph { graph, fits, text } => {
                let graph = Graph::ALL.into_iter().find(|own| own.key() == graph)
                    .ok_or_else(|| tf!("there is no graph {graph}; use one of: {}", "没有 {graph} 这种图，可以用：{}", Graph::ALL.map(Graph::key).join(t(", ", "、"))))?;
                Block::Graph { graph, fits: self.fits(&fits)?, text }
            }
            RawBlock::Fleet { group: Some(group), text, .. } => Block::Fleet { group: Box::new(self.library.groups.get(&group).cloned().ok_or_else(|| tf!("there is no fleet with id {group}", "没有编号是 {group} 的舰队"))?), text },
            RawBlock::Fleet { ships, relations, text, .. } => Block::Fleet { group: Box::new(self.group(ships, relations)?), text },
        })
    }

    fn group(&self, ships: Vec<Ship>, relations: Vec<Relation>) -> Result<Group, String> {
        let mut group = exfa_format::new_group(None, None);
        for ship in ships {
            let fit_id = self.fit(&ship.fit)?;
            let label = ship.label.unwrap_or_else(|| self.library.fits[&fit_id].name.clone());
            group.actors.push(GroupActor { id: ship.id.unwrap_or(ship.fit), fit_id, label: Some(label), side: ship.side, count: Some(ship.count.unwrap_or(1.0)), ..Default::default() });
        }
        for relation in relations {
            for ship in relation.targets.iter().chain([&relation.source]) {
                if !group.actors.iter().any(|actor| actor.id == *ship) {
                    return Err(tf!("{ship} is not in the fleet", "关系里的 {ship} 不在舰队里"));
                }
            }
            let source = group.actors.iter().find(|actor| actor.id == relation.source).map(|actor| &self.library.fits[&actor.fit_id]);
            let own: Vec<(String, u64)> = source.map(fleet::items).unwrap_or_default();
            let mut source_item_ids = Vec::new();
            for item in &relation.items {
                let wanted = item.as_str().map(str::to_lowercase);
                let found: Vec<_> = own.iter().filter(|(_, kind)| item.as_u64() == Some(*kind)
                    || wanted.as_ref().is_some_and(|name| catalog::name(*kind).to_lowercase() == *name || catalog::english_name(*kind).to_lowercase() == *name)).collect();
                if found.is_empty() {
                    return Err(tf!("{} has no {item}", "{} 上没有 {item}", relation.source));
                }
                source_item_ids.extend(found.into_iter().map(|(id, _)| id.clone()));
            }
            group.relations.push(GroupRelation {
                id: model::new_id(), kind: relation.kind, source: relation.source, targets: relation.targets, source_item_ids, amount: relation.amount,
                distance_m: relation.distance_m.map_or(Presence::Missing, Presence::Value), enabled: Some(true), ..Default::default()
            });
        }
        Ok(group)
    }
}

fn fit(source: Source, key: &str, library: &Library) -> Result<FitDocument, String> {
    let mut fit = match (source.id, source.eft, source.document) {
        (Some(id), None, None) => library.fits.get(&id).cloned().ok_or_else(|| tf!("the library has no fit with id {id}", "库里没有编号是 {id} 的配置"))?,
        (None, Some(eft), None) => model::import_text(&eft)?.remove(0),
        (None, None, Some(document)) => {
            let mut fit = exfa_format::migrate_fit_document(document, &model::new_id()).map_err(|error| error.message)?;
            // A changed version of a fit in the library is a fit of its own.
            if library.fits.get(&fit.id).is_some_and(|own| *own != fit) {
                fit.id = model::new_id();
            }
            fit
        }
        _ => return Err(tf!("{key}: give one of id, eft and document", "{key}：要写 id、eft、document 里的一个")),
    };
    if let Some(name) = source.name {
        fit.name = name;
    }
    Ok(fit)
}

pub fn read(text: &str, library: &Library) -> Result<Page, String> {
    let document: Document = serde_json::from_str(text).map_err(|error| tf!("The page cannot be read: {error}", "内容读不了：{error}"))?;
    if document.format != "exfa/show@1" {
        return Err(tf!("Unknown kind of page: {}", "不认识这种内容：{}", document.format));
    }
    let mut reader = Reader { library: library.clone(), ids: HashMap::new() };
    let mut blocks = Vec::new();
    for (key, source) in document.fits {
        match fit(source, &key, library) {
            Ok(fit) => {
                reader.ids.insert(key, fit.id.clone());
                reader.library.fits.insert(fit.id.clone(), fit);
            }
            Err(problem) => blocks.push(Block::Problem(tf!("Fit {key}: {problem}", "配置 {key}：{problem}"))),
        }
    }
    for (index, raw) in document.blocks.into_iter().enumerate() {
        blocks.push(reader.block(raw).unwrap_or_else(|problem| Block::Problem(tf!("Block {}: {problem}", "第 {} 块：{problem}", index + 1))));
    }
    Ok(Page { id: document.id, title: document.title, text: document.text, library: reader.library, blocks })
}

/// What the engine says about the fits, graphs and fleets of a page. Fleets and graphs are by the number of their block.
#[derive(Default)]
pub struct Results {
    pub fits: HashMap<String, Result<Value, String>>,
    pub graphs: HashMap<usize, Vec<Option<Vec<(f64, f64)>>>>,
    pub fleets: HashMap<usize, Result<FleetResult, String>>,
}

impl Page {
    pub fn calculate(&self) -> Results {
        let mut results = Results::default();
        for (index, block) in self.blocks.iter().enumerate() {
            let fits: &[String] = match block {
                Block::Fit { fit, .. } => std::slice::from_ref(fit),
                Block::Compare { fits, .. } | Block::Graph { fits, .. } => fits,
                Block::Fleet { group, .. } => {
                    results.fleets.insert(index, fleet::prepare(&self.library, group).and_then(|prepared| prepared.run()));
                    &[]
                }
                Block::Text(_) | Block::Problem(_) => &[],
            };
            for fit in fits {
                results.fits.entry(fit.clone()).or_insert_with(|| stats::request(&self.library, fit).and_then(|request| stats::run(&request)));
            }
            if let Block::Graph { graph, .. } = block {
                results.graphs.insert(index, graph.lines(&fits.iter().map(|fit| stats::request(&self.library, fit)).collect::<Vec<_>>()));
            }
        }
        results
    }

    /// Everything on the page that did not work, for the agent.
    pub fn problems(&self, results: &Results) -> Vec<String> {
        let name = |id: &String| self.library.fits.get(id).map_or(id.clone(), |fit| fit.name.clone());
        let blocks = self.blocks.iter().filter_map(|block| if let Block::Problem(problem) = block { Some(problem.clone()) } else { None });
        let fits = results.fits.iter().flat_map(|(id, result)| match result {
            Ok(stats) => stats::problems(stats).into_iter().map(|problem| tf!("{}: {problem}", "{}：{problem}", name(id))).collect(),
            Err(problem) => vec![tf!("{} cannot be calculated: {problem}", "{} 算不了：{problem}", name(id))],
        });
        let fleets = results.fleets.values().flat_map(|result| match result {
            Ok(result) => result.notes.clone(),
            Err(problem) => vec![problem.clone()],
        });
        blocks.chain(fits).chain(fleets).collect()
    }
}

/// The best of some values, when they differ.
pub fn best(metric: &Metric, values: &[Option<f64>]) -> Option<usize> {
    let (index, top) = values.iter().enumerate().filter_map(|(index, value)| Some((index, (*value)?))).reduce(|top, next| if metric.beats(next.1, top.1) == Some(true) { next } else { top })?;
    values.iter().flatten().any(|value| metric.beats(top, *value) == Some(true)).then_some(index)
}
