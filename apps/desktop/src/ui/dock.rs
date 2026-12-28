//! Below the fit: what if, fits next to each other, graphs, and the fleet.
use super::*;
use crate::compare::{self, Metric, METRICS};
use gpui_kit::component::{menu::DropdownMenu, scroll::ScrollableElement};

const MOST_COMPARED: usize = 6;

impl Main {
    /// Calculates what the open tab of the dock needs, away from the screen. What it showed before stays until then.
    pub(super) fn calculate_dock(&mut self, cx: &mut Context<Self>) {
        self.dock_calculation = Task::ready(());
        if !self.dock_open {
            return;
        }
        let library = &self.store.library;
        match self.dock {
            Dock::Compare => {
                let Some(fit) = self.document() else { return self.scenarios.clear() };
                let mut scenarios = compare::scenarios(library, &fit, self.picked, self.preview, self.how, self.question);
                let requests = compare::requests(library, &scenarios);
                self.dock_calculation = cx.spawn(async move |this, cx| {
                    let scenarios = cx.background_executor().spawn(async move {
                        for (scenario, request) in scenarios.iter_mut().zip(requests) {
                            scenario.stats = Some(request.and_then(|request| stats::run(&request)));
                        }
                        scenarios
                    }).await;
                    let _ = this.update(cx, |this, cx| { this.scenarios = scenarios; cx.notify(); });
                });
            }
            Dock::Fits => {
                let requests: Vec<_> = self.columns().into_iter().map(|key| { let request = stats::request_of(library, &key); (key, request) }).collect();
                self.dock_calculation = cx.spawn(async move |this, cx| {
                    let results = cx.background_executor().spawn(async move {
                        requests.into_iter().map(|(key, request)| (key, request.and_then(|request| stats::run(&request)))).collect()
                    }).await;
                    let _ = this.update(cx, |this, cx| { this.compared_results = results; cx.notify(); });
                });
            }
            Dock::Graph => {
                let (graph, requests) = (self.graph, self.columns().iter().map(|key| stats::request_of(library, key)).collect::<Vec<_>>());
                self.dock_calculation = cx.spawn(async move |this, cx| {
                    let lines = cx.background_executor().spawn(async move { graph.lines(&requests) }).await;
                    let _ = this.update(cx, |this, cx| { this.lines = lines.into_iter().map(|line| line.map(Rc::from)).collect(); cx.notify(); });
                });
            }
            Dock::History => self.calculate_versions(cx),
            Dock::Fleet => {
                let Some(group) = self.fleet.as_ref().and_then(|id| library.groups.get(id)) else { return };
                let prepared = crate::fleet::prepare(library, group);
                self.dock_calculation = cx.spawn(async move |this, cx| {
                    let result = cx.background_executor().spawn(async move { prepared.and_then(|prepared| prepared.run()) }).await;
                    let _ = this.update(cx, |this, cx| { this.fleet_result = Some(result); cx.notify(); });
                });
            }
        }
    }

    /// The fits side by side: the open one first.
    fn columns(&self) -> Vec<Key> {
        let open = self.key();
        open.iter().chain(self.compared.iter().filter(|key| open.as_ref() != Some(key))).cloned().collect()
    }

    pub(super) fn show_dock(&mut self, dock: Dock, cx: &mut Context<Self>) {
        self.dock = dock;
        self.dock_open = true;
        self.lines.clear();
        self.calculate_dock(cx);
        cx.notify();
    }

    pub(super) fn ask(&mut self, question: Question, picked: Picked, cx: &mut Context<Self>) {
        self.question = question;
        self.picked = Some(picked);
        self.preview = None;
        self.show_dock(Dock::Compare, cx);
    }

    pub(super) fn compare_with(&mut self, keys: impl IntoIterator<Item = Key>, cx: &mut Context<Self>) {
        for key in keys {
            if !self.compared.contains(&key) && self.compared.len() < MOST_COMPARED {
                self.compared.push(key);
            }
        }
        let dock = if self.dock == Dock::Graph { Dock::Graph } else { Dock::Fits };
        self.show_dock(dock, cx);
    }

