//! Right side: what the engine says, in the order of the web app.
use super::*;
use gpui_kit::component::scroll::ScrollableElement;

fn layer_names() -> [(&'static str, &'static str); 3] {
    [("shield", t("Shield", "护盾")), ("armor", t("Armor", "装甲")), ("hull", t("Hull", "结构"))]
}
fn damage_names() -> [(&'static str, &'static str); 4] {
    [("em", t("EM", "电磁")), ("thermal", t("Therm", "热能")), ("kinetic", t("Kin", "动能")), ("explosive", t("Expl", "爆炸"))]
}

/// Short facts next to each other, as many as fit on a line.
fn facts(items: impl IntoIterator<Item = String>) -> Div {
    h_flex().w_full().flex_wrap().gap_x(px(10.)).children(items)
}

/// A line of a small table: the name takes what the numbers leave.
fn cells<T: Into<SharedString>>(name: impl IntoElement, width: f32, values: impl IntoIterator<Item = T>) -> Div {
    h_flex().w_full().gap(px(3.)).child(div().flex_1().min_w_0().truncate().child(name)).children(values.into_iter().map(|value| number_cell(width, value)))
}

/// HP, effective HP and resistances of the three layers. Used by both modes.
pub(super) fn layers(result: &Value) -> Div {
    let colors = colors::damage();
    v_flex().w_full().gap(px(2.))
        .child(h_flex().w_full().gap(px(3.)).text_color(colors::muted()).child(div().w(px(38.)).flex_none()).child(number_cell(46., t("HP", "血量"))).child(number_cell(50., t("EHP", "有效")))
            .children(damage_names().iter().zip(colors).map(|((_, name), color)| div().flex_1().text_center().text_color(color).child(*name))))
        .children(layer_names().map(|(layer, name)| h_flex().w_full().gap(px(3.)).child(div().w(px(38.)).flex_none().child(name))
            .child(number_cell(46., stats::text(stats::number(result, &format!("/defense/hp/{layer}")), 0)))
            .child(number_cell(50., stats::text(stats::number(result, &format!("/defense/ehp/{layer}")), 0)))
            .children(damage_names().iter().zip(colors).map(|((kind, _), color)| resist(1.0 - stats::number(result, &format!("/defense/resonance/{layer}/{kind}")), color)))))
}

pub(super) fn capacitor(result: &Value) -> String {
    let n = |path: &str| stats::number(result, path);
    if result.pointer("/capacitor/stable") == Some(&Value::Bool(true)) { tf!("Stable {}%", "稳定 {}%", stats::text(n("/capacitor/stable_percent"), 1)) }
    else { tf!("Lasts {}", "撑 {}", stats::duration(n("/capacitor/depletes_in_s"))) }
}

impl Main {
    pub(super) fn stats_view(&self, cx: &mut Context<Self>) -> impl IntoElement {
        if self.mode == Mode::Copilot && self.pilot.open().is_some() {
            let body = match self.pilot.result() {
                None => muted(t("Calculating…", "正在计算…")).p(px(6.)),
                Some(Err(problem)) => div().p(px(6.)).text_color(colors::bad()).child(tf!("Cannot be calculated: {problem}", "算不了：{problem}")),
                Some(Ok(result)) => v_flex().w_full().children(self.deltas_view()).child(self.numbers(result, cx)),
            };
            return div().id("stats").size_full().overflow_y_scrollbar().child(body);
        }
        let body = match (&self.fit, &self.fit_result) {
            (None, _) => muted(t("Open a fit to see all its numbers here", "打开一个配置，这里是它的全部数值")).p(px(6.)),
            (_, None) => muted(t("Calculating…", "正在计算…")).p(px(6.)),
            (_, Some(Err(problem))) => div().p(px(6.)).text_color(colors::bad()).child(tf!("Cannot be calculated: {problem}", "算不了：{problem}")),
            (_, Some(Ok(result))) => self.numbers(result, cx),
        };
        div().id("stats").size_full().overflow_y_scrollbar().child(body)
    }

