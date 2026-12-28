//! A fleet and its opponent: who is there, who does what to whom, and how it ends.
use super::*;
use crate::fleet;
use exfa_format::{Group, GroupActor, GroupRelation, GroupRelationKind, GroupSide, PackageRootKind, Presence};
use gpui_kit::component::{input::Input, menu::DropdownMenu, scroll::ScrollableElement};

fn kinds() -> [(GroupRelationKind, &'static str); 3] {
    [(GroupRelationKind::Attack, t("attacks", "攻击")), (GroupRelationKind::Project, t("projects on", "投射到")), (GroupRelationKind::Command, t("command bursts to", "指挥加成给"))]
}

pub(super) fn label(actor: &GroupActor) -> String {
    actor.label.clone().unwrap_or_default()
}
pub(super) fn label_of(group: &Group, id: &str) -> String {
    group.actors.iter().find(|actor| actor.id == id).map_or(t("?", "？").to_owned(), label)
}

impl Main {
    pub(super) fn new_fleet(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let group = exfa_format::new_group(Some(t("New fleet", "新舰队")), None);
        let id = group.id.clone();
        self.store.put_group(group);
        self.place = None;
        self.library_open = Some(true);
        self.open_fleet(id, window, cx);
        self.changed(cx);
    }

    fn edit_fleet(&mut self, id: &str, cx: &mut Context<Self>, change: impl FnOnce(&mut Group)) {
        self.store.edit_group(id, change);
        self.changed(cx);
    }

    pub(super) fn add_ship(&mut self, key: &Key, side: GroupSide, window: &mut Window, cx: &mut Context<Self>) {
        let Some(id) = self.fleet.clone() else { return };
        let Some(mut group) = self.store.library.groups.get(&id).cloned() else { return };
        fleet::add_actor(&mut group, &self.store.library, key, side);
        self.store.put_group(group);
        self.changed(cx);
        self.list_distances(window, cx);
    }

    /// One distance field per relation of the open fleet.
    pub(super) fn list_distances(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(id) = &self.fleet else { return };
        let (group_id, relations) = (id.clone(), self.store.library.groups.get(id).map(|group| group.relations.clone()).unwrap_or_default());
        self.distances.retain(|id, _| relations.iter().any(|relation| relation.id == *id));
        for relation in relations.into_iter().filter(|relation| relation.kind != GroupRelationKind::Command) {
            if self.distances.contains_key(&relation.id) {
                continue;
            }
            let kilometres = relation.distance_m.as_ref().map(|metres| (metres / 1000.0).to_string()).unwrap_or_default();
            let input = cx.new(|cx| InputState::new(window, cx).default_value(kilometres).placeholder(t("Distance", "距离")));
            let (group_id, relation_id) = (group_id.clone(), relation.id.clone());
            cx.subscribe_in(&input, window, move |this, input, event: &InputEvent, window, cx| {
                if !matches!(event, InputEvent::Blur | InputEvent::PressEnter { .. }) {
                    return;
                }
                ime::cancel_composition(window);
                let text = input.read(cx).value().trim().to_owned();
                let distance = match text.parse::<f64>() {
                    Ok(kilometres) if kilometres.is_finite() && kilometres >= 0.0 => Presence::Value(kilometres * 1000.0),
                    _ if text.is_empty() => Presence::Missing,
                    _ => return this.tell(t("The distance has to be a number, in kilometres", "距离要写成数字，单位是公里"), true, cx),
                };
                let relation_id = relation_id.clone();
                let before = this.store.library.groups.get(&group_id).cloned();
                this.store.edit_group(&group_id, |group| for relation in group.relations.iter_mut().filter(|relation| relation.id == relation_id) {
                    relation.distance_m = distance.clone();
                });
                if before != this.store.library.groups.get(&group_id).cloned() {
                    this.changed(cx);
                }
            }).detach();
            self.distances.insert(relation.id, input);
        }
    }

    pub(super) fn fleet_view(&self, cx: &mut Context<Self>) -> AnyElement {
        let Some(group) = self.fleet.as_ref().and_then(|id| self.store.library.groups.get(id)) else {
            return h_flex().p(px(6.)).gap(px(6.)).child(muted(t("Choose a fleet in the library, or", "左边“配置”里点一支舰队，或者"))).child(mini("new-fleet-here", t("start a new one", "新建一支")).on_click(cx.listener(|this, _, window, cx| this.new_fleet(window, cx)))).into_any_element();
        };
        h_flex().size_full().items_start()
            .child(v_flex().flex_1().min_w_0().h_full()
                .child(h_flex().w_full().flex_none().gap(px(6.)).px(px(6.)).py(px(4.)).child(div().w(px(200.)).child(Input::new(self.line(What::FleetName)).xsmall()))
                    .child(div().flex_1().min_w_0().truncate().text_color(colors::dim()).child(t("Every fit in the library now has + Us and + Them", "左边每个配置后面有“+我方”“+对面”"))).child(self.share_buttons(PackageRootKind::Group, &group.id, cx)))
                .child(div().id("fleet-body").w_full().flex_1().min_h_0().overflow_y_scrollbar().child(v_flex().w_full().gap(px(6.)).px(px(6.)).pb(px(6.))
                    .child(h_flex().w_full().items_start().gap(px(6.))
                        .child(self.side_view(group, GroupSide::Friendly, t("Us", "我方"), cx))
                        .child(self.side_view(group, GroupSide::Hostile, t("Them", "对面"), cx)))
                    .child(self.relations_view(group, cx)))))
            .child(div().w(px(280.)).h_full().flex_none().border_l_1().border_color(colors::line()).child(self.fleet_results(group)))
            .into_any_element()
    }

    fn side_view(&self, group: &Group, side: GroupSide, title: &'static str, cx: &mut Context<Self>) -> impl IntoElement {
        let ships = self.fleet_result.as_ref().and_then(|result| result.as_ref().ok()).map(|result| result.ships.as_slice()).unwrap_or_default();
        let rows: Vec<_> = group.actors.iter().enumerate().filter(|(_, actor)| fleet::side(actor) == side).map(|(index, actor)| {
            let stats = ships.iter().find(|(id, _)| *id == actor.id).map(|(_, stats)| stats).filter(|stats| !stats.is_null());
            let number = |path: &str| stats.map_or("—".to_owned(), |stats| stats::text(stats::number(stats, path), 0));
            let ship = fleet::fit_of(&self.store.library, actor).map_or(0, |fit| fit.fit.ship.type_id);
            let (group_id, removed, actor_id) = (group.id.clone(), group.id.clone(), actor.id.clone());
            let open = fleet::key_of(actor);
            let variants = self.store.library.fits.get(&actor.fit_id).filter(|fit| !fit.variants.is_empty()).map(|fit| (fit, levels::keys(fit)));
            h_flex().id(("ship", index)).w_full().gap(px(5.)).py(px(2.)).child(picture(ship, 28., cx))
                .child(v_flex().flex_1().min_w_0().line_height(px(14.))
                    .child(clickable(("ship-open", index), label(actor)).truncate().hover(|style| style.text_color(colors::accent2())).child(label(actor))
                        .on_click(cx.listener(move |this, _, window, cx| this.open(open.clone(), window, cx))))
                    .children(variants.map(|(fit, keys)| self.variant_choice(group, index, fit, keys, cx)))
                    .child(h_flex().flex_wrap().gap_x(px(8.)).text_size(px(10.)).text_color(colors::muted()).children([
                        tf!("{} DPS", "伤害 {}", number("/offense/total/dps/total")), tf!("{} EHP", "血量 {}", number("/defense/ehp/total")),
                        format!("{} m/s", number("/navigation/max_velocity")), tf!("Sig {} m", "信号 {} m", number("/navigation/signature_radius"))])))
                .child(self.stepper(("ship-count", index), actor.count.unwrap_or(1.0) as u64, cx, move |this, up, cx| this.edit_fleet(&group_id, cx, |group| {
                    let count = group.actors[index].count.unwrap_or(1.0);
                    group.actors[index].count = Some(if up { count + 1.0 } else { (count - 1.0).max(1.0) });
                })))
                .child(mini(("ship-remove", index), "✕").on_click(cx.listener(move |this, _, _, cx| this.edit_fleet(&removed, cx, |group| fleet::remove_actor(group, &actor_id)))))
        }).collect();
        let empty = rows.is_empty();
        let color = side_color(side);
        v_flex().flex_1().min_w_0().px(px(6.)).py(px(4.)).rounded(px(3.)).bg(colors::panel2()).border_t_2().border_color(color)
            .child(div().text_color(color).font_weight(FontWeight::SEMIBOLD).child(title)).when(empty, |view| view.child(muted(t("No ships yet", "还没有船")))).children(rows)
    }

    /// Which one of the fit this ship flies.
    fn variant_choice(&self, group: &Group, index: usize, fit: &exfa_format::FitDocument, keys: Vec<Key>, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let (id, now, main) = (group.id.clone(), group.actors[index].variant_id.clone(), cx.entity().downgrade());
        let names: Vec<_> = keys.into_iter().map(|key| (levels::part_name(fit, key.variant.as_deref()).to_owned(), key)).collect();
        let label = names.iter().find(|(_, key)| key.variant == now).map_or(t("Missing variant", "变体不见了").to_owned(), |(name, _)| name.clone());
        Button::new(("ship-variant", index)).xsmall().ghost().dropdown_caret(true).label(label).dropdown_menu(move |menu, _, _| names.iter().fold(menu, |menu, (name, key)| {
            let (id, key) = (id.clone(), key.clone());
            choice(menu, &main, name.clone(), key.variant == now, move |this, _, cx| {
                let title = levels::title(&this.store.library, &key);
                let before = levels::title(&this.store.library, &Key { fit: key.fit.clone(), variant: this.store.library.groups.get(&id).and_then(|group| group.actors.get(index)?.variant_id.clone()) });
                this.edit_fleet(&id, cx, |group| {
                    let Some(actor) = group.actors.get_mut(index) else { return };
                    // A label the user wrote stays; the one it got from the fit follows.
                    if actor.label == before { actor.label = title; }
                    actor.variant_id = key.variant.clone();
                })
            })
        }))
    }

    fn relations_view(&self, group: &Group, cx: &mut Context<Self>) -> impl IntoElement {
        let id = group.id.clone();
        let main = cx.entity().downgrade();
        let actors: Vec<(String, String)> = group.actors.iter().map(|actor| (actor.id.clone(), label(actor))).collect();
        let adding = {
            let id = id.clone();
            Button::new("add-relation").xsmall().outline().dropdown_caret(true).label(t("Add", "加一条")).disabled(actors.len() < 2).dropdown_menu(move |menu, _, _| {
                // The first ship and a matching target; both can be changed in the line itself.
                kinds().iter().fold(menu, |menu, (kind, name)| {
                    let (id, kind) = (id.clone(), kind.clone());
                    choice(menu, &main, *name, false, move |this, window, cx| {
                        this.edit_fleet(&id, cx, |group| {
                            let source = group.actors[0].clone();
                            let (kind, wanted) = (kind.clone(), kind != GroupRelationKind::Command);
                            let target = group.actors.iter().skip(1).find(|actor| (fleet::side(actor) != fleet::side(&source)) == wanted).or(group.actors.get(1)).map(|actor| actor.id.clone());
                            fleet::add_relation(group, kind, &source.id, target.into_iter().collect());
                        });
                        this.list_distances(window, cx);
                    })
                })
            })
        };
        let two_sides = [GroupSide::Friendly, GroupSide::Hostile].iter().all(|side| group.actors.iter().any(|actor| fleet::side(actor) == *side));
        v_flex().w_full().gap(px(3.))
            .child(h_flex().gap(px(6.)).child(div().text_color(colors::accent()).font_weight(FontWeight::SEMIBOLD).child(t("Who does what to whom", "谁对谁做什么"))).child(adding)
                .child(Button::new("attack-each-other").xsmall().outline().label(t("Attack each other", "互相攻击")).tooltip(t("Both sides shoot at the first ship of the other", "双方都打对面的第一艘")).disabled(!two_sides)
                    .on_click(cx.listener(move |this, _, window, cx| { this.edit_fleet(&id, cx, fleet::attack_each_other); this.list_distances(window, cx); }))))
            .when(group.relations.is_empty(), |view| view.child(muted(t("Nothing yet. Add attacks, projected effects (webs, repairs, electronic warfare…) or command bursts and the result shows on the right.", "还没有。加上攻击、投射（网子、维修、电子战……）或指挥加成，右边就有结果。"))))
            .children(group.relations.iter().enumerate().map(|(index, relation)| self.relation_row(group, index, relation, &actors, cx).into_any_element()))
    }

    fn relation_row(&self, group: &Group, index: usize, relation: &GroupRelation, actors: &[(String, String)], cx: &mut Context<Self>) -> impl IntoElement {
        let main = cx.entity().downgrade();
        let id = group.id.clone();
        let on = relation.enabled != Some(false);
        let source = {
            let (id, main, actors, chosen) = (id.clone(), main.clone(), actors.to_vec(), relation.source.clone());
            Button::new(("source", index)).xsmall().outline().dropdown_caret(true).label(label_of(group, &relation.source)).dropdown_menu(move |menu, _, _| {
                actors.iter().fold(menu.scrollable(true), |menu, (actor, name)| {
                    let (id, value) = (id.clone(), actor.clone());
                    choice(menu, &main, name.clone(), *actor == chosen, move |this, _, cx| this.edit_fleet(&id, cx, |group| {
                        let relation = &mut group.relations[index];
                        relation.source = value.clone();
                        relation.source_item_ids.clear();
                    }))
                })
            })
        };
        let names = relation.targets.iter().map(|target| label_of(group, target)).collect::<Vec<_>>().join(t(", ", "、"));
        let targets = {
            let (id, main, actors, chosen) = (id.clone(), main.clone(), actors.to_vec(), relation.targets.clone());
            Button::new(("targets", index)).xsmall().outline().dropdown_caret(true).label(if names.is_empty() { t("Choose targets", "选目标").to_owned() } else { names }).dropdown_menu(move |menu, _, _| {
                actors.iter().fold(menu.scrollable(true), |menu, (actor, name)| {
                    let (id, value) = (id.clone(), actor.clone());
                    choice(menu, &main, name.clone(), chosen.contains(actor), move |this, _, cx| this.edit_fleet(&id, cx, |group| toggle(&mut group.relations[index].targets, &value)))
                })
            })
        };
        // Which modules, drones and fighters a projection uses; none chosen means all that can be projected.
        let items = (relation.kind == GroupRelationKind::Project).then(|| {
            let own = group.actors.iter().find(|actor| actor.id == relation.source).and_then(|actor| fleet::fit_of(&self.store.library, actor)).map(|fit| fleet::items(&fit)).unwrap_or_default();
            let chosen = relation.source_item_ids.clone();
            let label = if chosen.is_empty() { t("All modules", "全部装备").to_owned() } else { tf!("{} modules", "{} 件装备", chosen.len()) };
            let (id, main) = (id.clone(), main.clone());
            Button::new(("items", index)).xsmall().outline().dropdown_caret(true).label(label).dropdown_menu(move |menu, _, _| {
                let all = id.clone();
                let menu = choice(menu.scrollable(true), &main, t("Everything that can be projected", "全部能投射的"), chosen.is_empty(), move |this, _, cx| this.edit_fleet(&all, cx, |group| group.relations[index].source_item_ids.clear()));
                own.iter().fold(menu, |menu, (item, kind)| {
                    let (id, value) = (id.clone(), item.clone());
                    choice(menu, &main, catalog::name(*kind), chosen.contains(item), move |this, _, cx| this.edit_fleet(&id, cx, |group| toggle(&mut group.relations[index].source_item_ids, &value)))
                })
            })
        });
        let kind = kinds().iter().find(|(kind, _)| *kind == relation.kind).map_or("", |(_, name)| name);
        let (switched, removed) = (id.clone(), id);
        h_flex().id(("relation", index)).w_full().flex_wrap().gap(px(5.)).px(px(5.)).py(px(2.)).rounded(px(3.)).bg(colors::panel2()).when(!on, |row| row.opacity(0.5))
            .child(source).child(kind).child(targets).children(items)
            .children(self.distances.get(&relation.id).map(|input| h_flex().gap(px(3.)).child(div().w(px(56.)).child(Input::new(input).xsmall())).child("km")))
            .child(div().flex_1())
            .child(mini(("switch", index), if on { t("Off", "停用") } else { t("On", "启用") })
                .on_click(cx.listener(move |this, _, _, cx| this.edit_fleet(&switched, cx, |group| group.relations[index].enabled = Some(!on)))))
            .child(mini(("relation-remove", index), "✕")
                .on_click(cx.listener(move |this, _, _, cx| this.edit_fleet(&removed, cx, |group| { group.relations.remove(index); }))))
    }

    fn fleet_results(&self, group: &Group) -> AnyElement {
        let body = match &self.fleet_result {
            None => muted(t("Calculating…", "正在计算…")).p(px(6.)),
            Some(Err(problem)) => div().p(px(6.)).text_color(colors::bad()).child(tf!("Cannot be calculated: {problem}", "算不了：{problem}")),
            Some(Ok(result)) if result.summary.sides.is_empty() => muted(t("Once there are ships, this shows both sides and how the fight goes.", "放进船以后，这里是双方的合计和交火结果。")).p(px(6.)),
            Some(Ok(result)) => {
                let row = |title: String, value: String| h_flex().w_full().justify_between().gap(px(6.)).child(div().min_w_0().truncate().text_color(colors::muted()).child(title)).child(div().flex_none().child(value));
                v_flex().w_full()
                    .when(!result.notes.is_empty(), |view| view.child(section(t("Note", "注意"), None).text_color(colors::warn()).children(result.notes.iter().cloned())))
                    .children(result.summary.engagements.iter().map(|fight| section(tf!("On {}", "打 {}", label_of(group, &fight.target)), Some(outcome(fight)))
                        .children(fight.attackers.iter().map(|attacker| row(format!("{} ×{}", label_of(group, &attacker.source), attacker.amount),
                            attacker.dps.map_or("—".to_owned(), |dps| tf!("{}/s", "{}/秒", stats::text(dps * attacker.amount, 1))))))
                        .child(row(t("Applied DPS", "实际每秒伤害").to_owned(), stats::text(fight.dps, 1)))
                        .children(fight.repair.map(|repair| row(t("Its tank per second", "它每秒回血").to_owned(), stats::text(repair, 1))))))
                    .children(result.summary.sides.iter().map(|side| section(tf!("{} in total", "{}合计", side_name(side.side)), Some(tf!("Ships: {}", "{} 艘", side.ships)))
                        .child(row(t("DPS on paper", "每秒伤害（面板）").to_owned(), stats::text(side.dps, 0)))
                        .child(row(t("Volley on paper", "一轮齐射（面板）").to_owned(), stats::text(side.volley, 0)))
                        .child(row(t("EHP", "有效血量").to_owned(), stats::text(side.ehp, 0)))
                        .children(side.min_speed.map(|speed| row(t("Slowest ship", "最慢的船").to_owned(), format!("{} m/s", stats::text(speed, 0)))))
                        .children((!side.complete).then(|| div().text_color(colors::bad()).child(t("A ship could not be calculated and is left out", "有船算不了，合计里没有它"))))))
            }
        };
        div().id("fleet-results").size_full().overflow_y_scrollbar().child(body).into_any_element()
    }
}

pub(super) fn side_name(side: GroupSide) -> &'static str {
    if side == GroupSide::Friendly { t("Us", "我方") } else { t("Them", "对面") }
}
pub(super) fn side_color(side: GroupSide) -> Hsla {
    if side == GroupSide::Friendly { colors::info() } else { colors::bad() }
}

/// How a fight ends for the ship being shot at; an estimate.
pub(super) fn outcome(fight: &exfa_format::GroupEngagement) -> String {
    match (fight.holds, fight.time_to_kill_s) {
        (Some(true), _) => t("Holds", "打不动").to_owned(),
        (_, Some(seconds)) => tf!("Dies in about {}", "约 {} 被击毁", stats::duration(seconds)),
        _ => "—".to_owned(),
    }
}

fn toggle(list: &mut Vec<String>, value: &str) {
    match list.iter().position(|own| own == value) {
        Some(index) => { list.remove(index); }
        None => list.push(value.to_owned()),
    }
}
