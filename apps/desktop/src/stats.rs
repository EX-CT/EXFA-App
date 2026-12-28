//! One calculation, and its result as text for the screen.
use exfa_format::{resolve, Library};
use serde_json::Value;

/// The engine request for a fit of the library. Fast; the calculation itself can then run in the background.
pub fn request(library: &Library, fit: &str) -> Result<String, String> {
    resolve(library, fit).map(|request| request.to_string()).map_err(|error| error.message)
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
    let (sign, rest) = plain.strip_prefix('-').map_or(("", plain.as_str()), |rest| ("-", rest));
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

pub struct Section {
    pub title: &'static str,
    pub rows: Vec<(&'static str, String)>,
}

pub fn sections(stats: &Value) -> Vec<Section> {
    let n = |path: &str| number(stats, path);
    let t = |path: &str, decimals: usize| text(n(path), decimals);
    let resists = |layer: &str| {
        let values = ["em", "thermal", "kinetic", "explosive"].map(|kind| format!("{:.0}%", (1.0 - n(&format!("/defense/resonance/{layer}/{kind}"))) * 100.0));
        values.join(" / ")
    };
    let tank: f64 = ["armor_repair", "hull_repair", "passive_shield", "shield_repair"].iter()
        .map(|kind| n(&format!("/defense/tank/sustained_effective/{kind}"))).sum();
    let capacitor = if stats.pointer("/capacitor/stable") == Some(&Value::Bool(true)) {
        format!("稳定，{}%", t("/capacitor/stable_percent", 1))
    } else {
        let seconds = n("/capacitor/depletes_in_s");
        format!("撑 {} 分 {:02} 秒", (seconds / 60.0).floor(), (seconds % 60.0).floor())
    };
    vec![
        Section { title: "火力", rows: vec![
            ("每秒伤害", t("/offense/total/dps/total", 1)),
            ("一轮齐射", t("/offense/total/volley/total", 0)),
            ("武器", t("/offense/total/weapon_dps", 1)),
            ("无人机", t("/offense/total/drone_dps", 1)),
        ] },
        Section { title: "防御", rows: vec![
            ("有效血量", t("/defense/ehp/total", 0)),
            ("护盾 / 装甲 / 结构", format!("{} / {} / {}", t("/defense/hp/shield", 0), t("/defense/hp/armor", 0), t("/defense/hp/hull", 0))),
            ("护盾抗性", resists("shield")),
            ("装甲抗性", resists("armor")),
            ("结构抗性", resists("hull")),
            ("持续回血（有效）", format!("{}/秒", text(tank, 1))),
        ] },
        Section { title: "电容", rows: vec![
            ("容量", t("/capacitor/capacity", 0)),
            ("状态", capacitor),
            ("每秒净变化", t("/capacitor/delta_gj_s", 1)),
        ] },
        Section { title: "机动", rows: vec![
            ("最高速度", format!("{} 米/秒", t("/navigation/max_velocity", 0))),
            ("起跳时间", format!("{} 秒", t("/navigation/align_time_s", 2))),
            ("信号半径", format!("{} 米", t("/navigation/signature_radius", 0))),
            ("跃迁速度", format!("{} 天文单位/秒", t("/navigation/warp_speed_au_s", 2))),
        ] },
        Section { title: "锁定", rows: vec![
            ("最远距离", format!("{} 公里", text(n("/targeting/max_range_m") / 1000.0, 1))),
            ("目标数量", t("/targeting/max_targets", 0)),
            ("扫描分辨率", t("/targeting/scan_resolution", 0)),
        ] },
    ]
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
            "CPU_OVERLOAD" => "CPU 超出",
            "POWER_OVERLOAD" => "能量栅格超出",
            "CALIBRATION_OVERLOAD" => "校准值超出",
            "DRONE_BANDWIDTH" => "无人机带宽超出",
            "DRONE_BAY" => "无人机仓超出",
            "FIGHTER_BAY" => "舰载机仓超出",
            "FIGHTER_TUBES" => "舰载机发射管超出",
            "CARGO_OVERLOAD" => "货柜舱超出",
            "SLOTS_EXCEEDED" => "槽位不够",
            "TURRET_HARDPOINTS" => "炮台安装座不够",
            "LAUNCHER_HARDPOINTS" => "发射器安装座不够",
            "RIG_SIZE" => "改装件尺寸不对",
            "SHIP_RESTRICTION" => "这艘船不能装",
            "NOT_FITTABLE" => "不是可装配的装备",
            "MAX_TYPE_FITTED" | "MAX_GROUP_FITTED" => "同类装备装得太多",
            "MAX_GROUP_ONLINE" => "同类装备上线太多",
            "MAX_GROUP_ACTIVE" => "同类装备启动太多",
            "CHARGE_GROUP" | "CHARGE_SIZE" | "CHARGE_CAPACITY" => "弹药不匹配",
            "MISSING_SKILL" => "技能不够",
            _ => return problem["message"].as_str().unwrap_or(code).to_owned(),
        };
        format!("{label}：{}", problem["message"].as_str().unwrap_or_default())
    }).collect()
}