    fn numbers(&self, result: &Value, cx: &mut Context<Self>) -> Div {
        let n = |path: &str| stats::number(result, path);
        let v = |path: &str, digits: usize| stats::text(n(path), digits);
        let problems = stats::problems(result);
        let used = |name: &str| stats::resource(result, name);
        let bars = [("CPU", "cpu"), (t("Powergrid", "能量栅格"), "power"), (t("Calibration", "校准值"), "calibration"), (t("Drone bandwidth", "无人机带宽"), "drone_bandwidth"), (t("Drone bay m³", "无人机仓 m³"), "drone_bay"), (t("Fighter bay m³", "舰载机仓 m³"), "fighter_bay"), (t("Cargo m³", "货柜舱 m³"), "cargo")];
        let resources = section(t("Resources", "资源"), None)
            .children(bars.into_iter().map(|(title, name)| (title, used(name))).filter(|(_, (used, total))| *used > 0.0 || *total > 0.0).map(|(title, (used, total))| bar(title, used, total)))
            .child(facts([(t("Turrets", "炮台"), "hardpoints/turret"), (t("Launchers", "发射器"), "hardpoints/launcher"), (t("Fighter tubes", "舰载机管"), "fighter_tubes/total")].into_iter().map(|(title, name)| (title, used(name)))
                .filter(|(_, (_, total))| *total > 0.0).map(|(title, (used, total))| format!("{title} {used}/{total}"))));

        let weapons: Vec<_> = result.pointer("/offense/weapons").and_then(Value::as_array).cloned().unwrap_or_default();
        // The same weapon with the same charge takes one line.
        let mut kinds: Vec<(&Value, usize, f64)> = Vec::new();
        for weapon in &weapons {
            let dps = stats::number(weapon, "/dps/total");
            match kinds.iter_mut().find(|(own, ..)| ["type_id", "charge_type_id", "optimal_m", "range_m", "cycle_time_ms"].iter().all(|key| own[key] == weapon[key])) {
                Some((_, count, sum)) => { *count += 1; *sum += dps; }
                None => kinds.push((weapon, 1, dps)),
            }
        }
        let source = |title: &'static str, name: &str| (n(&format!("/offense/total/{name}_dps")) > 0.0)
            .then(|| cells(title, 62., [v(&format!("/offense/total/{name}_dps"), 1), v(&format!("/offense/total/{name}_volley"), 0)]));
        let target = result.pointer("/offense/vs_target_profile/dps").and_then(Value::as_f64).filter(|dps| (dps - n("/offense/total/dps/total")).abs() > 0.05);
        let offense = section(t("Offense", "输出"), Some(format!("{} DPS", v("/offense/total/dps/total", 1))))
            .child(cells("", 62., [t("DPS", "每秒"), t("Volley", "齐射")]).text_color(colors::muted())).children([source(t("Weapons", "武器"), "weapon"), source(t("Drones", "无人机"), "drone"), source(t("Fighters", "舰载机"), "fighter")].into_iter().flatten())
            .child(cells(t("Total", "合计"), 62., [v("/offense/total/dps/total", 1), v("/offense/total/volley/total", 0)]).font_weight(FontWeight::SEMIBOLD))
            .children(target.map(|dps| cells(t("On target", "对目标"), 62., [stats::text(dps, 1), v("/offense/vs_target_profile/volley", 0)])))
            .child(h_flex().w_full().flex_wrap().gap_x(px(10.)).children(damage_names().iter().zip(colors::damage()).map(|((kind, name), color)| div().text_color(color).child(format!("{name} {}", v(&format!("/offense/total/dps/{kind}"), 1))))))
            .children(kinds.into_iter().enumerate().map(|(index, (weapon, count, dps))| {
                let km = |key: &str| stats::text(weapon[key].as_f64().unwrap_or(0.0) / 1000.0, 1);
                let range = if weapon["kind"] == "missile" { km("range_m") } else { format!("{}+{}", km("optimal_m"), km("falloff_m")) };
                let name = weapon["type_id"].as_u64().map(catalog::name).unwrap_or_default();
                let charge = weapon["charge_type_id"].as_u64().map(|id| format!(" · {}", catalog::name(id))).unwrap_or_default();
                h_flex().w_full().gap(px(4.)).text_size(px(11.)).child(div().flex_1().min_w_0().child(line(("weapon", index), if count > 1 { format!("×{count} {name}{charge}") } else { format!("{name}{charge}") })))
                    .child(number_cell(40., stats::text(dps, 1)).text_color(colors::accent2())).child(number_cell(72., format!("{range} km")))
                    .child(number_cell(36., format!("{} s", stats::text(weapon["cycle_time_ms"].as_f64().unwrap_or(0.0) / 1000.0, 1))))
            }));

        let tanks = [("passive_shield", t("Shield regen", "护盾回充")), ("shield_repair", t("Shield boost", "护盾维修")), ("armor_repair", t("Armor repair", "装甲维修")), ("hull_repair", t("Hull repair", "结构维修"))].into_iter()
            .filter(|(key, _)| n(&format!("/defense/tank/raw/{key}")) > 0.0).map(|(key, title)| {
                cells(title, 52., ["raw", "effective", "sustained", "sustained_effective"].map(|column| v(&format!("/defense/tank/{column}/{key}"), 1)))
            }).collect::<Vec<_>>();
        let defense = section(t("Defense", "防御"), Some(tf!("{} EHP", "{} 有效血量", v("/defense/ehp/total", 0)))).child(layers(result))
            .when(!tanks.is_empty(), |view| view.child(cells(t("Tank per second", "每秒回血"), 52., [t("Raw", "面板"), t("Eff.", "有效"), t("Sust.", "持续"), t("Sust. eff.", "持续有效")]).text_color(colors::muted())).children(tanks));

        let capacitor = section(t("Capacitor", "电容"), Some(capacitor(result))).child(facts([format!("{} GJ", v("/capacitor/capacity", 0)), tf!("Recharge {} s", "回充 {} 秒", v("/capacitor/recharge_time_s", 1)),
            tf!("Peak +{}", "峰值 +{}", v("/capacitor/peak_recharge_gj_s", 1)), tf!("Use −{} GJ/s", "消耗 −{} GJ/s", v("/capacitor/use_gj_s", 1)), tf!("Net {} GJ/s", "净 {} GJ/s", v("/capacitor/delta_gj_s", 1))]
            .into_iter().chain((n("/capacitor/injected_gj_s") > 0.0).then(|| tf!("Injected +{}", "注入 +{}", v("/capacitor/injected_gj_s", 1))))));
        let navigation = section(t("Navigation", "航行"), Some(format!("{} m/s", v("/navigation/max_velocity", 0)))).child(facts([tf!("Align {} s", "起跳 {} 秒", v("/navigation/align_time_s", 2)),
            tf!("Sig {} m", "信号 {} m", v("/navigation/signature_radius", 0)), tf!("Mass {} t", "质量 {} t", stats::text(n("/navigation/mass") / 1000.0, 0)), tf!("Agility {}", "灵活 {}", v("/navigation/agility", 3)), tf!("Warp {} AU/s", "跃迁 {} AU/s", v("/navigation/warp_speed_au_s", 2))]
            .into_iter().chain((n("/navigation/warp_scramble_status") != 0.0).then(|| tf!("Warp core {}", "抗扰断 {}", v("/navigation/warp_scramble_status", 0))))));
        let sensor = match result.pointer("/targeting/sensor_type").and_then(Value::as_str) { Some("radar") => t("Radar", "雷达"), Some("ladar") => t("Ladar", "光达"), Some("magnetometric") => t("Magnetometric", "磁力"), Some("gravimetric") => t("Gravimetric", "引力"), _ => t("Sensor", "传感器") };
        let locks = [("sig_25m", "25m"), ("sig_40m", "40m"), ("sig_125m", "125m"), ("sig_400m", "400m")].map(|(key, size)| tf!("{size}: {} s", "{size}：{} 秒", v(&format!("/targeting/lock_time_s/{key}"), 1)));
        let targeting = section(t("Targeting", "锁定"), Some(format!("{} km", stats::text(n("/targeting/max_range_m") / 1000.0, 1)))).child(facts([tf!("{} targets", "{} 个目标", v("/targeting/max_targets", 0)),
            tf!("Resolution {} mm", "分辨率 {} mm", v("/targeting/scan_resolution", 0)), format!("{sensor} {}", v("/targeting/sensor_strength", 1))])).child(facts(locks).text_color(colors::muted()));
        let drones = section(t("Drones", "无人机"), None).child(facts([tf!("Out {}/{}", "放出 {}/{}", v("/drones/active", 0), v("/drones/max_active", 0)), tf!("Control {} km", "控制 {} km", stats::text(n("/drones/control_range_m") / 1000.0, 1))]));
        let outgoing: Vec<_> = [("shield_per_s", t("Shield", "护盾"), t("/s", "/秒")), ("armor_per_s", t("Armor", "装甲"), t("/s", "/秒")), ("hull_per_s", t("Hull", "结构"), t("/s", "/秒")), ("capacitor_per_s", t("Capacitor", "电容"), " GJ/s")].into_iter()
            .map(|(key, name, unit)| (n(&format!("/outgoing/current/{key}")), name, unit)).filter(|(value, ..)| *value > 0.0).map(|(value, name, unit)| format!("{name} {}{unit}", stats::text(value, 1))).collect();
        let mined = n("/mining/total_m3_s");
        let price = |name: &str| n(&format!("/price/sections/{name}/isk"));
        let parts = [(t("Ships", "舰船"), "ship"), (t("Modules", "装备"), "modules"), (t("Ammo", "弹药"), "charges"), (t("Drones", "无人机"), "drones"), (t("Fighters", "舰载机"), "fighters"), (t("Implants", "植入体"), "implants"), (t("Boosters", "增效剂"), "boosters"), (t("Cargo", "货舱"), "cargo")].into_iter()
            .map(|(title, name)| (title, price(name))).filter(|(_, isk)| *isk > 0.0).map(|(title, isk)| format!("{title} {}", stats::isk(isk))).collect::<Vec<_>>();
        let _ = cx;
        v_flex().w_full()
            .when(!problems.is_empty(), |view| view.child(section(tf!("Problems ({})", "问题 ({})", problems.len()), None).id("problems").text_color(colors::bad()).children(problems)))
            .child(resources).child(offense).child(defense).child(capacitor).child(navigation).child(targeting).child(drones)
            .when(!outgoing.is_empty(), |view| view.child(section(t("Repairs for others", "给别人的维修"), None).child(facts(outgoing))))
            .when(mined > 0.0, |view| view.child(section(t("Mining", "采矿"), Some(tf!("{} m³/s", "{} m³/秒", stats::text(mined, 2)))).child(facts([tf!("{} m³ per hour", "每小时 {} m³", stats::text(mined * 3600.0, 0))]))))
            .when(n("/price/total_isk") > 0.0, |view| view.child(section(t("Price (Jita)", "价格（吉他市场）"), Some(format!("{} ISK", stats::isk(n("/price/total_isk"))))).child(facts(parts))))
    }
}
