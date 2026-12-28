//! "What if": the fit with one thing changed, and the numbers that tell the versions apart.
use crate::{alternatives, catalog::{self, Role}, lang::t, model::{self, How, List, Picked}, stats, tf};
use exfa_format::{FitDocument, Library, ModState, Presence};
use serde_json::{json, Value};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Better {
    High,
    Low,
    Neither,
}

pub struct Metric {
    pub key: &'static str,
    /// English and Chinese, as is the unit.
    label: (&'static str, &'static str),
    unit: (&'static str, &'static str),
    pub digits: usize,
    pub better: Better,
    /// `module` limits weapon and module numbers to one row of the fit.
    get: fn(&Value, Option<usize>) -> Option<f64>,
}
impl Metric {
    pub fn label(&self) -> &'static str {
        t(self.label.0, self.label.1)
    }
    pub fn unit(&self) -> &'static str {
        t(self.unit.0, self.unit.1)
    }
    pub fn value(&self, stats: &Value, module: Option<usize>) -> Option<f64> {
        (self.get)(stats, module).filter(|value| value.is_finite())
    }
    pub fn text(&self, value: f64) -> String {
        if self.key == "price" { stats::isk(value) } else { stats::text(value, self.digits) }
    }
    /// Whether `value` is better than `other`; None when they are the same or neither is better.
    pub fn beats(&self, value: f64, other: f64) -> Option<bool> {
        // Differences below the shown digits are none.
        let same = (value - other).abs() < 0.5 / 10f64.powi(self.digits as i32);
        match self.better {
            _ if same => None,
            Better::High => Some(value > other),
            Better::Low => Some(value < other),
            Better::Neither => None,
        }
    }
}

fn at(stats: &Value, path: &str) -> Option<f64> {
    stats.pointer(path).and_then(Value::as_f64)
}
fn sum(stats: &Value, path: &str) -> Option<f64> {
    Some(stats.pointer(path)?.as_object()?.values().filter_map(Value::as_f64).sum())
}
fn left(stats: &Value, name: &str) -> Option<f64> {
    let (used, total) = stats::resource(stats, name);
    Some(total - used)
}
/// The largest value over the rows of a list, or over one module's rows.
fn most(stats: &Value, list: &str, module: Option<usize>, get: impl Fn(&Value) -> Option<f64>) -> Option<f64> {
    stats.pointer(list)?.as_array()?.iter().filter(|row| module.is_none_or(|index| row["module_index"] == index)).filter_map(get).reduce(f64::max)
}
pub fn weapon_range(weapon: &Value) -> Option<f64> {
    if weapon["kind"] == "missile" { weapon["range_m"].as_f64() } else { Some(weapon["optimal_m"].as_f64()? + weapon["falloff_m"].as_f64().unwrap_or(0.0)) }
}

