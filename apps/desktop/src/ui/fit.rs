//! Middle: the fit itself, one line per module with everything the engine says about it.
use super::*;
use crate::model::List;
use exfa_format::{Fit, FitDocument, FitModule, ModState, PackageRootKind, Presence, Slot};
use gpui_kit::component::{input::Input, menu::{ContextMenuExt, DropdownMenu}, scroll::ScrollableElement};

pub(super) const RACKS: [(Slot, &str, &str); 6] = [(Slot::High, "高槽", "high"), (Slot::Mid, "中槽", "mid"), (Slot::Low, "低槽", "low"), (Slot::Rig, "改装件", "rig"),
    (Slot::Subsystem, "子系统", "subsystem"), (Slot::Service, "服务槽", "service")];
/// Title and width of the number columns; the last ones go first when the window is narrow.
const COLUMNS: [(&str, f32); 8] = [("MW", 44.), ("tf", 38.), ("GJ/s", 38.), ("秒", 34.), ("km", 66.), ("跟踪", 40.), ("DPS", 46.), ("ISK", 58.)];
const ROW: f32 = 22.;

fn state_name(state: &ModState) -> &'static str {
    match state {
        ModState::Offline => "离线",
        ModState::Online => "在线",
        ModState::Active => "启动",
        ModState::Overheated => "超载",
    }
}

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
    pub(super) fn edit(&mut self, id: &str, cx: &mut Context<Self>, change: impl FnOnce(&mut Fit)) {
        self.store.edit_fit(id, |document| change(&mut document.fit));
        self.changed(cx);
    }

    pub(super) fn fit_view(&self, window: &Window, cx: &mut Context<Self>) -> impl IntoElement {
        let Some(document) = self.fit.as_ref().and_then(|id| self.store.library.fits.get(id)) else {
            return v_flex().size_full().items_center().justify_center().gap(px(8.)).child(muted("左边选一个配置，或者新建一个"))
                .child(mini("new-fit-here", "新配置").on_click(cx.listener(|this, _, window, cx| this.look_for_hull(window, cx)))).into_any_element();
        };
        let ship = document.fit.ship.type_id;
        v_flex().size_full()
            .child(h_flex().w_full().flex_none().flex_wrap().gap(px(6.)).p(px(5.)).bg(colors::panel()).border_b_1().border_color(colors::line())
                .child(picture(ship, 32., cx))
                .child(v_flex().flex_none().line_height(px(16.)).child(div().text_size(px(14.)).font_weight(FontWeight::BOLD).child(catalog::name(ship)))
                    .child(div().text_size(px(10.)).text_color(colors::muted()).child(catalog::group_name(ship))))
                .child(div().w(px(170.)).child(Input::new(&self.name).xsmall()))
                .child(self.mode_button(document, cx))
                .child(self.record_button("character", document, cx))
                .child(self.record_button("damage", document, cx))
                .child(self.record_button("target", document, cx))
                .child(div().flex_1())
                .child(self.share_buttons(PackageRootKind::Fit, &document.id, cx)))
            .child(self.fitted(document, window, cx))
            .into_any_element()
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
            "character" => ("技能", &document.refs.character_id, library.characters.values().map(|record| (record.id.clone(), record.name.clone())).collect()),
            "damage" => ("承受", &document.refs.damage_pattern_id, library.damage_patterns.values().map(|record| (record.id.clone(), record.name.clone())).collect()),
            _ => ("目标", &document.refs.target_profile_id, library.target_profiles.values().map(|record| (record.id.clone(), record.name.clone())).collect()),
        };
        let name = records.iter().find(|(id, _)| id == chosen).map_or("？", |(_, name)| name);
        let label = format!("{title}：{name}");
        let (chosen, main) = (chosen.clone(), cx.entity().downgrade());
        Button::new(which).xsmall().outline().dropdown_caret(true).label(label).dropdown_menu(move |menu, _, _| {
            records.iter().fold(menu.scrollable(true), |menu, (record, name)| {
                let value = record.clone();
                choice(menu, &main, name.clone(), *record == chosen, move |this, _, cx| this.use_record(which, value.clone(), cx))
            })
        })
    }

    fn fitted(&self, document: &FitDocument, window: &Window, cx: &mut Context<Self>) -> impl IntoElement {
        let fit = &document.fit;
        let id = document.id.as_str();
        let result = self.fit_result.as_ref().and_then(|result| result.as_ref().ok());
        // The name of a module needs room first, then its charge, then the numbers.
        let shown = match window.viewport_size().width { width if width >= px(1440.) => 8, width if width >= px(1310.) => 7, width if width >= px(1150.) => 4, _ => 2 };
        let mut view = v_flex().w_full().pb(px(8.));
        for (slot, title, key) in RACKS {
            // A group takes one line, at the place of its first module.
            let modules: Vec<_> = fit.modules.iter().enumerate().filter(|(_, module)| model::slot_of(module).as_ref() == Some(&slot)).collect();
            let total = result.map_or(0.0, |result| stats::number(result, &format!("/resources/slots/{key}/total")));
            if modules.is_empty() && total == 0.0 {
                continue;
            }
            let over = result.is_some() && modules.len() as f64 > total;
            let first = slot == Slot::High;
            view = view.child(h_flex().w_full().h(px(20.)).px(px(6.)).bg(colors::panel()).border_b_1().border_color(colors::line())
                .child(div().flex_1().font_weight(FontWeight::SEMIBOLD).text_color(if over { colors::bad() } else { colors::accent() }).child(format!("{title}  {}/{total}", modules.len())))
                .when(first, |head| head.children(COLUMNS[..shown].iter().map(|(title, width)| number_cell(*width, *title).text_size(px(10.)).text_color(colors::dim()))).child(div().w(px(42.)))));
            let count = modules.len();
            for (index, module) in modules {
                let rows = model::together(fit, index);
                if rows[0] == index {
                    view = view.child(self.module_row(id, index, rows, module, result, shown, cx));
                }
            }
            let empty = (total as usize).saturating_sub(count);
            view = view.children((0..empty).map(|_| h_flex().w_full().h(px(ROW - 2.)).pl(px(34.)).text_color(colors::dim()).child(format!("[空{title}]"))));
        }
        view = view.child(self.bays(document, cx));
        div().id("fitted").w_full().flex_1().min_h_0().overflow_y_scrollbar().child(view)
    }

    fn module_row(&self, id: &str, index: usize, rows: Vec<usize>, module: &FitModule, result: Option<&Value>, shown: usize, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let item = module.type_id;
        let state = module.state.clone().unwrap_or_else(|| catalog::default_state(item));
        let (glyph, color) = match state {
            ModState::Offline => ("○", colors::dim()),
            ModState::Online => ("◐", colors::muted()),
            ModState::Active => ("●", colors::ok()),
            ModState::Overheated => ("热", colors::bad()),
        };
        let picked = Picked { list: List::Module, index };
        let chosen = self.picked.is_some_and(|own| own.list == List::Module && rows.contains(&own.index));
        let wrong = result.is_some_and(|result| result["violations"].as_array().into_iter().flatten().any(|problem| problem["module_index"].as_u64().is_some_and(|index| rows.contains(&(index as usize)))));
        let states = catalog::states(item);
        let next = states[(states.iter().position(|own| *own == state).unwrap_or(0) + 1) % states.len()].clone();
        let main = cx.entity().downgrade();
        let charge = module.charge_type_id.as_ref().copied();
        let charge_menu = catalog::takes_charges(item).then(|| {
            let (id, main, rows) = (id.to_owned(), main.clone(), rows.clone());
            Button::new(("charge", index)).xsmall().ghost().text_color(if charge.is_some() { colors::fg() } else { colors::dim() })
                .label(charge.map_or("— 不装弹药 —".to_owned(), catalog::name)).dropdown_menu(move |menu, _, _| {
                    let load = |menu: PopupMenu, label: String, kind: Option<u64>| {
                        let (id, rows) = (id.clone(), rows.clone());
                        choice(menu, &main, label, charge == kind, move |this, _, cx| this.edit(&id, cx, |fit| for &index in &rows {
                            fit.modules[index].charge_type_id = kind.map_or(Presence::Null, Presence::Value);
                        }))
                    };
                    let menu = load(menu.scrollable(true).max_h(px(420.)), "— 不装弹药 —".to_owned(), None);
                    catalog::charges(item).into_iter().fold(menu, |menu, kind| load(menu, catalog::name(kind), Some(kind)))
                })
        });
        let versions = catalog::variations(item).len() - 1;
        let numbers = result.map(|result| numbers(result, &rows)).unwrap_or_default();
        let set_state = |state: ModState| {
            let (id, rows) = (id.to_owned(), rows.clone());
            move |this: &mut Self, cx: &mut Context<Self>| this.edit(&id, cx, |fit| for &index in &rows { fit.modules[index].state = Some(state.clone()); })
        };
        let turn = set_state(next.clone());
        let (copied, removed) = (id.to_owned(), id.to_owned());
        let menu = {
            let (id, grouped, now) = (id.to_owned(), rows.len() > 1, state.clone());
            let states: Vec<_> = states.iter().map(|state| (state.clone(), set_state(state.clone()))).collect();
            let states = Rc::new(states);
            move |menu: PopupMenu, _: &mut Window, _: &mut Context<PopupMenu>| {
                let menu = (0..states.len()).fold(menu, |menu, at| {
                    let (own, states) = (states[at].0.clone(), states.clone());
                    choice(menu, &main, state_name(&own), own == now, move |this, _, cx| (states[at].1)(this, cx))
                }).separator();
                let menu = choice(menu, &main, "比较其他版本", false, move |this, _, cx| this.ask(Question::Variations, picked, cx));
                let menu = choice(menu, &main, "在市场里找到它", false, move |this, window, cx| this.find_in_market(item, window, cx));
                let own = id.clone();
                let menu = choice(menu, &main, if grouped { "拆开这一组" } else { "同类合成一组" }, false, move |this, _, cx| this.edit(&own, cx, |fit| model::group_or_split(fit, index))).separator();
                let own = id.clone();
                choice(menu, &main, "拿掉", false, move |this, _, cx| this.edit(&own, cx, |fit| model::remove_modules(fit, index)))
            }
        };
        h_flex().id(("module", index)).role(Role::Button).aria_label(catalog::name(item)).w_full().h(px(ROW)).pr(px(4.)).pl(px(4.)).gap(px(4.)).border_l_2()
            .border_color(if chosen { colors::accent() } else { transparent_black() }).when(chosen, |row| row.bg(colors::selected())).hover(|row| row.bg(colors::hover()))
            .child(clickable(("state", index), format!("{}，点一下换成{}", state_name(&state), state_name(&next))).w(px(18.)).flex_none().text_center().text_color(color).child(glyph)
                .on_click(cx.listener(move |this, _, _, cx| { cx.stop_propagation(); turn(this, cx); })))
            .child(picture(item, 18., cx))
            .child(h_flex().flex_1().min_w_0().gap(px(4.)).when(rows.len() > 1, |view| view.child(div().flex_none().text_color(colors::accent2()).child(format!("×{}", rows.len()))))
                .child(line(("module-name", index), catalog::name(item)).when(wrong, |name| name.text_color(colors::bad())).when(state == ModState::Offline, |name| name.opacity(0.6)))
                .when(versions > 0, |view| view.child(mini(("versions", index), format!("⇄{versions}")).on_click(cx.listener(move |this, _, _, cx| {
                    cx.stop_propagation();
                    this.ask(Question::Variations, picked, cx);
                })))))
            .children(charge_menu.map(|menu| h_flex().w(px(if shown == COLUMNS.len() { 180. } else { 110. })).flex_none().overflow_hidden().children(charge.map(|charge| picture(charge, 16., cx))).child(menu)))
            .children(COLUMNS[..shown].iter().zip(numbers).enumerate().map(|(column, ((_, width), text))| number_cell(*width, text).text_size(px(11.))
                .text_color(match column { 6 => colors::accent2(), 7 => colors::muted(), _ => colors::fg() })))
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
            .context_menu(menu)
    }

    /// Everything that is not in a slot.
    fn bays(&self, document: &FitDocument, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let (fit, id) = (&document.fit, document.id.as_str());
        let result = self.fit_result.as_ref().and_then(|result| result.as_ref().ok());
        let head = |title: &'static str, resource: Option<&str>| {
            let room = resource.zip(result).map(|(name, result)| stats::resource(result, name)).filter(|(_, total)| *total > 0.0)
                .map(|(used, total)| format!("{} / {} m³", stats::text(used, 1), stats::text(total, 1)));
            h_flex().w_full().h(px(20.)).px(px(6.)).justify_between().bg(colors::panel()).border_b_1().border_color(colors::line())
                .child(div().font_weight(FontWeight::SEMIBOLD).text_color(colors::accent()).child(title)).children(room.map(muted))
        };
        let section = |head: Div, rows: Vec<AnyElement>| (!rows.is_empty()).then(|| v_flex().w_full().child(head).children(rows));
        let row = |key: &'static str, index: usize, item: u64, picked: Option<Picked>, cx: &mut Context<Self>| {
            let chosen = picked.is_some() && self.picked == picked;
            h_flex().id((key, index)).w_full().h(px(ROW)).pr(px(4.)).pl(px(6.)).gap(px(5.)).border_l_2().border_color(if chosen { colors::accent() } else { transparent_black() })
                .when(chosen, |row| row.bg(colors::selected())).hover(|row| row.bg(colors::hover())).child(picture(item, 18., cx))
                .child(div().flex_1().min_w_0().truncate().child(catalog::name(item)))
                .when_some(picked, |row, picked| row.on_click(cx.listener(move |this, _, _, cx| this.choose(Some(picked), cx))))
        };
        let drones = fit.drones.iter().enumerate().map(|(index, drones)| {
            let (many, few) = (id.to_owned(), id.to_owned());
            row("drone", index, drones.type_id, Some(Picked { list: List::Drone, index }), cx)
                .child(muted("放出")).child(self.stepper(("drone-active", index), drones.active, cx, move |this, up, cx| this.edit(&many, cx, |fit| {
                    let drones = &mut fit.drones[index];
                    drones.active = if up { (drones.active + 1).min(drones.quantity) } else { drones.active.saturating_sub(1) };
                })))
                .child(muted("共")).child(self.stepper(("drone-count", index), drones.quantity, cx, move |this, up, cx| this.edit(&few, cx, |fit| {
                    let drones = &mut fit.drones[index];
                    drones.quantity = if up { drones.quantity + 1 } else { drones.quantity.saturating_sub(1).max(1) };
                    drones.active = drones.active.min(drones.quantity);
                })))
                .child(self.remove_button(("drone-remove", index), id, cx, move |fit| { fit.drones.remove(index); })).into_any_element()
        }).collect();
        let fighters = fit.fighters.iter().enumerate().map(|(index, fighter)| {
            let own = id.to_owned();
            row("fighter", index, fighter.type_id, Some(Picked { list: List::Fighter, index }), cx).child(muted(format!("{} 架", fighter.quantity)))
                .child(choice_button(("fighter-active", index), if fighter.active { "放出" } else { "舱内" }, fighter.active)
                    .on_click(cx.listener(move |this, _, _, cx| this.edit(&own, cx, |fit| fit.fighters[index].active = !fit.fighters[index].active))))
                .child(self.remove_button(("fighter-remove", index), id, cx, move |fit| { fit.fighters.remove(index); })).into_any_element()
        }).collect();
        let cargo = fit.cargo.iter().enumerate().map(|(index, cargo)| {
            let own = id.to_owned();
            row("cargo", index, cargo.type_id, None, cx)
                .child(self.stepper(("cargo-count", index), cargo.quantity, cx, move |this, up, cx| this.edit(&own, cx, |fit| {
                    let cargo = &mut fit.cargo[index];
                    cargo.quantity = if up { cargo.quantity + 1 } else { cargo.quantity.saturating_sub(1).max(1) };
                })))
                .child(self.remove_button(("cargo-remove", index), id, cx, move |fit| { fit.cargo.remove(index); })).into_any_element()
        }).collect();
        let implants = fit.implants.iter().enumerate().map(|(index, &implant)| row("implant", index, implant, None, cx)
            .child(self.remove_button(("implant-remove", index), id, cx, move |fit| { fit.implants.remove(index); })).into_any_element()).collect();
        let boosters = fit.boosters.iter().enumerate().map(|(index, booster)| row("booster", index, booster["type_id"].as_u64().unwrap_or(0), None, cx)
            .child(self.remove_button(("booster-remove", index), id, cx, move |fit| { fit.boosters.remove(index); })).into_any_element()).collect();
        v_flex().w_full().children([section(head("无人机", Some("drone_bay")), drones), section(head("舰载机", Some("fighter_bay")), fighters),
            section(head("货柜舱", Some("cargo")), cargo), section(head("植入体", None), implants), section(head("增效剂", None), boosters)].into_iter().flatten())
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
