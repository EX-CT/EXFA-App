//! Middle: the fit itself.
use super::*;
use exfa_format::{Fit, FitDocument, FitModule, ModState, PackageRootKind, Presence, Slot};
use gpui_kit::component::{input::Input, menu::DropdownMenu, scroll::ScrollableElement};

const RACKS: [(Slot, &str, &str); 6] = [(Slot::High, "高槽", "high"), (Slot::Mid, "中槽", "mid"), (Slot::Low, "低槽", "low"), (Slot::Rig, "改装件", "rig"),
    (Slot::Subsystem, "子系统", "subsystem"), (Slot::Service, "服务槽", "service")];

fn state_name(state: &ModState) -> &'static str {
    match state {
        ModState::Offline => "离线",
        ModState::Online => "在线",
        ModState::Active => "启动",
        ModState::Overheated => "超载",
    }
}

impl Main {
    fn edit(&mut self, id: &str, cx: &mut Context<Self>, change: impl FnOnce(&mut Fit)) {
        self.store.edit_fit(id, |document| change(&mut document.fit));
        self.changed(cx);
    }

    pub(super) fn hull_view(&self, cx: &mut Context<Self>) -> impl IntoElement {
        v_flex().size_full().p_3().gap_2().child(heading("选一艘船"))
            .child(Input::new(&self.item_search).cleanable(true))
            .child(self.found_list("", cx))
    }

    /// Search results; empty text shows what can be typed.
    fn found_list(&self, help: &'static str, cx: &mut Context<Self>) -> impl IntoElement {
        // Letters of an unfinished pinyin word find nothing yet, and that is no news.
        let empty = self.item_search.read(cx).value().trim().is_empty() || self.item_search.read(cx).is_composing();
        if self.found.is_empty() {
            return hint(if empty { help } else { "没有找到" }, cx).into_any_element();
        }
        let (hover, muted) = (cx.theme().list_hover, cx.theme().muted_foreground);
        v_flex().id("found").w_full().flex_1().min_h_0().overflow_y_scrollbar().children(self.found.iter().enumerate().map(|(index, &item)| {
            h_flex().id(("found-item", index)).role(Role::Button).aria_label(catalog::name(item)).w_full().h(px(30.)).flex_none().px_2().gap_2().rounded(px(4.)).cursor_pointer().hover(|row| row.bg(hover))
                .child(div().child(catalog::name(item))).child(div().text_xs().text_color(muted).child(catalog::english_name(item)))
                .on_click(cx.listener(move |this, _, window, cx| this.pick(item, window, cx)))
        })).into_any_element()
    }