macro_rules! metric {
    ($key:literal, $label:expr, $unit:expr, $digits:literal, $better:ident, $get:expr) => {
        Metric { key: $key, label: $label, unit: $unit, digits: $digits, better: Better::$better, get: $get }
    };
}
pub static METRICS: [Metric; 23] = [
    metric!("dps", ("DPS", "每秒伤害"), ("", ""), 1, High, |s, _| at(s, "/offense/total/dps/total")),
    metric!("weapon_dps", ("Weapon DPS", "武器伤害"), ("", ""), 1, High, |s, _| at(s, "/offense/total/weapon_dps")),
    metric!("drone_dps", ("Drone DPS", "无人机伤害"), ("", ""), 1, High, |s, _| at(s, "/offense/total/drone_dps")),
    metric!("volley", ("Volley", "一轮齐射"), ("", ""), 0, High, |s, _| at(s, "/offense/total/volley/total")),
    metric!("dps_vs_target", ("DPS on target", "对目标伤害"), ("", ""), 1, High, |s, _| at(s, "/offense/vs_target_profile/dps")),
    metric!("weapon_range", ("Range", "射程"), ("km", "km"), 1, High, |s, module| most(s, "/offense/weapons", module, |row| Some(weapon_range(row)? / 1000.0))),
    metric!("tracking", ("Tracking", "跟踪"), ("", ""), 1, High, |s, module| most(s, "/offense/weapons", module, |row| row["tracking"].as_f64())),
    metric!("module_range", ("Module range", "作用距离"), ("km", "km"), 1, High, |s, module| most(s, "/modules", module, |row| Some(row["range_m"].as_f64().or(row["optimal_m"].as_f64())? / 1000.0))),
    metric!("ehp", ("EHP", "有效血量"), ("", ""), 0, High, |s, _| at(s, "/defense/ehp/total")),
    metric!("tank", ("Tank", "回血（有效）"), ("/s", "/秒"), 1, High, |s, _| sum(s, "/defense/tank/effective")),
    metric!("tank_sustained", ("Sustained tank", "持续回血"), ("/s", "/秒"), 1, High, |s, _| sum(s, "/defense/tank/sustained_effective")),
    metric!("cap_delta", ("Cap change", "电容净变化"), ("GJ/s", "GJ/s"), 1, High, |s, _| at(s, "/capacitor/delta_gj_s")),
    metric!("cap_stable", ("Cap stable at", "电容稳定在"), ("%", "%"), 1, High, |s, _| Some(if s.pointer("/capacitor/stable")?.as_bool()? { at(s, "/capacitor/stable_percent")? } else { 0.0 })),
    metric!("cap_time", ("Cap lasts", "电容撑"), ("s", "秒"), 0, High, |s, _| at(s, "/capacitor/depletes_in_s")),
    metric!("speed", ("Speed", "速度"), ("m/s", "m/s"), 0, High, |s, _| at(s, "/navigation/max_velocity")),
    metric!("align", ("Align time", "起跳"), ("s", "秒"), 2, Low, |s, _| at(s, "/navigation/align_time_s")),
    metric!("sig", ("Signature", "信号半径"), ("m", "m"), 0, Low, |s, _| at(s, "/navigation/signature_radius")),
    metric!("lock_range", ("Lock range", "锁定距离"), ("km", "km"), 1, High, |s, _| Some(at(s, "/targeting/max_range_m")? / 1000.0)),
    metric!("scan_res", ("Scan resolution", "扫描分辨率"), ("mm", "mm"), 0, High, |s, _| at(s, "/targeting/scan_resolution")),
    metric!("cpu_left", ("CPU left", "剩余 CPU"), ("tf", "tf"), 1, High, |s, _| left(s, "cpu")),
    metric!("pg_left", ("Powergrid left", "剩余栅格"), ("MW", "MW"), 1, High, |s, _| left(s, "power")),
    metric!("price", ("Price", "价格"), ("ISK", "ISK"), 0, Low, |s, _| at(s, "/price/total_isk")),
    metric!("problems", ("Problems", "问题"), ("", ""), 0, Low, |s, _| Some(s["violations"].as_array()?.len() as f64)),
];

pub fn metric(key: &str) -> Option<&'static Metric> {
    METRICS.iter().find(|metric| metric.key == key)
}

/// The numbers worth a column when an item of this kind changes.
pub fn columns(role: Role) -> Vec<&'static Metric> {
    let own: &[&str] = match role {
        Role::Propulsion => &["speed", "align", "sig", "cap_delta"],
        Role::Weapon => &["dps", "volley", "weapon_range", "tracking"],
        Role::Tank => &["ehp", "tank", "speed", "sig"],
        Role::Ewar => &["module_range", "cap_delta", "speed"],
        Role::Capacitor => &["cap_delta", "cap_stable", "cap_time"],
        Role::General => &["dps", "ehp", "speed", "cap_delta"],
    };
    ["cpu_left", "pg_left"].iter().chain(own).chain(&["price"]).filter_map(|key| metric(key)).collect()
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Question {
    #[default]
    Variations,
    /// The alternatives that are written in the fit.
    Alternatives,
    Charges,
    Offline,
    Characters,
}

