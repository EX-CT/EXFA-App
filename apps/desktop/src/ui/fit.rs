//! Middle: the fit itself, one line per module with everything the engine says about it.
use super::*;
use crate::{copilot::{Mark, Marks}, diff::state_name, model::List};
use exfa_format::{Fit, FitDocument, FitModule, ModState, PackageRootKind, Presence, Slot};
use gpui_kit::component::{input::Input, menu::{ContextMenuExt, DropdownMenu}, scroll::ScrollableElement};

pub(super) fn racks() -> [(Slot, &'static str, &'static str); 6] {
    [(Slot::High, t("High slots", "高槽"), "high"), (Slot::Mid, t("Mid slots", "中槽"), "mid"), (Slot::Low, t("Low slots", "低槽"), "low"), (Slot::Rig, t("Rigs", "改装件"), "rig"),
        (Slot::Subsystem, t("Subsystems", "子系统"), "subsystem"), (Slot::Service, t("Service slots", "服务槽"), "service")]
}
/// Title and width of the number columns; the last ones go first when the window is narrow.
fn columns() -> [(&'static str, f32); 8] {
    [("MW", 44.), ("tf", 38.), ("GJ/s", 38.), (t("s", "秒"), 34.), ("km", 66.), (t("Tracking", "跟踪"), 40.), ("DPS", 46.), ("ISK", 58.)]
}
const ROW: f32 = 22.;

/// The numbers of one row, summed where a group shares it.
fn numbers(stats: &Value, rows: &[usize]) -> [String; 8] {
    let own = |list: &str, key: &str| -> Vec<Value> {
        stats.pointer(list).and_then(Value::as_array).into_iter().flatten().filter(|row| row[key].as_u64().is_some_and(|index| rows.contains(&(index as usize)))).cloned().collect()
    };
    let (modules, weapons, prices) = (own("/modules", "module_index"), own("/offense/weapons", "module_index"), own("/price/sections/modules/items", "index"));
    let sum = |rows: &[Value], path: &str| rows.iter().map(|row| stats::number(row, path)).sum::<f64>();
    let shown = |value: f64, digits: usize| if value.abs() > 0.0 { stats::text(value, digits) } else { String::new() };
    let (first, weapon) = (modules.first().unwrap_or(&Value::Null), weapons.first().unwrap_or(&Value::Null));
    let km = |value: &Value| value.as_f64().filter(|value| *value > 0.0).map(|metres| stats::text(metres / 1000.0, 1));
    let range = if weapon["kind"] == "missile" { km(&weapon["range_m"]) } else {
        km(&weapon["optimal_m"]).map(|optimal| km(&weapon["falloff_m"]).map_or(optimal.clone(), |falloff| format!("{optimal}+{falloff}")))
    };
    let reach = first["type_id"].as_u64().and_then(|item| catalog::attribute(item, exfa_core::data::a::maxRange)).filter(|_| weapons.is_empty() && first["state"] != "offline")
        .map(|metres| stats::text(metres / 1000.0, 1));
    let tracking = weapon["tracking"].as_f64().zip(weapon["type_id"].as_u64().and_then(|item| catalog::attribute(item, exfa_core::data::a::optimalSigRadius))).filter(|(_, size)| *size > 0.0)
        .map(|(tracking, size)| stats::text(tracking * 40000.0 / size, 0));
    let isk = sum(&prices, "/unit_isk");
    [shown(sum(&modules, "/power"), 1), shown(sum(&modules, "/cpu"), 1), shown(sum(&modules, "/cap_use_gj_s"), 1), shown(stats::number(first, "/cycle_time_ms") / 1000.0, 1),
        range.or(reach).unwrap_or_default(), tracking.unwrap_or_default(), shown(sum(&weapons, "/dps/total"), 1), if isk > 0.0 { stats::isk(isk) } else { String::new() }]
}

impl Main {
    /// A change to the main or variant on screen. `id` is the fit it was drawn from: a menu may be older than what is open now.
    pub(super) fn edit(&mut self, id: &str, cx: &mut Context<Self>, change: impl FnOnce(&mut Fit)) {
        let Some(key) = self.key().filter(|key| key.fit == id) else { return };
        self.store.edit(&key, |document| change(&mut document.fit));
        self.changed(cx);
    }

    pub(super) fn fit_view(&self, window: &Window, cx: &mut Context<Self>) -> impl IntoElement {
        let open = self.document();
        let Some(document) = open.as_deref() else {
            return v_flex().size_full().items_center().justify_center().gap(px(8.)).child(muted(t("Choose a fit on the left, or start a new one", "左边选一个配置，或者新建一个")))
                .child(mini("new-fit-here", t("New fit", "新配置")).on_click(cx.listener(|this, _, window, cx| this.look_for_hull(window, cx)))).into_any_element();
        };
        let ship = document.fit.ship.type_id;
        v_flex().size_full()
            .child(h_flex().w_full().flex_none().flex_wrap().gap(px(6.)).p(px(5.)).bg(colors::panel()).border_b_1().border_color(colors::line())
                .child(picture(ship, 32., cx))
                .child(v_flex().flex_none().line_height(px(16.)).child(div().text_size(px(14.)).font_weight(FontWeight::BOLD).child(catalog::name(ship)))
                    .child(div().text_size(px(10.)).text_color(colors::muted()).child(catalog::group_name(ship))))
                .child(div().w(px(170.)).child(Input::new(self.line(What::FitName)).xsmall()))
                .child(self.mode_button(document, cx))
                .child(self.record_button("character", document, cx))
                .child(self.record_button("damage", document, cx))
                .child(self.record_button("target", document, cx))
                .child(div().flex_1())
                .child(self.share_buttons(PackageRootKind::Fit, &document.id, cx)))
            .child(self.parts_bar(document, cx))
            .children(self.warnings(document))
            .child(self.fitted(document, self.fit_result.as_ref().and_then(|result| result.as_ref().ok()), None, window, cx))
            .into_any_element()
    }

    /// Main and variants as tabs, what else there is of the open one, and its versions.
    fn parts_bar(&self, document: &FitDocument, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let main = cx.entity().downgrade();
        let several = !document.variants.is_empty();
        let tabs = levels::keys(document).into_iter().enumerate().map(|(index, key)| {
            let (name, own) = (levels::part_name(document, key.variant.as_deref()).to_owned(), key.clone());
            tab(("part", index), name, self.variant == key.variant).on_click(cx.listener(move |this, _, window, cx| this.open(own.clone(), window, cx))).context_menu(self.fit_menu(key, main.clone()))
        }).collect::<Vec<_>>();
        let open = self.key().unwrap_or_default();
        let (from, kept, fit) = (open.clone(), open, document.id.clone());
        let last = document.versions.last().map(|own| levels::word(Some(&own.name), &own.i18n, "name").unwrap_or_default().to_owned());
        let next = exfa_format::next_version_name(&document.versions);
        h_flex().w_full().flex_none().flex_wrap().gap(px(4.)).pr(px(5.)).bg(colors::panel()).border_b_1().border_color(colors::line())
            .children(tabs)
            .child(mini("new-variant", t("+ Variant", "+ 变体")).on_click(cx.listener(move |this, _, window, cx| this.new_variant(&from, window, cx))))
            .when(several, |view| view.child(mini("compare-variants", t("Compare all", "全部对比")).on_click(cx.listener(move |this, _, window, cx| this.compare_variants(&fit, window, cx)))))
            .child(div().flex_1())
            .children(self.all_alternatives(document, cx))
            .children(last.map(|last| mini("versions", tf!("Last kept: {last}", "上一版：{last}")).on_click(cx.listener(|this, _, _, cx| this.show_dock(Dock::History, cx)))))
            .child(mini("release", tf!("Keep as {next}", "存成 {next}")).on_click(cx.listener(move |this, _, _, cx| {
                this.take_names(cx);
                if let Some(name) = this.store.release(&kept) {
                    this.show_dock(Dock::History, cx);
                    this.tell(tf!("Kept as {name}. You can come back to it at any time", "存成 {name} 了，随时能退回来"), false, cx);
                    this.changed(cx);
                }
            })))
    }

    /// What must not be overlooked, of the fit and of the open part.
    fn warnings(&self, document: &FitDocument) -> Vec<AnyElement> {
        [levels::fit_text(document, Text::Warning), levels::part_text(document, self.variant.as_deref(), Text::Warning)].into_iter().filter(|text| !text.is_empty())
            .map(|text| div().w_full().flex_none().px(px(6.)).py(px(3.)).bg(colors::bad().opacity(0.12)).border_b_1().border_color(colors::line()).text_color(colors::bad()).child(format!("⚠ {text}")).into_any_element()).collect()
    }

    fn mode_button(&self, document: &FitDocument, cx: &mut Context<Self>) -> impl IntoElement {
        let modes = catalog::modes(document.fit.ship.type_id);
        let (id, now) = (document.id.clone(), document.fit.ship.mode_type_id.as_ref().copied().or(modes.first().copied()));
        let main = cx.entity().downgrade();
        div().when(!modes.is_empty(), |view| view.child(
            Button::new("mode").xsmall().outline().dropdown_caret(true).label(now.map(catalog::name).unwrap_or_default()).dropdown_menu(move |menu, _, _| {
                modes.iter().fold(menu, |menu, &mode| {
                    let id = id.clone();
                    choice(menu, &main, catalog::name(mode), now == Some(mode), move |this, _, cx| this.edit(&id, cx, |fit| fit.ship.mode_type_id = Presence::Value(mode)))
                })
            })))
    }

    /// Whose skills, which incoming damage, what target.
    fn record_button(&self, which: &'static str, document: &FitDocument, cx: &mut Context<Self>) -> impl IntoElement {
        let library = &self.store.library;
        let (title, chosen, records): (_, _, Vec<(String, String)>) = match which {
            "character" => (t("Skills", "技能"), &document.refs.character_id, library.characters.values().map(|record| (record.id.clone(), record.name.clone())).collect()),
            "damage" => (t("Incoming", "承受"), &document.refs.damage_pattern_id, library.damage_patterns.values().map(|record| (record.id.clone(), record.name.clone())).collect()),
            _ => (t("Target", "目标"), &document.refs.target_profile_id, library.target_profiles.values().map(|record| (record.id.clone(), record.name.clone())).collect()),
        };
        let name = records.iter().find(|(id, _)| id == chosen).map_or(t("?", "？"), |(_, name)| name);
        let label = tf!("{title}: {name}", "{title}：{name}");
        let (chosen, main) = (chosen.clone(), cx.entity().downgrade());
        Button::new(which).xsmall().outline().dropdown_caret(true).label(label).dropdown_menu(move |menu, _, _| {
            records.iter().fold(menu.scrollable(true), |menu, (record, name)| {
                let value = record.clone();
                choice(menu, &main, name.clone(), *record == chosen, move |this, _, cx| this.use_record(which, value.clone(), cx))
            })
        })
    }

    /// The rows of a fit. With `marks` it is a draft of an agent: to look at, with everything that differs from the original marked.
    pub(super) fn fitted(&self, document: &FitDocument, result: Option<&Value>, marks: Option<&Marks>, window: &Window, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let fit = &document.fit;
        // The name of a module needs room first, then its charge, then the numbers.
        let shown = match self.middle_width(window) { width if width >= 870. => 8, width if width >= 740. => 7, width if width >= 580. => 4, _ => 2 };
        let mut view = v_flex().w_full().pb(px(8.));
        for (slot, title, key) in racks() {
            // A group takes one line, at the place of its first module.
            let modules: Vec<_> = fit.modules.iter().enumerate().filter(|(_, module)| model::slot_of(module).as_ref() == Some(&slot)).collect();
            let total = result.map_or(0.0, |result| stats::number(result, &format!("/resources/slots/{key}/total")));
            let gone = marks.map(|marks| marks.gone(fit, &slot)).unwrap_or_default();
            if modules.is_empty() && gone.is_empty() && total == 0.0 {
                continue;
            }
            let over = result.is_some() && modules.len() as f64 > total;
            let first = slot == Slot::High;
            view = view.child(h_flex().w_full().h(px(20.)).px(px(6.)).bg(colors::panel()).border_b_1().border_color(colors::line())
                .child(div().flex_1().font_weight(FontWeight::SEMIBOLD).text_color(if over { colors::bad() } else { colors::accent() }).child(format!("{title}  {}/{total}", modules.len())))
                .when(first, |head| head.children(columns()[..shown].iter().map(|(title, width)| number_cell(*width, *title).text_size(px(10.)).text_color(colors::dim()))).when(marks.is_none(), |head| head.child(div().w(px(42.))))));
            let count = modules.len();
            for (index, module) in modules {
                let rows = model::together(fit, index);
                if rows[0] == index {
                    view = view.child(self.module_row(document, index, rows, module, result, marks, shown, cx));
                }
            }
            view = view.children(gone.into_iter().map(|module| gone_row(module.type_id, None, cx)));
            let empty = (total as usize).saturating_sub(count);
            view = view.children((0..empty).map(|_| h_flex().w_full().h(px(ROW - 2.)).pl(px(34.)).text_color(colors::dim()).child(tf!("[Empty: {title}]", "[空{title}]"))));
        }
        view = view.child(self.bays(document, result, marks, cx));
        div().relative().w_full().flex_1().min_h_0().child(div().id("fitted").size_full().overflow_y_scroll().track_scroll(&self.fitted_scroll).child(view)).vertical_scrollbar(&self.fitted_scroll)
    }

    fn module_row(&self, document: &FitDocument, index: usize, rows: Vec<usize>, module: &FitModule, result: Option<&Value>, marks: Option<&Marks>, shown: usize, cx: &mut Context<Self>) -> AnyElement {
        let (id, item) = (document.id.as_str(), module.type_id);
        let state = module.state.clone().unwrap_or_else(|| catalog::default_state(item));
        let (glyph, color) = match state {
            ModState::Offline => ("○", colors::dim()),
            ModState::Online => ("◐", colors::muted()),
            ModState::Active => ("●", colors::ok()),
            ModState::Overheated => (t("◉", "热"), colors::bad()),
        };
        let picked = Picked { list: List::Module, index };
        let chosen = self.picked.is_some_and(|own| own.list == List::Module && rows.contains(&own.index));
        let wrong = result.is_some_and(|result| result["violations"].as_array().into_iter().flatten().any(|problem| problem["module_index"].as_u64().is_some_and(|index| rows.contains(&(index as usize)))));
        let states = catalog::states(item);
        let next = states[(states.iter().position(|own| *own == state).unwrap_or(0) + 1) % states.len()].clone();
        let main = cx.entity().downgrade();
        let charge = module.charge_type_id.as_ref().copied();
        let charge_width = if shown == columns().len() { 180. } else { 110. };
        let charge_menu = catalog::takes_charges(item).then(|| {
            let (id, main, rows) = (id.to_owned(), main.clone(), rows.clone());
            Button::new(("charge", index)).xsmall().ghost().text_color(if charge.is_some() { colors::fg() } else { colors::dim() })
                .child(div().max_w(px(charge_width - 28.)).truncate().child(charge.map_or(t("— no ammo —", "— 不装弹药 —").to_owned(), catalog::name))).dropdown_menu(move |menu, _, _| {
                    let load = |menu: PopupMenu, label: String, kind: Option<u64>| {
                        let (id, rows) = (id.clone(), rows.clone());
                        choice(menu, &main, label, charge == kind, move |this, _, cx| this.edit(&id, cx, |fit| for &index in &rows {
                            fit.modules[index].charge_type_id = kind.map_or(Presence::Null, Presence::Value);
                        }))
                    };
                    let menu = load(menu.scrollable(true).max_h(px(420.)), t("— no ammo —", "— 不装弹药 —").to_owned(), None);
                    catalog::charges(item).into_iter().fold(menu, |menu, kind| load(menu, catalog::name(kind), Some(kind)))
                })
        });
        let versions = catalog::variations(item).len().saturating_sub(1);
        let numbers = result.map(|result| numbers(result, &rows)).unwrap_or_default();
        let number_cells = || columns()[..shown].iter().zip(numbers).enumerate().map(|(column, ((_, width), text))| number_cell(*width, text).text_size(px(11.))
            .text_color(match column { 6 => colors::accent2(), 7 => colors::muted(), _ => colors::fg() })).collect::<Vec<_>>();
        if let Some(marks) = marks {
            let mark = marks.module(module);
            let acting = marks.is_acting(module.id.as_ref());
            let ammo = catalog::takes_charges(item).then(|| h_flex().w(px(charge_width)).flex_none().overflow_hidden().gap(px(3.)).children(charge.map(|charge| picture(charge, 16., cx)))
                .child(div().truncate().when(mark.charge, |view| view.text_color(colors::info()).font_weight(FontWeight::SEMIBOLD)).child(charge.map_or(t("— no ammo —", "— 不装弹药 —").to_owned(), catalog::name))));
            return marked_row(("module", index), &mark, acting.then(|| self.row_probe()))
                .child(div().w(px(18.)).flex_none().text_center().text_color(if mark.other { colors::info() } else { color }).child(glyph))
                .child(picture(item, 18., cx))
                .child(h_flex().flex_1().min_w_0().gap(px(4.)).when(rows.len() > 1, |view| view.child(div().flex_none().text_color(colors::accent2()).child(format!("×{}", rows.len()))))
                    .children(marked_name(index, item, &mark)).when(wrong, |name| name.text_color(colors::bad())))
                .children(ammo).children(number_cells()).into_any_element();
        }
        let set_state = |state: ModState| {
            let (id, rows) = (id.to_owned(), rows.clone());
            move |this: &mut Self, cx: &mut Context<Self>| this.edit(&id, cx, |fit| for &index in &rows { fit.modules[index].state = Some(state.clone()); })
        };
        let held = Self::held_options(document, picked);
        let turn = set_state(next.clone());
        let (copied, removed) = (id.to_owned(), id.to_owned());
        let menu = {
            let (id, grouped, now) = (id.to_owned(), rows.len() > 1, state.clone());
            let states: Vec<_> = states.iter().map(|state| (state.clone(), set_state(state.clone()))).collect();
            let states = Rc::new(states);
            move |menu: PopupMenu, window: &mut Window, cx: &mut Context<PopupMenu>| {
                let menu = (0..states.len()).fold(menu, |menu, at| {
                    let (own, states) = (states[at].0.clone(), states.clone());
                    choice(menu, &main, state_name(&own), own == now, move |this, _, cx| (states[at].1)(this, cx))
                }).separator();
                let menu = choice(menu, &main, t("Compare variations", "比较其他版本"), false, move |this, _, cx| this.ask(Question::Variations, picked, cx));
                let menu = choice(menu, &main, t("Find in market", "在市场里找到它"), false, move |this, window, cx| this.find_in_market(item, window, cx));
                let own = id.clone();
                let menu = choice(menu, &main, if grouped { t("Ungroup", "拆开这一组") } else { t("Group with the same modules", "同类合成一组") }, false, move |this, _, cx| this.edit(&own, cx, |fit| model::group_or_split(fit, index)));
                let menu = Self::alternative_menu(menu, &main, picked, item, held.clone(), window, cx).separator();
                let own = id.clone();
                choice(menu, &main, t("Remove", "拿掉"), false, move |this, _, cx| this.edit(&own, cx, |fit| model::remove_modules(fit, index)))
            }
        };
        h_flex().id(("module", index)).role(Role::Button).aria_label(catalog::name(item)).w_full().h(px(ROW)).pr(px(4.)).pl(px(4.)).gap(px(4.)).border_l_2()
            .border_color(if chosen { colors::accent() } else { transparent_black() }).when(chosen, |row| row.bg(colors::selected())).hover(|row| row.bg(colors::hover()))
            .child(clickable(("state", index), tf!("{}, click for {}", "{}，点一下换成{}", state_name(&state), state_name(&next))).w(px(18.)).flex_none().text_center().text_color(color).child(glyph)
                .on_click(cx.listener(move |this, _, _, cx| { cx.stop_propagation(); turn(this, cx); })))
            .child(picture(item, 18., cx))
            .child(h_flex().flex_1().min_w_0().gap(px(4.)).when(rows.len() > 1, |view| view.child(div().flex_none().text_color(colors::accent2()).child(format!("×{}", rows.len()))))
                .child(line(("module-name", index), catalog::name(item)).when(wrong, |name| name.text_color(colors::bad())).when(state == ModState::Offline, |name| name.opacity(0.6)))
                .when(versions > 0, |view| view.child(mini(("versions", index), format!("⇄{versions}")).on_click(cx.listener(move |this, _, _, cx| {
                    cx.stop_propagation();
                    this.ask(Question::Variations, picked, cx);
                }))))
                .children(self.alternative_button(document, picked, cx)))
            .children(charge_menu.map(|menu| h_flex().w(px(charge_width)).flex_none().overflow_hidden().children(charge.map(|charge| picture(charge, 16., cx))).child(menu)))
            .children(number_cells())
            .child(mini(("again", index), "+").on_click(cx.listener(move |this, _, _, cx| {
                cx.stop_propagation();
                this.edit(&copied, cx, |fit| {
                    let mut copy = fit.modules[index].clone();
                    copy.id = Some(model::new_id());
                    fit.modules.insert(index + 1, copy);
                });
            })))
            .child(mini(("module-remove", index), "✕").on_click(cx.listener(move |this, _, _, cx| {
                cx.stop_propagation();
                this.edit(&removed, cx, |fit| model::remove_modules(fit, index));
            })))
            .on_click(cx.listener(move |this, _, _, cx| this.choose(Some(picked), cx)))
            .context_menu(menu).into_any_element()
    }

    /// Everything that is not in a slot.
    fn bays(&self, document: &FitDocument, result: Option<&Value>, marks: Option<&Marks>, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let (fit, id) = (&document.fit, document.id.as_str());
        let head = |title: &'static str, resource: Option<&str>| {
            let room = resource.zip(result).map(|(name, result)| stats::resource(result, name)).filter(|(_, total)| *total > 0.0)
                .map(|(used, total)| format!("{} / {} m³", stats::text(used, 1), stats::text(total, 1)));
            h_flex().w_full().h(px(20.)).px(px(6.)).justify_between().bg(colors::panel()).border_b_1().border_color(colors::line())
                .child(div().font_weight(FontWeight::SEMIBOLD).text_color(colors::accent()).child(title)).children(room.map(muted))
        };
        let section = |head: Div, rows: Vec<AnyElement>| (!rows.is_empty()).then(|| v_flex().w_full().child(head).children(rows));
        if let Some(marks) = marks {
            let plain = |key: &'static str, index: usize, item: u64, count: Option<String>, mark: Mark, acting: bool, cx: &mut Context<Self>| marked_row((key, index), &mark, acting.then(|| self.row_probe()))
                .child(picture(item, 18., cx)).child(h_flex().flex_1().min_w_0().gap(px(4.)).children(marked_name(index + if key == "drone" { 1000 } else { 2000 }, item, &mark)))
                .children(count.map(|count| div().flex_none().when(mark.other, |view| view.text_color(colors::info())).child(count))).into_any_element();
            let mut drones: Vec<_> = fit.drones.iter().enumerate().map(|(index, drones)| plain("drone", index, drones.type_id, Some(tf!("{} out of {}", "放出 {} / 共 {}", drones.active, drones.quantity)), marks.drones(drones), marks.is_acting(drones.id.as_ref()), cx)).collect();
            drones.extend(marks.gone_drones(fit).into_iter().map(|drones| gone_row(drones.type_id, Some(drones.quantity), cx)));
            let list = |key: &'static str, items: Vec<(u64, Option<String>)>, cx: &mut Context<Self>| items.into_iter().enumerate().map(|(index, (item, count))| plain(key, index, item, count, Mark::default(), false, cx)).collect::<Vec<_>>();
            let fighters = list("fighter", fit.fighters.iter().map(|fighter| (fighter.type_id, Some(tf!("{} fighters", "{} 架", fighter.quantity)))).collect(), cx);
            let cargo = list("cargo", fit.cargo.iter().map(|cargo| (cargo.type_id, Some(cargo.quantity.to_string()))).collect(), cx);
            let implants = list("implant", fit.implants.iter().map(|implant| (*implant, None)).collect(), cx);
            let boosters = list("booster", fit.boosters.iter().map(|booster| (booster["type_id"].as_u64().unwrap_or(0), None)).collect(), cx);
            return v_flex().w_full().children([section(head(t("Drones", "无人机"), Some("drone_bay")), drones), section(head(t("Fighters", "舰载机"), Some("fighter_bay")), fighters),
                section(head(t("Cargo", "货柜舱"), Some("cargo")), cargo), section(head(t("Implants", "植入体"), None), implants), section(head(t("Boosters", "增效剂"), None), boosters)].into_iter().flatten());
        }
        let row = |key: &'static str, list: List, index: usize, item: u64, cx: &mut Context<Self>| {
            let picked = Picked { list, index };
            let chosen = self.picked == Some(picked);
            let (main, held) = (cx.entity().downgrade(), Self::held_options(document, picked));
            h_flex().id((key, index)).w_full().h(px(ROW)).pr(px(4.)).pl(px(6.)).gap(px(5.)).border_l_2().border_color(if chosen { colors::accent() } else { transparent_black() })
                .when(chosen, |row| row.bg(colors::selected())).hover(|row| row.bg(colors::hover())).child(picture(item, 18., cx))
                .child(h_flex().flex_1().min_w_0().gap(px(4.)).child(div().min_w_0().truncate().child(catalog::name(item))).children(self.alternative_button(document, picked, cx)))
                .on_click(cx.listener(move |this, _, _, cx| this.choose(Some(picked), cx)))
                .context_menu(move |menu, window, cx| {
                    let menu = choice(menu, &main, t("Find in market", "在市场里找到它"), false, move |this, window, cx| this.find_in_market(item, window, cx));
                    let menu = choice(menu, &main, t("Compare variations", "比较其他版本"), false, move |this, _, cx| this.ask(Question::Variations, picked, cx));
                    Self::alternative_menu(menu, &main, picked, item, held.clone(), window, cx)
                })
        };
        let drones = fit.drones.iter().enumerate().map(|(index, drones)| {
            let (many, few) = (id.to_owned(), id.to_owned());
            row("drone", List::Drone, index, drones.type_id, cx)
                .child(muted(t("Out", "放出"))).child(self.stepper(("drone-active", index), drones.active, cx, move |this, up, cx| this.edit(&many, cx, |fit| {
                    let drones = &mut fit.drones[index];
                    drones.active = if up { (drones.active + 1).min(drones.quantity) } else { drones.active.saturating_sub(1) };
                })))
                .child(muted(t("of", "共"))).child(self.stepper(("drone-count", index), drones.quantity, cx, move |this, up, cx| this.edit(&few, cx, |fit| {
                    let drones = &mut fit.drones[index];
                    drones.quantity = if up { drones.quantity + 1 } else { drones.quantity.saturating_sub(1).max(1) };
                    drones.active = drones.active.min(drones.quantity);
                })))
                .child(self.remove_button(("drone-remove", index), id, cx, move |fit| { fit.drones.remove(index); })).into_any_element()
        }).collect();
        let fighters = fit.fighters.iter().enumerate().map(|(index, fighter)| {
            let own = id.to_owned();
            row("fighter", List::Fighter, index, fighter.type_id, cx).child(muted(tf!("{} fighters", "{} 架", fighter.quantity)))
                .child(choice_button(("fighter-active", index), if fighter.active { t("Out", "放出") } else { t("In bay", "舱内") }, fighter.active)
                    .on_click(cx.listener(move |this, _, _, cx| this.edit(&own, cx, |fit| fit.fighters[index].active = !fit.fighters[index].active))))
                .child(self.remove_button(("fighter-remove", index), id, cx, move |fit| { fit.fighters.remove(index); })).into_any_element()
        }).collect();
        let cargo = fit.cargo.iter().enumerate().map(|(index, cargo)| {
            let own = id.to_owned();
            row("cargo", List::Cargo, index, cargo.type_id, cx)
                .child(self.stepper(("cargo-count", index), cargo.quantity, cx, move |this, up, cx| this.edit(&own, cx, |fit| {
                    let cargo = &mut fit.cargo[index];
                    cargo.quantity = if up { cargo.quantity + 1 } else { cargo.quantity.saturating_sub(1).max(1) };
                })))
                .child(self.remove_button(("cargo-remove", index), id, cx, move |fit| { fit.cargo.remove(index); })).into_any_element()
        }).collect();
        let implants = fit.implants.iter().enumerate().map(|(index, &implant)| row("implant", List::Implant, index, implant, cx)
            .child(self.remove_button(("implant-remove", index), id, cx, move |fit| { fit.implants.remove(index); })).into_any_element()).collect();
        let boosters = fit.boosters.iter().enumerate().map(|(index, booster)| row("booster", List::Booster, index, booster["type_id"].as_u64().unwrap_or(0), cx)
            .child(self.remove_button(("booster-remove", index), id, cx, move |fit| { fit.boosters.remove(index); })).into_any_element()).collect();
        v_flex().w_full().children([section(head(t("Drones", "无人机"), Some("drone_bay")), drones), section(head(t("Fighters", "舰载机"), Some("fighter_bay")), fighters),
            section(head(t("Cargo", "货柜舱"), Some("cargo")), cargo), section(head(t("Implants", "植入体"), None), implants), section(head(t("Boosters", "增效剂"), None), boosters)].into_iter().flatten())
    }

    fn remove_button(&self, name: (&'static str, usize), id: &str, cx: &mut Context<Self>, remove: impl Fn(&mut Fit) + 'static) -> AnyElement {
        let id = id.to_owned();
        mini(name, "✕").on_click(cx.listener(move |this, _, _, cx| { cx.stop_propagation(); this.edit(&id, cx, |fit| remove(fit)); })).into_any_element()
    }

    /// Minus, number, plus.
    pub(super) fn stepper(&self, name: (&'static str, usize), value: u64, cx: &mut Context<Self>, step: impl Fn(&mut Self, bool, &mut Context<Self>) + Clone + 'static) -> AnyElement {
        let less = step.clone();
        h_flex().id(name).flex_none().gap(px(2.))
            .child(mini("less", "−").on_click(cx.listener(move |this, _, _, cx| { cx.stop_propagation(); less(this, false, cx); })))
            .child(div().min_w(px(20.)).text_center().child(value.to_string()))
            .child(mini("more", "+").on_click(cx.listener(move |this, _, _, cx| { cx.stop_propagation(); step(this, true, cx); }))).into_any_element()
    }
}

/// A row of a draft. The one the agent works on glows and tells the cursor where it is.
fn marked_row(id: (&'static str, usize), mark: &Mark, probe: Option<impl IntoElement>) -> Stateful<Div> {
    let changed = *mark != Mark::default();
    let acting = probe.is_some();
    h_flex().id(id).relative().w_full().h(px(ROW)).pr(px(4.)).pl(px(4.)).gap(px(4.)).border_l_2()
        .border_color(if acting || changed { colors::info() } else { transparent_black() })
        .when(changed, |row| row.bg(colors::info().opacity(0.10))).when(acting, |row| row.bg(colors::info().opacity(0.28))).children(probe)
}

/// The name of an item, after the one it took the place of.
fn marked_name(index: usize, item: u64, mark: &Mark) -> Vec<AnyElement> {
    let old = mark.was.map(|was| div().min_w_0().truncate().line_through().text_color(colors::dim()).child(catalog::name(was)).into_any_element());
    let strong = mark.new || mark.was.is_some();
    old.into_iter().chain(mark.new.then(|| div().flex_none().text_color(colors::ok()).font_weight(FontWeight::BOLD).child("+").into_any_element()))
        .chain([line(("draft-name", index), catalog::name(item)).when(strong, |name| name.flex_none().max_w_full().font_weight(FontWeight::SEMIBOLD).text_color(colors::info())).into_any_element()]).collect()
}

/// What the original had here and the draft has not.
fn gone_row(item: u64, count: Option<u64>, cx: &App) -> AnyElement {
    h_flex().w_full().h(px(ROW)).pl(px(6.)).pr(px(4.)).gap(px(4.)).bg(colors::bad().opacity(0.08)).child(div().w(px(18.)).flex_none().text_center().text_color(colors::bad()).child("−"))
        .child(div().opacity(0.5).child(picture(item, 18., cx))).child(div().flex_1().min_w_0().truncate().line_through().text_color(colors::dim()).child(catalog::name(item)))
        .children(count.map(|count| muted(count.to_string()))).into_any_element()
}
