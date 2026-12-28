//! A fleet and its opponent: who is there, who does what to whom, and how it ends.
use super::{results::row, *};
use crate::fleet;
use exfa_format::{Group, GroupActor, GroupRelation, GroupRelationKind, GroupSide, PackageRootKind, Presence};
use gpui_kit::component::{input::Input, menu::DropdownMenu, scroll::ScrollableElement};

const KINDS: [(GroupRelationKind, &str); 3] = [(GroupRelationKind::Attack, "攻击"), (GroupRelationKind::Project, "投射到"), (GroupRelationKind::Command, "指挥加成给")];

fn label(actor: &GroupActor) -> String {
    actor.label.clone().unwrap_or_default()
}
fn label_of(group: &Group, id: &str) -> String {
    group.actors.iter().find(|actor| actor.id == id).map_or("？".to_owned(), label)
}

impl Main {
    pub(super) fn new_fleet(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let group = exfa_format::new_group(Some("新舰队"), None);
        let id = group.id.clone();
        self.store.put_group(group);
        self.fleets_shown = false;
        self.show(Open::Fleet(id), window, cx);
        self.changed(cx);
    }

    fn edit_fleet(&mut self, id: &str, cx: &mut Context<Self>, change: impl FnOnce(&mut Group)) {
        self.store.edit_group(id, change);
        self.changed(cx);
    }

    pub(super) fn add_ship(&mut self, fit: &str, side: GroupSide, window: &mut Window, cx: &mut Context<Self>) {
        let Open::Fleet(id) = self.open.clone() else { return };
        let Some(mut group) = self.store.library.groups.get(&id).cloned() else { return };
        fleet::add_actor(&mut group, &self.store.library, fit, side);
        self.store.put_group(group);
        self.changed(cx);
        self.list_distances(window, cx);
    }