pub struct Scenario {
    pub name: String,
    /// The item to show in front of the name.
    pub item: u64,
    pub fit: FitDocument,
    /// The row to take weapon numbers from.
    pub module: Option<usize>,
    pub stats: Option<Result<Value, String>>,
}

const MOST: usize = 80;

/// The versions to compare. `preview` is an item of the market the user is looking at; it comes first.
pub fn scenarios(library: &Library, fit: &FitDocument, picked: Option<Picked>, preview: Option<u64>, how: How, question: Question) -> Vec<Scenario> {
    let row = picked.filter(|picked| picked.list == List::Module).map(|picked| picked.index);
    let mut out = Vec::new();
    if let Some(item) = preview {
        let mut changed = fit.clone();
        if let Ok(what) = model::place(&mut changed.fit, picked, item, how) {
            let module = row.or_else(|| changed.fit.modules.iter().rposition(|module| module.type_id == item));
            out.push(Scenario { name: tf!("Preview: {what}", "预览：{what}"), item, fit: changed, module, stats: None });
        }
    }
    let mut add = |name: String, item: u64, change: &dyn Fn(&mut FitDocument)| {
        let mut changed = fit.clone();
        change(&mut changed);
        out.push(Scenario { name, item, fit: changed, module: row, stats: None });
    };
    match (question, picked) {
        (Question::Variations, Some(picked)) => {
            let Some(own) = model::item_at(&fit.fit, picked) else { return out };
            for item in catalog::variations(own).into_iter().filter(|item| *item != own) {
                let unloads = row.and_then(|index| fit.fit.modules[index].charge_type_id.as_ref()).is_some_and(|charge| !catalog::charges(item).contains(charge));
                add(format!("{}{}", catalog::name(item), if unloads { t(" (needs other ammo)", "（要换弹药）") } else { "" }), item, &|fit| { let _ = model::place(&mut fit.fit, Some(picked), item, How::Replace); });
            }
        }
        (Question::Alternatives, _) => {
            // Of the chosen row, or of the whole fit.
            let own = picked.and_then(|picked| alternatives::of(fit, picked)).map(|own| own.id.clone());
            let now = exfa_format::current_picks(fit);
            for alternative in fit.alternatives.iter().filter(|alternative| own.as_ref().is_none_or(|own| alternative.id == *own)) {
                for (index, option) in alternative.options.iter().enumerate().filter(|(index, _)| now.get(&alternative.id) != Some(index)) {
                    add(alternatives::option_line(option), option.type_id, &|fit| alternatives::choose(fit, &[(alternative.id.clone(), index)].into()));
                }
            }
        }
        (Question::Charges, _) => {
            let Some(index) = row.filter(|index| *index < fit.fit.modules.len()) else { return out };
            let loaded = fit.fit.modules[index].charge_type_id.as_ref().copied();
            for charge in catalog::charges(fit.fit.modules[index].type_id).into_iter().filter(|charge| Some(*charge) != loaded) {
                add(catalog::name(charge), charge, &|fit| for index in model::together(&fit.fit, index) { fit.fit.modules[index].charge_type_id = Presence::Value(charge); });
            }
        }
        (Question::Offline, _) => for (index, module) in fit.fit.modules.iter().enumerate().filter(|(_, module)| module.state != Some(ModState::Offline)) {
            add(tf!("Without {}", "关掉 {}", catalog::name(module.type_id)), module.type_id, &|fit| fit.fit.modules[index].state = Some(ModState::Offline));
        },
        (Question::Characters, _) => for character in library.characters.values().filter(|character| character.id != fit.refs.character_id) {
            add(character.name.clone(), fit.fit.ship.type_id, &|fit| fit.refs.character_id = character.id.clone());
        },
        (Question::Variations, None) => {}
    }
    out.truncate(MOST);
    out
}

