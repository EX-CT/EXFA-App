//! One calculation, and its result as text for the screen.
use crate::{lang::{self, t, Lang}, levels::Key, tf};
use exfa_format::{resolve_with_options, Library, ResolveOptions};
use serde_json::Value;

/// The engine request for a fit of the library, as its main has it.
pub fn request(library: &Library, fit: &str) -> Result<String, String> {
    request_of(library, &Key::main(fit))
}

/// The same for the main or a variant. Fast; the calculation itself can then run in the background.
pub fn request_of(library: &Library, key: &Key) -> Result<String, String> {
    let options = ResolveOptions { variant: key.variant.clone(), ..Default::default() };
    let mut request = resolve_with_options(library, &key.fit, options).map_err(|error| error.message)?;
    request["options"]["price"] = Value::Bool(true);
    Ok(request.to_string())
}

pub fn run(request: &str) -> Result<Value, String> {
    let result: Value = serde_json::from_str(&exfa_core::calc_json(request)).map_err(|error| error.to_string())?;
    match result.pointer("/error/message").and_then(Value::as_str) {
        Some(message) => Err(message.to_owned()),
        None => Ok(result),
    }
}

pub fn number(stats: &Value, path: &str) -> f64 {
    stats.pointer(path).and_then(Value::as_f64).unwrap_or(0.0)
}

/// 1234567.8 -> "1,234,568"; small numbers keep the given decimals.
pub fn text(value: f64, decimals: usize) -> String {
    let value = if value == 0.0 { 0.0 } else { value };
    let decimals = if value.abs() >= 1000.0 { 0 } else { decimals };
    let plain = format!("{value:.decimals$}");
    let (sign, rest) = plain.strip_prefix('-').map_or(("", plain.as_str()), |rest| ("−", rest));
    let (whole, fraction) = rest.split_once('.').map_or((rest, ""), |(whole, fraction)| (whole, fraction));
    let mut grouped = String::new();
    for (index, digit) in whole.chars().enumerate() {
        if index > 0 && (whole.len() - index) % 3 == 0 {
            grouped.push(',');
        }
        grouped.push(digit);
    }
    if fraction.is_empty() { format!("{sign}{grouped}") } else { format!("{sign}{grouped}.{fraction}") }
}

/// Money the way players say it: 123M, in Chinese 1.23 亿.
pub fn isk(value: f64) -> String {
    if lang::now() == Lang::English {
        return match value.abs() {
            size if size >= 1e9 => format!("{}B", text(value / 1e9, 2)),
            size if size >= 1e6 => format!("{}M", text(value / 1e6, if size >= 1e8 { 0 } else { 1 })),
            size if size >= 1e4 => format!("{}K", text(value / 1e3, 0)),
            _ => text(value, 0),
        };
    }
    match value.abs() {
        size if size >= 1e8 => format!("{} 亿", text(value / 1e8, 2)),
        size if size >= 1e4 => format!("{} 万", text(value / 1e4, if size >= 1e6 { 0 } else { 1 })),
        _ => text(value, 0),
    }
}

/// 75 -> "1 m 15 s"
pub fn duration(seconds: f64) -> String {
    let seconds = seconds.round();
    if seconds < 60.0 { tf!("{seconds:.0} s", "{seconds:.0} 秒") } else { tf!("{:.0} m {:02.0} s", "{:.0} 分 {:02.0} 秒", (seconds / 60.0).floor(), seconds % 60.0) }
}

/// Used and available amount of a resource, for the bars.
pub fn resource(stats: &Value, name: &str) -> (f64, f64) {
    let n = |end: &str| number(stats, &format!("/resources/{name}/{end}"));
    (n("used"), n("total"))
}

/// What the engine finds wrong with the fit.
pub fn problems(stats: &Value) -> Vec<String> {
    stats["violations"].as_array().into_iter().flatten().map(|problem| {
        let code = problem["code"].as_str().unwrap_or_default();
        let label = match code {
            "CPU_OVERLOAD" => t("Not enough CPU", "CPU 超出"),
            "POWER_OVERLOAD" => t("Not enough powergrid", "能量栅格超出"),
            "CALIBRATION_OVERLOAD" => t("Not enough calibration", "校准值超出"),
            "DRONE_BANDWIDTH" => t("Not enough drone bandwidth", "无人机带宽超出"),
            "DRONE_BAY" => t("Drone bay too full", "无人机仓超出"),
            "FIGHTER_BAY" => t("Fighter bay too full", "舰载机仓超出"),
            "FIGHTER_TUBES" => t("Not enough fighter tubes", "舰载机发射管超出"),
            "CARGO_OVERLOAD" => t("Cargo hold too full", "货柜舱超出"),
            "SLOTS_EXCEEDED" => t("Not enough slots", "槽位不够"),
            "TURRET_HARDPOINTS" => t("Not enough turret hardpoints", "炮台安装座不够"),
            "LAUNCHER_HARDPOINTS" => t("Not enough launcher hardpoints", "发射器安装座不够"),
            "RIG_SIZE" => t("Wrong rig size", "改装件尺寸不对"),
            "SHIP_RESTRICTION" => t("Not for this ship", "这艘船不能装"),
            "NOT_FITTABLE" => t("Cannot be fitted", "不是可装配的装备"),
            "MAX_TYPE_FITTED" | "MAX_GROUP_FITTED" => t("Too many of this kind fitted", "同类装备装得太多"),
            "MAX_GROUP_ONLINE" => t("Too many of this kind online", "同类装备上线太多"),
            "MAX_GROUP_ACTIVE" => t("Too many of this kind active", "同类装备启动太多"),
            "CHARGE_GROUP" | "CHARGE_SIZE" | "CHARGE_CAPACITY" => t("Wrong ammo", "弹药不匹配"),
            "MISSING_SKILL" => t("Skills missing", "技能不够"),
            _ => return problem["message"].as_str().unwrap_or(code).to_owned(),
        };
        tf!("{label}: {}", "{label}：{}", details(problem, stats).unwrap_or_else(|| problem["message"].as_str().unwrap_or_default().to_owned()))
    }).collect()
}

/// The facts of a problem without the engine's English: which module, or how much of how much.
fn details(problem: &Value, stats: &Value) -> Option<String> {
    let message = problem["message"].as_str()?;
    if let Some(index) = problem["module_index"].as_u64() {
        let item = stats["modules"].as_array()?.iter().find(|module| module["module_index"].as_u64() == Some(index))?["type_id"].as_u64()?;
        let most = message.rsplit_once(", max ").map(|(_, most)| tf!(", at most {most}", "，最多 {most}")).unwrap_or_default();
        return Some(crate::catalog::name(item) + &most);
    }
    let last = |side: &str| side.split_whitespace().filter_map(|word| word.parse::<f64>().ok()).next_back();
    let amount = |value: f64| text(value, usize::from(value.fract() != 0.0));
    let (used, total) = message.split_once(" > ")?;
    let slot = match message.split_whitespace().next()? { "High" => t("High ", "高槽 "), "Mid" => t("Mid ", "中槽 "), "Low" => t("Low ", "低槽 "), "Rig" => t("Rigs ", "改装件 "), "Subsystem" => t("Subsystems ", "子系统 "), _ => "" };
    Some(tf!("{slot}{} used, {} available", "{slot}用了 {}，只有 {}", amount(last(used)?), amount(last(total)?)))
}