    /// One distance field per relation of the open fleet.
    pub(super) fn list_distances(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Open::Fleet(id) = &self.open else { return };
        let (group_id, relations) = (id.clone(), self.store.library.groups.get(id).map(|group| group.relations.clone()).unwrap_or_default());
        self.distances.retain(|id, _| relations.iter().any(|relation| relation.id == *id));
        for relation in relations.into_iter().filter(|relation| relation.kind != GroupRelationKind::Command) {
            if self.distances.contains_key(&relation.id) {
                continue;
            }
            let kilometres = relation.distance_m.as_ref().map(|metres| (metres / 1000.0).to_string()).unwrap_or_default();
            let input = cx.new(|cx| InputState::new(window, cx).default_value(kilometres).placeholder("距离"));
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
                    _ => return this.tell("距离要写成数字，单位是公里", true, cx),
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

    pub(super) fn fleet_view(&self, id: &str, cx: &mut Context<Self>) -> impl IntoElement {
        let Some(group) = self.store.library.groups.get(id) else { return div().into_any_element() };
        v_flex().size_full().p_3().gap_3()
            .child(h_flex().w_full().gap_2().child(div().flex_1().child(Input::new(&self.name)))
                .child(self.share_buttons(PackageRootKind::Group, id, cx))
                .child(Button::new("close-fleet").small().icon(IconName::X).label("关掉").on_click(cx.listener(|this, _, window, cx| this.show(Open::Nothing, window, cx)))))
            .child(hint("在左边的配置上点“+我方”或“+对面”，把船放进来。", cx))
            .child(div().id("fleet-body").w_full().flex_1().min_h_0().overflow_y_scrollbar().child(v_flex().w_full().gap_4().pr_3()
                .child(h_flex().w_full().items_start().gap_3()
                    .child(self.side_view(group, GroupSide::Friendly, "我方", cx))
                    .child(self.side_view(group, GroupSide::Hostile, "对面", cx)))
                .child(self.relations_view(group, cx))))
            .into_any_element()
    }

    fn side_view(&self, group: &Group, side: GroupSide, title: &'static str, cx: &mut Context<Self>) -> impl IntoElement {
        let ships = self.fleet_result.as_ref().and_then(|result| result.as_ref().ok()).map(|result| result.ships.as_slice()).unwrap_or_default();
        let muted = cx.theme().muted_foreground;
        let rows: Vec<_> = group.actors.iter().enumerate().filter(|(_, actor)| fleet::side(actor) == side).map(|(index, actor)| {
            let stats = ships.iter().find(|(id, _)| *id == actor.id).map(|(_, stats)| stats);
            let numbers = stats.filter(|stats| !stats.is_null()).map_or("—".to_owned(), |stats| format!("伤害 {}/秒 · 血量 {} · {} 米/秒",
                stats::text(stats::number(stats, "/offense/total/dps/total"), 0), stats::text(stats::number(stats, "/defense/ehp/total"), 0),
                stats::text(stats::number(stats, "/navigation/max_velocity"), 0)));
            let (group_id, removed, actor_id) = (group.id.clone(), group.id.clone(), actor.id.clone());
            h_flex().id(("ship", index)).w_full().py_1().gap_1()
                .child(v_flex().flex_1().min_w_0().child(div().truncate().child(label(actor))).child(div().text_xs().text_color(muted).truncate().child(numbers)))
                .child(self.stepper(("ship-count", index), actor.count.unwrap_or(1.0) as u64, cx, move |this, up, cx| this.edit_fleet(&group_id, cx, |group| {
                    let count = group.actors[index].count.unwrap_or(1.0);
                    group.actors[index].count = Some(if up { count + 1.0 } else { (count - 1.0).max(1.0) });
                })))
                .child(Button::new(("ship-remove", index)).xsmall().ghost().icon(IconName::X).accessibility_label("移出舰队")
                    .on_click(cx.listener(move |this, _, _, cx| this.edit_fleet(&removed, cx, |group| fleet::remove_actor(group, &actor_id)))))
        }).collect();
        let empty = rows.is_empty();
        v_flex().flex_1().min_w_0().p_2().gap_1().rounded(px(6.)).border_1().border_color(cx.theme().border)
            .child(heading(title)).when(empty, |view| view.child(hint("还没有船", cx))).children(rows)
    }

    fn relations_view(&self, group: &Group, cx: &mut Context<Self>) -> impl IntoElement {
        let id = group.id.clone();
        let main = cx.entity().downgrade();
        let actors: Vec<(String, String)> = group.actors.iter().map(|actor| (actor.id.clone(), label(actor))).collect();
        let adding = {
            let id = id.clone();
            Button::new("add-relation").small().icon(IconName::Plus).label("加一条").disabled(actors.len() < 2).dropdown_menu(move |menu, _, _| {
                // The first ship and a matching target; both can be changed in the line itself.
                KINDS.iter().fold(menu, |menu, (kind, name)| {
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
        v_flex().w_full().gap_2()
            .child(h_flex().gap_2().child(heading("谁对谁做什么")).child(adding)
                .child(Button::new("attack-each-other").small().label("互相攻击").tooltip("双方都打对面的第一艘").disabled(!two_sides)
                    .on_click(cx.listener(move |this, _, window, cx| { this.edit_fleet(&id, cx, fleet::attack_each_other); this.list_distances(window, cx); }))))
            .when(group.relations.is_empty(), |view| view.child(hint("还没有。加上攻击、投射（网子、维修、电子战……）或指挥加成，右边就有结果。", cx)))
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
        let names = relation.targets.iter().map(|target| label_of(group, target)).collect::<Vec<_>>().join("、");
        let targets = {
            let (id, main, actors, chosen) = (id.clone(), main.clone(), actors.to_vec(), relation.targets.clone());
            Button::new(("targets", index)).xsmall().outline().dropdown_caret(true).label(if names.is_empty() { "选目标".to_owned() } else { names }).dropdown_menu(move |menu, _, _| {
                actors.iter().fold(menu.scrollable(true), |menu, (actor, name)| {
                    let (id, value) = (id.clone(), actor.clone());
                    choice(menu, &main, name.clone(), chosen.contains(actor), move |this, _, cx| this.edit_fleet(&id, cx, |group| toggle(&mut group.relations[index].targets, &value)))
                })
            })
        };
        // Which modules, drones and fighters a projection uses; none chosen means all that can be projected.
        let items = (relation.kind == GroupRelationKind::Project).then(|| {
            let own: Vec<(String, u64)> = group.actors.iter().find(|actor| actor.id == relation.source).and_then(|actor| self.store.library.fits.get(&actor.fit_id)).map(|document| {
                let fit = &document.fit;
                fit.modules.iter().filter(|module| catalog::states(module.type_id).len() > 2).filter_map(|module| Some((module.id.clone()?, module.type_id)))
                    .chain(fit.drones.iter().filter_map(|drones| Some((drones.id.clone()?, drones.type_id))))
                    .chain(fit.fighters.iter().filter_map(|fighter| Some((fighter.id.clone()?, fighter.type_id)))).collect()
            }).unwrap_or_default();
            let chosen = relation.source_item_ids.clone();
            let label = if chosen.is_empty() { "全部装备".to_owned() } else { format!("{} 件装备", chosen.len()) };
            let (id, main) = (id.clone(), main.clone());
            Button::new(("items", index)).xsmall().outline().dropdown_caret(true).label(label).dropdown_menu(move |menu, _, _| {
                let all = id.clone();
                let menu = choice(menu.scrollable(true), &main, "全部能投射的", chosen.is_empty(), move |this, _, cx| this.edit_fleet(&all, cx, |group| group.relations[index].source_item_ids.clear()));
                own.iter().fold(menu, |menu, (item, kind)| {
                    let (id, value) = (id.clone(), item.clone());
                    choice(menu, &main, catalog::name(*kind), chosen.contains(item), move |this, _, cx| this.edit_fleet(&id, cx, |group| toggle(&mut group.relations[index].source_item_ids, &value)))
                })
            })
        });
        let kind = KINDS.iter().find(|(kind, _)| *kind == relation.kind).map_or("", |(_, name)| name);
        let (switched, removed) = (id.clone(), id);
        h_flex().id(("relation", index)).w_full().flex_wrap().gap_2().p_2().rounded(px(6.)).border_1().border_color(cx.theme().border).when(!on, |row| row.opacity(0.5))
            .child(source).child(kind).child(targets).children(items)
            .children(self.distances.get(&relation.id).map(|input| h_flex().gap_1().child(div().w(px(72.)).child(Input::new(input).xsmall())).child("公里")))
            .child(div().flex_1())
            .child(Button::new(("switch", index)).xsmall().ghost().label(if on { "停用" } else { "启用" })
                .on_click(cx.listener(move |this, _, _, cx| this.edit_fleet(&switched, cx, |group| group.relations[index].enabled = Some(!on)))))
            .child(Button::new(("relation-remove", index)).xsmall().ghost().icon(IconName::X).accessibility_label("删掉这条")
                .on_click(cx.listener(move |this, _, _, cx| this.edit_fleet(&removed, cx, |group| { group.relations.remove(index); }))))
    }

    pub(super) fn fleet_results(&self, id: &str, cx: &mut Context<Self>) -> impl IntoElement {
        let Some(group) = self.store.library.groups.get(id) else { return div().into_any_element() };
        let body = match &self.fleet_result {
            None => hint("正在计算…", cx),
            Some(Err(problem)) => div().text_color(cx.theme().danger).child(format!("算不了：{problem}")),
            Some(Ok(result)) if result.summary.sides.is_empty() => hint("放进船以后，这里是双方的合计和交火结果。", cx),
            Some(Ok(result)) => v_flex().w_full().gap_4()
                .when(!result.notes.is_empty(), |view| view.child(v_flex().gap_1().p_2().rounded(px(4.)).border_1().border_color(cx.theme().warning).children(result.notes.iter().cloned())))
                .children(result.summary.sides.iter().map(|side| v_flex().w_full().gap_1()
                    .child(heading(if side.side == GroupSide::Friendly { "我方合计" } else { "对面合计" }))
                    .child(row("船", side.ships.to_string(), cx))
                    .child(row("每秒伤害（面板）", stats::text(side.dps, 0), cx))
                    .child(row("一轮齐射（面板）", stats::text(side.volley, 0), cx))
                    .child(row("有效血量", stats::text(side.ehp, 0), cx))
                    .children(side.min_speed.map(|speed| row("最慢的船", format!("{} 米/秒", stats::text(speed, 0)), cx)))
                    .children((!side.complete).then(|| div().text_color(cx.theme().danger).child("有船算不了，合计里没有它")))))
                .children(result.summary.engagements.iter().map(|fight| {
                    let end = match (fight.holds, fight.time_to_kill_s) {
                        (Some(true), _) => "打不动".to_owned(),
                        (_, Some(seconds)) => format!("约 {} 秒被击毁", stats::text(seconds, 0)),
                        _ => "—".to_owned(),
                    };
                    v_flex().w_full().gap_1().child(heading(format!("打 {}", label_of(group, &fight.target))))
                        .children(fight.attackers.iter().map(|attacker| row(format!("{} ×{}", label_of(group, &attacker.source), attacker.amount),
                            attacker.dps.map_or("—".to_owned(), |dps| format!("{}/秒", stats::text(dps * attacker.amount, 1))), cx)))
                        .child(row("实际每秒伤害", stats::text(fight.dps, 1), cx))
                        .children(fight.repair.map(|repair| row("它每秒回血", stats::text(repair, 1), cx)))
                        .child(row("结果（估算）", end, cx))
                })),
        };
        div().id("fleet-results").size_full().overflow_y_scrollbar().child(div().p_3().pr_4().child(body)).into_any_element()
    }
}

fn toggle(list: &mut Vec<String>, value: &str) {
    match list.iter().position(|own| own == value) {
        Some(index) => { list.remove(index); }
        None => list.push(value.to_owned()),
    }
}