    pub(super) fn dock_view(&self, window: &Window, cx: &mut Context<Self>) -> impl IntoElement {
        let head = |id: &'static str, label: &'static str, dock: Dock, cx: &mut Context<Self>| tab(id, label, self.dock_open && self.dock == dock)
            .on_click(cx.listener(move |this, _, _, cx| this.show_dock(dock, cx)));
        v_flex().w_full().when(self.dock_open, |view| view.size_full()).bg(colors::panel()).border_t_1().border_color(colors::line())
            .child(h_flex().w_full().flex_none().border_b_1().border_color(colors::line()).pr(px(5.))
                .child(head("dock-compare", t("What if", "对比栏"), Dock::Compare, cx)).child(head("dock-fits", t("Compare fits", "配置对比"), Dock::Fits, cx))
                .child(head("dock-graph", t("Graphs", "图表"), Dock::Graph, cx)).child(head("dock-fleet", t("Fleet", "舰队"), Dock::Fleet, cx)).child(head("dock-history", t("Versions", "历史版本"), Dock::History, cx)).child(div().flex_1())
                .child(mini("dock-toggle", if self.dock_open { t("Hide ▾", "收起 ▾") } else { t("Show ▴", "展开 ▴") }).on_click(cx.listener(|this, _, _, cx| {
                    this.dock_open = !this.dock_open;
                    this.calculate_dock(cx);
                    cx.notify();
                }))))
            .when(self.dock_open, |view| view.child(div().flex_1().min_h_0().w_full().child(match self.dock {
                Dock::Compare => self.compare_view(cx).into_any_element(),
                Dock::Fits => self.fits_view(cx).into_any_element(),
                Dock::Graph => self.graph_view(cx).into_any_element(),
                Dock::Fleet => self.fleet_view(cx),
                Dock::History => self.history_view(window, cx).into_any_element(),
            })))
    }

    fn compare_view(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let question = |id: &'static str, label: &'static str, question: Question, cx: &mut Context<Self>| choice_button(id, label, self.question == question)
            .on_click(cx.listener(move |this, _, _, cx| { this.question = question; this.calculate_dock(cx); cx.notify(); }));
        let item = self.preview.or_else(|| model::item_at(&self.document()?.fit, self.picked?));
        let metrics = compare::columns(item.map_or(catalog::Role::General, catalog::role));
        let base = self.fit_result.as_ref().and_then(|result| result.as_ref().ok());
        let module = self.picked.filter(|picked| picked.list == model::List::Module).map(|picked| picked.index);
        let hint = match (self.question, self.picked, self.scenarios.is_empty()) {
            (_, _, false) => None,
            (Question::Variations, None, _) => Some(t("Click a module to see the numbers with every other version of it. One click on a market item previews it here too.", "点一件装备，这里列出它的其他版本换上去以后的数值。单击市场里的物品也会先在这里预览。")),
            (Question::Alternatives, ..) => Some(t("Nothing here has an alternative yet. Right-click an item of the fit to add one, or use + Alt next to its variations.", "还没有写可替代的装备。在装备上点右键添加，或者在“其他版本”里点“+可替代”。")),
            (Question::Charges, _, _) => Some(t("Click a module that uses ammo to see the numbers with every charge.", "点一件用弹药的装备，这里列出每种弹药的数值。")),
            _ => Some(t("Nothing else to compare", "没有别的可以比")),
        };
        const NAME: f32 = 280.;
        const NUMBER: f32 = 100.;
        v_flex().size_full()
            .child(h_flex().w_full().flex_none().gap(px(3.)).px(px(6.)).py(px(4.))
                .child(question("ask-variations", t("Variations", "其他版本"), Question::Variations, cx)).child(question("ask-alternatives", t("Alternatives", "可替代"), Question::Alternatives, cx)).child(question("ask-charges", t("Ammo", "弹药"), Question::Charges, cx))
                .child(question("ask-offline", t("Switch one off", "关掉一件"), Question::Offline, cx)).child(question("ask-characters", t("Other skills", "换技能"), Question::Characters, cx))
                .children(item.map(|item| div().ml(px(8.)).text_color(colors::muted()).truncate().child(catalog::name(item)))))
            .children(hint.map(|hint| muted(hint).px(px(6.))))
            .child(div().id("scenarios").flex_1().min_h_0().w_full().overflow_scrollbar().child(v_flex().min_w_full()
                .when(!self.scenarios.is_empty(), |view| view.child(h_flex().h(px(20.)).px(px(6.)).gap(px(4.)).text_color(colors::muted()).border_b_1().border_color(colors::line())
                    .child(div().w(px(NAME)).flex_none().child(t("With", "换成"))).children(metrics.iter().map(|metric| number_cell(NUMBER, metric.label()))))
                    .children(base.map(|base| h_flex().h(px(21.)).px(px(6.)).gap(px(4.)).text_color(colors::accent2()).child(div().w(px(NAME)).flex_none().child(t("Now", "现在")))
                        .children(metrics.iter().map(|metric| number_cell(NUMBER, metric.value(base, module).map_or("—".to_owned(), |value| metric.text(value))))))))
                .children(self.scenarios.iter().enumerate().map(|(index, scenario)| {
                    let stats = scenario.stats.as_ref().and_then(|stats| stats.as_ref().ok());
                    let item = scenario.item;
                    let can_be_alternative = self.question == Question::Variations && self.preview.is_none() && self.picked.is_some();
                    let broken = stats.zip(base).is_some_and(|(stats, base)| stats["violations"].as_array().map_or(0, Vec::len) > base["violations"].as_array().map_or(0, Vec::len));
                    h_flex().id(("scenario", index)).h(px(21.)).px(px(6.)).gap(px(4.)).hover(|row| row.bg(colors::hover()))
                        .child(h_flex().w(px(NAME)).flex_none().gap(px(4.)).child(picture(scenario.item, 16., cx))
                            .child(line(("scenario-name", index), scenario.name.clone()).flex_1().when(broken, |name| name.text_color(colors::bad()))).children(meta_mark(scenario.item))
                            .child(mini(("apply", index), t("Apply", "应用")).on_click(cx.listener(move |this, _, _, cx| this.apply(index, cx))))
                            .when(can_be_alternative, |view| view.child(mini(("scenario-alternative", index), t("+ Alt", "+可替代")).on_click(cx.listener(move |this, _, _, cx| if let Some(picked) = this.picked {
                                this.add_option(picked, item, cx);
                            })))))
                        .children(metrics.iter().map(|metric| div().flex_none().w(px(NUMBER)).overflow_hidden().child(changed(metric, stats.and_then(|stats| metric.value(stats, scenario.module)), base.and_then(|base| metric.value(base, module))))))
                }))))
    }