/// Turns the versions into engine requests; the calculation can then run in the background.
pub fn requests(library: &Library, scenarios: &[Scenario]) -> Vec<Result<String, String>> {
    let mut library = library.clone();
    scenarios.iter().map(|scenario| {
        let id = scenario.fit.id.clone();
        library.fits.insert(id.clone(), scenario.fit.clone());
        stats::request(&library, &id)
    }).collect()
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Graph {
    #[default]
    Damage,
    Capacitor,
    Speed,
    Lock,
}
impl Graph {
    pub const ALL: [Graph; 4] = [Graph::Damage, Graph::Capacitor, Graph::Speed, Graph::Lock];

    pub fn title(self) -> &'static str {
        match self {
            Graph::Damage => t("Damage over range", "伤害与距离"),
            Graph::Capacitor => t("Capacitor over time", "电容与时间"),
            Graph::Speed => t("Speed over time", "速度与时间"),
            Graph::Lock => t("Lock time by target size", "锁定时间与目标大小"),
        }
    }
    /// The word used in documents of an agent.
    pub fn key(self) -> &'static str {
        match self {
            Graph::Damage => "dps",
            Graph::Capacitor => "capacitor",
            Graph::Speed => "speed",
            Graph::Lock => "lock",
        }
    }
    pub fn units(self) -> (&'static str, &'static str) {
        match self {
            Graph::Damage => ("km", t("DPS", "每秒伤害")),
            Graph::Capacitor => (t("s", "秒"), "GJ"),
            Graph::Speed => (t("s", "秒"), "m/s"),
            Graph::Lock => ("m", t("s", "秒")),
        }
    }
    /// Engine graph, axis, series, start, end and what one step of the axis on screen is in the engine's unit.
    fn spec(self) -> (&'static str, &'static str, &'static str, f64, f64, f64) {
        match self {
            Graph::Damage => ("damage", "distance_m", "dps", 0.0, 0.0, 1000.0),
            Graph::Capacitor => ("capacitor", "time_s", "cap_gj", 0.0, 300.0, 1.0),
            Graph::Speed => ("mobility", "time_s", "speed_mps", 0.0, 30.0, 1.0),
            Graph::Lock => ("lock_time", "tgt_sig_m", "time_s", 20.0, 500.0, 1.0),
        }
    }

    /// One line per request (from `stats::request`): points in the units of `units`. Lines without a result are left out as None.
    pub fn lines(self, requests: &[Result<String, String>]) -> Vec<Option<Vec<(f64, f64)>>> {
        const STEPS: usize = 80;
        let (graph, axis, series, start, mut end, unit) = self.spec();
        let fits: Vec<Option<Value>> = requests.iter().map(|request| serde_json::from_str(request.as_ref().ok()?).ok()).collect();
        if self == Graph::Damage {
            // As far as the longest weapon reaches, and a little further.
            end = requests.iter().filter_map(|request| stats::run(request.as_ref().ok()?).ok())
                .filter_map(|stats| most(&stats, "/offense/weapons", None, |row| Some(weapon_range(row)? + row["falloff_m"].as_f64().unwrap_or(0.0)))).fold(20_000.0, f64::max) / unit * 1.1;
        }
        let xs: Vec<f64> = (0..=STEPS).map(|step| start + (end - start) * step as f64 / STEPS as f64).collect();
        fits.into_iter().map(|fit| {
            let answer = exfa_core::graphs::graph(&json!({
                "graph": graph, "fit": fit?, "x": { "axis": axis, "values": xs.iter().map(|x| x * unit).collect::<Vec<_>>() }, "y": [series],
            }));
            let points: Vec<_> = xs.iter().zip(answer.pointer(&format!("/series/{series}"))?.as_array()?).filter_map(|(x, y)| Some((*x, y.as_f64()?))).collect();
            (points.len() > 1).then_some(points)
        }).collect()
    }
}