    pub(super) fn fit_view(&self, id: &str, cx: &mut Context<Self>) -> impl IntoElement {
        let Some(document) = self.store.library.fits.get(id) else { return div().into_any_element() };
        let searching = !self.item_search.read(cx).value().trim().is_empty();
        v_flex().size_full().p_3().gap_2()
            .child(h_flex().w_full().gap_2()
                .child(div().flex_1().child(Input::new(&self.name)))
                .child(self.share_buttons(PackageRootKind::Fit, id, cx)))
            .child(h_flex().w_full().flex_wrap().gap_2()
                .child(heading(catalog::name(document.fit.ship.type_id)))
                .child(self.mode_button(document, cx))
                .child(self.record_button("character", document, cx))
                .child(self.record_button("damage", document, cx))
                .child(self.record_button("target", document, cx)))
            .child(Input::new(&self.item_search).cleanable(true))
            .child(if searching { self.found_list("", cx).into_any_element() } else { self.fitted(document, cx).into_any_element() })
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
            "damage" => ("承受伤害", &document.refs.damage_pattern_id, library.damage_patterns.values().map(|record| (record.id.clone(), record.name.clone())).collect()),
            _ => ("目标", &document.refs.target_profile_id, library.target_profiles.values().map(|record| (record.id.clone(), record.name.clone())).collect()),
        };
        let name = records.iter().find(|(id, _)| id == chosen).map_or("？", |(_, name)| name);
        let label = format!("{title}：{name}");
        let (id, chosen, main) = (document.id.clone(), chosen.clone(), cx.entity().downgrade());
        Button::new(which).xsmall().outline().dropdown_caret(true).label(label).dropdown_menu(move |menu, _, _| {
            records.iter().fold(menu.scrollable(true), |menu, (record, name)| {
                let (id, value) = (id.clone(), record.clone());
                choice(menu, &main, name.clone(), *record == chosen, move |this, _, cx| {
                    let value = value.clone();
                    this.store.edit_fit(&id, |document| match which {
                        "character" => document.refs.character_id = value,
                        "damage" => document.refs.damage_pattern_id = value,
                        _ => document.refs.target_profile_id = value,
                    });
                    this.changed(cx);
                })
            })
        })
    }

    fn fitted(&self, document: &FitDocument, cx: &mut Context<Self>) -> impl IntoElement {
        let fit = &document.fit;
        let id = document.id.as_str();
        let result = self.fit_result.as_ref().and_then(|result| result.as_ref().ok());
        let mut view = v_flex().w_full().gap_3().pr_3();
        for (slot, title, key) in RACKS {
            let modules: Vec<_> = fit.modules.iter().enumerate()
                .filter(|(_, module)| module.slot.clone().or_else(|| catalog::slot(module.type_id)).as_ref() == Some(&slot)).collect();
            let total = result.map_or(0.0, |result| stats::number(result, &format!("/resources/slots/{key}/total")));
            if modules.is_empty() && total == 0.0 {
                continue;
            }
            let over = result.is_some() && modules.len() as f64 > total;
            view = view.child(v_flex().w_full().gap_1()
                .child(heading(format!("{title}  {}/{total}", modules.len())).when(over, |title| title.text_color(cx.theme().danger)))
                .children(modules.into_iter().map(|(index, module)| self.module_row(id, index, module, cx).into_any_element())));
        }
        let section = |title: &'static str, rows: Vec<AnyElement>| (!rows.is_empty()).then(|| v_flex().w_full().gap_1().child(heading(title)).children(rows));
        let drones = fit.drones.iter().enumerate().map(|(index, drones)| {
            let (many, few) = (id.to_owned(), id.to_owned());
            item_row(("drone", index), drones.type_id, cx)
                .child("放出").child(self.stepper(("drone-active", index), drones.active, cx, move |this, up, cx| this.edit(&many, cx, |fit| {
                    let drones = &mut fit.drones[index];
                    drones.active = if up { (drones.active + 1).min(drones.quantity) } else { drones.active.saturating_sub(1) };
                })))
                .child("共").child(self.stepper(("drone-count", index), drones.quantity, cx, move |this, up, cx| this.edit(&few, cx, |fit| {
                    let drones = &mut fit.drones[index];
                    drones.quantity = if up { drones.quantity + 1 } else { drones.quantity.saturating_sub(1).max(1) };
                    drones.active = drones.active.min(drones.quantity);
                })))
                .child(self.remove_button(("drone-remove", index), id, cx, move |fit| { fit.drones.remove(index); })).into_any_element()
        }).collect();
        let fighters = fit.fighters.iter().enumerate().map(|(index, fighter)| {
            let own = id.to_owned();
            item_row(("fighter", index), fighter.type_id, cx).child(format!("{} 架", fighter.quantity))
                .child(Button::new(("fighter-active", index)).xsmall().outline().label(if fighter.active { "放出" } else { "舱内" })
                    .on_click(cx.listener(move |this, _, _, cx| this.edit(&own, cx, |fit| fit.fighters[index].active = !fit.fighters[index].active))))
                .child(self.remove_button(("fighter-remove", index), id, cx, move |fit| { fit.fighters.remove(index); })).into_any_element()
        }).collect();
        let cargo = fit.cargo.iter().enumerate().map(|(index, cargo)| {
            let own = id.to_owned();
            item_row(("cargo", index), cargo.type_id, cx)
                .child(self.stepper(("cargo-count", index), cargo.quantity, cx, move |this, up, cx| this.edit(&own, cx, |fit| {
                    let cargo = &mut fit.cargo[index];
                    cargo.quantity = if up { cargo.quantity + 1 } else { cargo.quantity.saturating_sub(1).max(1) };
                })))
                .child(self.remove_button(("cargo-remove", index), id, cx, move |fit| { fit.cargo.remove(index); })).into_any_element()
        }).collect();
        let implants = fit.implants.iter().enumerate().map(|(index, &implant)| item_row(("implant", index), implant, cx)
            .child(self.remove_button(("implant-remove", index), id, cx, move |fit| { fit.implants.remove(index); })).into_any_element()).collect();
        let boosters = fit.boosters.iter().enumerate().map(|(index, booster)| item_row(("booster", index), booster["type_id"].as_u64().unwrap_or(0), cx)
            .child(self.remove_button(("booster-remove", index), id, cx, move |fit| { fit.boosters.remove(index); })).into_any_element()).collect();
        view = view.children([section("无人机", drones), section("舰载机", fighters), section("货柜舱", cargo), section("植入体", implants), section("增效剂", boosters)].into_iter().flatten());
        div().id("fitted").w_full().flex_1().min_h_0().overflow_y_scrollbar().child(view)
    }

    fn module_row(&self, id: &str, index: usize, module: &FitModule, cx: &mut Context<Self>) -> impl IntoElement {
        let item = module.type_id;
        let state = module.state.clone().unwrap_or_else(|| catalog::default_state(item));
        let color = match state {
            ModState::Offline => cx.theme().muted_foreground,
            ModState::Online => cx.theme().blue,
            ModState::Active => cx.theme().success,
            ModState::Overheated => cx.theme().danger,
        };
        let main = cx.entity().downgrade();
        let state_menu = {
            let (id, main, now) = (id.to_owned(), main.clone(), state.clone());
            Button::new(("state", index)).xsmall().ghost().label(state_name(&state)).text_color(color).dropdown_menu(move |menu, _, _| {
                catalog::states(item).into_iter().fold(menu, |menu, state| {
                    let (id, checked) = (id.clone(), state == now);
                    choice(menu, &main, state_name(&state), checked, move |this, _, cx| this.edit(&id, cx, |fit| fit.modules[index].state = Some(state.clone())))
                })
            })
        };
        let charge = module.charge_type_id.as_ref().copied();
        let charge_menu = catalog::takes_charges(item).then(|| {
            let id = id.to_owned();
            Button::new(("charge", index)).xsmall().outline().dropdown_caret(true).label(charge.map_or("装弹药".to_owned(), catalog::name)).dropdown_menu(move |menu, _, _| {
                let own = id.clone();
                let menu = choice(menu.scrollable(true).max_h(px(420.)), &main, "不装弹药", charge.is_none(), move |this, _, cx| this.edit(&own, cx, |fit| model::load_charge(fit, index, None)));
                catalog::charges(item).into_iter().fold(menu, |menu, kind| {
                    let id = id.clone();
                    choice(menu, &main, catalog::name(kind), charge == Some(kind), move |this, _, cx| this.edit(&id, cx, |fit| model::load_charge(fit, index, Some(kind))))
                })
            })
        });
        let own = id.to_owned();
        h_flex().id(("module", index)).w_full().h(px(30.)).px_1().gap_2().rounded(px(4.)).hover(|row| row.bg(cx.theme().list_hover))
            .child(div().w(px(48.)).flex_none().child(state_menu))
            .child(div().flex_1().min_w_0().truncate().child(catalog::name(item)))
            .children(charge_menu)
            .child(Button::new(("again", index)).xsmall().ghost().icon(IconName::Plus).tooltip("再装一个").accessibility_label("再装一个")
                .on_click(cx.listener(move |this, _, _, cx| this.edit(&own, cx, |fit| {
                    let mut copy = fit.modules[index].clone();
                    copy.id = Some(model::new_id());
                    fit.modules.insert(index + 1, copy);
                }))))
            .child(self.remove_button(("module-remove", index), id, cx, move |fit| { fit.modules.remove(index); }))
    }

    fn remove_button(&self, name: (&'static str, usize), id: &str, cx: &mut Context<Self>, remove: impl Fn(&mut Fit) + 'static) -> AnyElement {
        let id = id.to_owned();
        Button::new(name).xsmall().ghost().icon(IconName::X).tooltip("拿掉").accessibility_label("拿掉")
            .on_click(cx.listener(move |this, _, _, cx| this.edit(&id, cx, |fit| remove(fit)))).into_any_element()
    }

    /// Minus, number, plus.
    pub(super) fn stepper(&self, name: (&'static str, usize), value: u64, cx: &mut Context<Self>, step: impl Fn(&mut Self, bool, &mut Context<Self>) + Clone + 'static) -> AnyElement {
        let less = step.clone();
        h_flex().id(name).gap_1()
            .child(Button::new("less").xsmall().ghost().icon(IconName::Minus).accessibility_label("少一个").on_click(cx.listener(move |this, _, _, cx| less(this, false, cx))))
            .child(div().min_w(px(22.)).text_center().child(value.to_string()))
            .child(Button::new("more").xsmall().ghost().icon(IconName::Plus).accessibility_label("多一个").on_click(cx.listener(move |this, _, _, cx| step(this, true, cx)))).into_any_element()
    }
}

fn item_row(id: (&'static str, usize), item: u64, cx: &App) -> Stateful<Div> {
    h_flex().id(id).w_full().h(px(30.)).px_1().gap_2().rounded(px(4.)).hover(|row| row.bg(cx.theme().list_hover))
        .child(div().flex_1().min_w_0().truncate().child(catalog::name(item)))
}