    /// Takes over a version from the comparison.
    fn apply(&mut self, index: usize, cx: &mut Context<Self>) {
        let Some(scenario) = self.scenarios.get(index) else { return };
        let (name, fit) = (scenario.name.clone(), scenario.fit.clone());
        let Some(key) = self.key().filter(|key| key.fit == fit.id) else { return };
        self.store.edit(&key, |document| { document.fit = fit.fit; document.refs = fit.refs; });
        self.preview = None;
        self.tell(tf!("Applied: {name}", "用上了：{name}"), false, cx);
        self.changed(cx);
    }

    /// The fits being compared, and a button for one more.
    fn compared_bar(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let library = &self.store.library;
        let main = cx.entity().downgrade();
        let (columns, open) = (self.columns(), self.key());
        let mut others: Vec<_> = library.fits.values().flat_map(levels::keys).filter(|key| !columns.contains(key)).filter_map(|key| {
            let ship = levels::loadout(library, &key)?.fit.ship.type_id;
            Some((self.fit.as_ref() != Some(&key.fit), format!("{} · {}", levels::title(library, &key)?, catalog::name(ship)), key))
        }).collect();
        // What belongs to the open fit comes first.
        others.sort();
        h_flex().gap(px(4.)).flex_wrap()
            .children(self.compared.iter().filter(|key| open.as_ref() != Some(key)).enumerate().map(|(index, key)| {
                let (own, name) = (key.clone(), levels::title(library, key).unwrap_or_default());
                mini(("compared", index), format!("{name} ✕")).on_click(cx.listener(move |this, _, _, cx| { this.compared.retain(|key| *key != own); this.show_dock(this.dock, cx); }))
            }))
            .child(Button::new("compare-more").xsmall().outline().dropdown_caret(true).label(t("Add a fit", "加一个配置")).disabled(others.is_empty()).dropdown_menu(move |menu, _, _| {
                others.iter().fold(menu.scrollable(true).max_h(px(420.)), |menu, (_, name, key)| {
                    let key = key.clone();
                    choice(menu, &main, name.clone(), false, move |this, _, cx| this.compare_with([key.clone()], cx))
                })
            }))
    }

    fn fits_view(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let keys = self.columns();
        let heads: Vec<_> = keys.iter().map(|key| Head::of(&self.store.library, key)).collect();
        let results: Vec<_> = keys.iter().map(|key| self.compared_results.get(key).and_then(|result| result.as_ref().ok())).collect();
        v_flex().size_full().child(div().px(px(6.)).py(px(4.)).child(self.compared_bar(cx)))
            .child(div().id("compared").flex_1().min_h_0().w_full().overflow_scrollbar().child(comparison(&heads, &results, &METRICS.iter().collect::<Vec<_>>(), false, cx)))
    }

    fn graph_view(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let library = &self.store.library;
        let curves = self.columns().iter().zip(&self.lines).enumerate().filter_map(|(index, (key, line))| Some(Curve {
            name: levels::title(library, key)?.into(), color: colors::series(index), points: line.clone()?,
        })).collect::<Vec<_>>();
        let empty = curves.is_empty() && !self.lines.is_empty();
        v_flex().size_full().px(px(6.)).py(px(4.)).gap(px(5.))
            .child(h_flex().w_full().flex_none().gap(px(4.)).children(Graph::ALL.into_iter().enumerate().map(|(index, graph)| choice_button(("graph", index), graph.title(), self.graph == graph)
                .on_click(cx.listener(move |this, _, _, cx| { this.graph = graph; this.show_dock(Dock::Graph, cx); })))).child(div().w(px(10.))).child(self.compared_bar(cx)))
            .when(empty, |view| view.child(muted(t("There is no such graph for this fit", "这个配置画不出这种图"))))
            .when(!curves.is_empty(), |view| view.child(div().flex_1().min_h_0().w_full().child(chart(curves, self.graph.units(), cx))))
    }
}

/// A number with its distance from the present one, green when better.
pub(super) fn changed(metric: &Metric, value: Option<f64>, base: Option<f64>) -> Div {
    let Some(value) = value else { return div().text_right().text_color(colors::dim()).child("—") };
    let better = base.and_then(|base| metric.beats(value, base));
    let delta = base.filter(|_| better.is_some()).map(|base| format!("{}{}", if value > base { "+" } else { "−" }, metric.text((value - base).abs())));
    let color = match better { Some(true) => colors::ok(), Some(false) => colors::bad(), None => colors::fg() };
    h_flex().justify_end().gap(px(4.)).child(metric.text(value)).children(delta.map(|delta| div().text_size(px(10.)).text_color(color).child(delta)))
}

/// The head of a column.
pub(super) struct Head {
    pub name: String,
    pub ship: u64,
    pub recommended: bool,
}

impl Head {
    pub fn of(library: &exfa_format::Library, key: &Key) -> Self {
        Self { name: levels::title(library, key).unwrap_or_default(), ship: levels::loadout(library, key).map_or(0, |open| open.fit.ship.type_id), recommended: false }
    }
}

/// Fits as columns, numbers as rows, the best of each row marked. Used by both modes; `large` is for reading from further away.
pub(super) fn comparison(heads: &[Head], results: &[Option<&Value>], metrics: &[&'static Metric], large: bool, cx: &App) -> Div {
    let (title, width, height) = if large { (150., 190., 34.) } else { (110., 140., 19.) };
    let cell = move || div().map(|cell| if large { cell.flex_1().min_w(px(width)) } else { cell.w(px(width)).flex_none() });
    v_flex().min_w_full().pb(px(6.))
        .child(h_flex().px(px(6.)).py(px(4.)).border_b_1().border_color(colors::line()).child(div().w(px(title)).flex_none())
            .children(heads.iter().enumerate().map(|(index, head)| {
                cell().px(px(6.)).child(h_flex().gap(px(6.)).child(picture(head.ship, if large { 48. } else { 24. }, cx))
                    .child(v_flex().flex_1().min_w_0().child(div().truncate().font_weight(FontWeight::SEMIBOLD).text_color(colors::series(index)).child(head.name.clone()))
                        .child(div().truncate().text_color(colors::muted()).child(if head.recommended { t("★ Recommended", "★ 推荐").to_owned() } else { catalog::name(head.ship) }))))
            })))
        .children(metrics.iter().enumerate().filter_map(|(row, metric)| {
            let values: Vec<_> = results.iter().map(|result| metric.value((*result)?, None)).collect();
            if values.iter().all(|value| value.is_none_or(|value| value == 0.0)) {
                return None;
            }
            let best = crate::show::best(metric, &values);
            let top = values.iter().flatten().fold(0.0, |top: f64, value| top.max(value.abs()));
            Some(h_flex().px(px(6.)).h(px(height)).when(row % 2 == 1, |view| view.bg(colors::hover()))
                .child(div().w(px(title)).flex_none().text_color(colors::muted()).child(metric.label()))
                .children(values.into_iter().enumerate().map(|(index, value)| cell().relative().h_full().px(px(6.)).flex().items_center()
                    .when(large && top > 0.0, |view| view.child(div().absolute().left(px(6.)).right(px(18.)).bottom(px(3.)).h(px(3.))
                        .child(div().h_full().rounded(px(1.)).bg(colors::series(index).opacity(0.55)).w(relative((value.unwrap_or(0.0).abs() / top) as f32)))))
                    .child(div().when(best == Some(index), |view| view.text_color(colors::ok()).font_weight(FontWeight::BOLD))
                        .child(value.map_or("—".to_owned(), |value| format!("{} {}", metric.text(value), metric.unit()).trim().to_owned()))))))
        }))
}
