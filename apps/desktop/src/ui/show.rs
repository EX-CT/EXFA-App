//! The show: one page of an agent, large and calm. Text and fits are the agent's, the numbers are the engine's.
use super::{dock::{comparison, Head}, fit::racks, fleet::{label, label_of, outcome, side_color, side_name}, results::{capacitor, layers}, *};
use crate::{compare, show::{self, Block, Page, Results}};
use exfa_format::{FitDocument, Group, GroupSide, ModState};
use gpui_kit::component::{scroll::ScrollableElement, text::TextView};
use std::sync::Arc;

pub struct Shown {
    pub page: Arc<Page>,
    /// None while the engine is still at it.
    pub results: Option<Results>,
    /// Graph lines by block, ready to draw.
    lines: HashMap<usize, Lines>,
}

const WIDTH: f32 = 1180.;

impl Main {
    /// Looks whether an agent wrote a new page. It opens by itself unless the user is working in the window right now.
    pub(super) fn look_for_page(&mut self, cx: &mut Context<Self>) {
        let time = show::written(self.store.path());
        if time == self.page_time {
            return;
        }
        let first = self.page_time.is_none() && self.page.is_none();
        self.page_time = time;
        let Some(time) = time else { return };
        self.load_page(cx);
        // A page from long ago is only kept at hand when the app starts.
        let old = first && time.elapsed().is_ok_and(|age| age > Duration::from_secs(120));
        if old || self.mode == Mode::Show {
            return cx.notify();
        }
        let working = self.window.update(cx, |_, window, _| window.is_window_active()).unwrap_or(false);
        if working {
            self.page_new = true;
            self.tell(t("There is a new page to see: click Show at the top left", "有新的展示内容，点左上角“展示”看"), false, cx);
        } else {
            self.switch(Mode::Show, cx);
        }
    }

    pub(super) fn load_page(&mut self, cx: &mut Context<Self>) {
        let folder = self.store.path().to_owned();
        let page = std::fs::read_to_string(show::file(&folder)).map_err(|error| error.to_string()).and_then(|text| show::read(&text, &self.store.library));
        let page = Arc::new(page.unwrap_or_else(|problem| Page { id: None, title: t("This page cannot be shown", "这一页显示不了").to_owned(), text: String::new(), library: Default::default(), blocks: vec![Block::Problem(problem)] }));
        self.page = Some(Shown { page: page.clone(), results: None, lines: HashMap::new() });
        self.page_calculation = cx.spawn(async move |this, cx| {
            let results = cx.background_executor().spawn(async move {
                let results = page.calculate();
                show::answer(&folder, page.id.as_deref(), &page.problems(&results));
                results
            }).await;
            let _ = this.update(cx, |this, cx| {
                if let Some(shown) = &mut this.page {
                    shown.lines = results.graphs.iter().map(|(block, lines)| (*block, lines.iter().map(|line| line.clone().map(Rc::from)).collect())).collect();
                    shown.results = Some(results);
                }
                cx.notify();
            });
        });
    }

    pub(super) fn show_view(&self, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let Some(shown) = &self.page else {
            return v_flex().flex_1().w_full().items_center().justify_center().gap(px(10.)).text_size(px(15.)).child(t("Nothing to show yet", "还没有展示内容"))
                .child(muted(t("Let an agent use the show tool, or write a page to this file. It appears here at once:", "让 agent 用 show 工具，或者把内容写进这个文件，就会马上出现在这里：")).text_size(px(13.)))
                .child(div().text_size(px(13.)).text_color(colors::accent2()).child(show::file(self.store.path()).display().to_string())).into_any_element();
        };
        let page = &shown.page;
        let blocks = page.blocks.iter().enumerate().map(|(index, block)| match block {
            Block::Text(text) => prose(("text", index), text),
            Block::Problem(problem) => card().border_color(colors::bad()).text_color(colors::bad()).child(problem.clone()).into_any_element(),
            Block::Fit { fit, text } => self.shown_fit(shown, index, fit, text, cx),
            Block::Compare { fits, metrics, best, text } => {
                let results: Vec<_> = fits.iter().map(|id| shown.fit(id)).collect();
                let heads: Vec<_> = fits.iter().map(|id| Head { recommended: best.as_ref() == Some(id), ..Head::of(&page.library, &Key::main(id)) }).collect();
                let metrics: Vec<_> = metrics.iter().filter_map(|key| compare::metric(key)).collect();
                card().children(said(("said", index), text))
                    .child(div().id(("comparison", index)).w_full().overflow_x_scrollbar().text_size(px(14.)).child(comparison(&heads, &results, &metrics, true, cx)))
                    .child(h_flex().w_full().flex_wrap().gap(px(8.)).children(fits.iter().enumerate().filter_map(|(at, id)| {
                        let fit = page.library.fits.get(id)?;
                        Some(self.take_button(("open-compared", index * 100 + at), tf!("Open {} in the workbench", "在工作台打开 {}", fit.name), fit, cx))
                    }))).into_any_element()
            }
            Block::Graph { graph, fits, text } => {
                let curves: Vec<_> = shown.lines.get(&index).into_iter().flatten().zip(fits).enumerate().filter_map(|(at, (line, id))| Some(Curve {
                    name: page.library.fits.get(id)?.name.clone().into(), color: colors::series(at), points: line.clone()?,
                })).collect();
                let empty = curves.is_empty();
                card().child(title(graph.title())).children(said(("said", index), text))
                    .when(empty, |view| view.child(muted(if shown.results.is_some() { t("There is no such graph for these fits", "这些配置画不出这种图") } else { t("Calculating…", "正在计算…") })))
                    .when(!empty, |view| view.child(div().w_full().h(px(280.)).text_size(px(13.)).child(chart(curves, graph.units(), cx)))).into_any_element()
            }
            Block::Fleet { group, text } => self.shown_fleet(shown, index, group, text, cx),
        }).collect::<Vec<_>>();
        let narrow = window.viewport_size().width < px(WIDTH);
        div().id("show").flex_1().min_h_0().w_full().overflow_y_scrollbar().child(v_flex().w_full().items_center().child(
            v_flex().w_full().max_w(px(WIDTH)).gap(px(16.)).py(px(28.)).px(px(if narrow { 12. } else { 24. })).text_size(px(14.)).line_height(px(21.))
                .when(!page.title.is_empty(), |view| view.child(div().text_size(px(28.)).line_height(px(36.)).font_weight(FontWeight::BOLD).text_color(colors::accent2()).child(page.title.clone())))
                .when(!page.text.is_empty(), |view| view.child(prose("page-text", &page.text)))
                .children(blocks))).into_any_element()
    }

    /// Takes a fit of the page into the library, if it is not there yet, and opens it.
    fn take_button(&self, id: impl Into<ElementId>, label: String, fit: &FitDocument, cx: &mut Context<Self>) -> AnyElement {
        let fit = fit.clone();
        clickable(id, label.clone()).px(px(12.)).py(px(4.)).rounded(px(4.)).border_1().border_color(colors::line2()).bg(colors::panel2()).hover(|style| style.border_color(colors::accent()))
            .text_size(px(13.)).child(label).on_click(cx.listener(move |this, _, window, cx| {
                if !this.store.library.fits.contains_key(&fit.id) {
                    this.store.put_fit(fit.clone());
                    this.changed(cx);
                    this.tell(tf!("{} is now in your library", "{} 存进了配置库", fit.name), false, cx);
                }
                this.open_fit(fit.id.clone(), window, cx);
                this.switch(Mode::Workbench, cx);
            })).into_any_element()
    }

    fn shown_fit(&self, shown: &Shown, index: usize, id: &str, text: &str, cx: &mut Context<Self>) -> AnyElement {
        let Some(fit) = shown.page.library.fits.get(id) else { return div().into_any_element() };
        let ship = fit.fit.ship.type_id;
        let own = fit.clone();
        let card = card().child(h_flex().w_full().items_start().gap(px(16.)).child(picture(ship, 132., cx))
            .child(v_flex().flex_1().min_w_0().gap(px(4.))
                .child(div().text_size(px(20.)).line_height(px(26.)).font_weight(FontWeight::BOLD).child(fit.name.clone()))
                .child(muted(format!("{} · {}", catalog::name(ship), catalog::group_name(ship)))).children(said(("said", index), text))
                .child(h_flex().gap(px(8.)).mt(px(6.)).child(self.take_button(("open-shown", index), t("Open in the workbench", "在工作台打开").to_owned(), fit, cx))
                    .child(clickable(("copy-shown", index), t("Copy EFT text", "复制 EFT 文字")).px(px(12.)).py(px(4.)).rounded(px(4.)).border_1().border_color(colors::line2()).bg(colors::panel2())
                        .hover(|style| style.border_color(colors::accent())).text_size(px(13.)).child(t("Copy EFT text", "复制 EFT 文字")).on_click(cx.listener(move |this, _, _, cx| {
                            let text = this.page.as_ref().map(|shown| model::eft_text(&shown.page.library, &Key::main(&own.id)));
                            match text {
                                Some(Ok(text)) => { cx.write_to_clipboard(ClipboardItem::new_string(text)); this.tell(t("Copied", "已复制"), false, cx); }
                                Some(Err(problem)) => this.tell(problem, true, cx),
                                None => {}
                            }
                        }))))));
        let card = match shown.results.as_ref().and_then(|results| results.fits.get(id)) {
            None => card.child(muted(t("Calculating…", "正在计算…"))),
            Some(Err(problem)) => card.child(div().text_color(colors::bad()).child(tf!("Cannot be calculated: {problem}", "算不了：{problem}"))),
            Some(Ok(result)) => {
                let n = |path: &str| stats::number(result, path);
                let tiles = [(t("DPS", "每秒伤害"), stats::text(n("/offense/total/dps/total"), 0), tf!("Volley {}", "齐射 {}", stats::text(n("/offense/total/volley/total"), 0))),
                    (t("EHP", "有效血量"), stats::text(n("/defense/ehp/total"), 0), tf!("{} EHP", "血量 {}", stats::text(n("/defense/hp/total"), 0))),
                    (t("Speed", "速度"), format!("{} m/s", stats::text(n("/navigation/max_velocity"), 0)), tf!("Align {} s", "起跳 {} 秒", stats::text(n("/navigation/align_time_s"), 1))),
                    (t("Capacitor", "电容"), capacitor(result), tf!("Net {} GJ/s", "净 {} GJ/s", stats::text(n("/capacitor/delta_gj_s"), 1))),
                    (t("Targeting", "锁定"), format!("{} km", stats::text(n("/targeting/max_range_m") / 1000.0, 0)), tf!("Sig {} m", "信号 {} m", stats::text(n("/navigation/signature_radius"), 0))),
                    (t("Price", "价格"), stats::isk(n("/price/total_isk")), t("Jita", "吉他市场").to_owned())];
                let problems = stats::problems(result);
                card.when(!problems.is_empty(), |view| view.child(v_flex().w_full().p(px(8.)).rounded(px(4.)).border_1().border_color(colors::bad()).text_color(colors::bad()).children(problems)))
                    .child(h_flex().w_full().gap(px(10.)).children(tiles.map(|(name, value, more)| v_flex().flex_1().min_w_0().px(px(12.)).py(px(8.)).rounded(px(4.)).bg(colors::panel2())
                        .child(muted(name).text_size(px(12.))).child(div().text_size(px(21.)).line_height(px(28.)).font_weight(FontWeight::BOLD).text_color(colors::accent2()).whitespace_nowrap().overflow_hidden().child(value))
                        .child(div().text_size(px(12.)).text_color(colors::muted()).child(more)))))
                    .child(h_flex().w_full().items_start().gap(px(20.)).child(div().flex_1().min_w_0().child(equipment(fit, result, cx))).child(div().w(px(400.)).flex_none().text_size(px(12.)).child(layers(result))))
            }
        };
        card.into_any_element()
    }

    fn shown_fleet(&self, shown: &Shown, index: usize, group: &Group, text: &str, cx: &mut Context<Self>) -> AnyElement {
        let result = shown.results.as_ref().and_then(|results| results.fleets.get(&index));
        let done = result.and_then(|result| result.as_ref().ok());
        let side = |side: GroupSide| {
            let total = done.and_then(|result| result.summary.sides.iter().find(|own| own.side == side));
            let ships = group.actors.iter().filter(|actor| crate::fleet::side(actor) == side).map(|actor| {
                let stats = done.and_then(|result| result.ships.iter().find(|(id, _)| *id == actor.id)).map(|(_, stats)| stats);
                let number = |path: &str| stats.map_or("—".to_owned(), |stats| stats::text(stats::number(stats, path), 0));
                let ship = shown.page.library.fits.get(&actor.fit_id).map_or(0, |fit| fit.fit.ship.type_id);
                h_flex().w_full().gap(px(10.)).child(picture(ship, 52., cx)).child(v_flex().flex_1().min_w_0().child(div().truncate().font_weight(FontWeight::SEMIBOLD).child(label(actor)))
                    .child(div().truncate().text_size(px(12.)).text_color(colors::muted()).child(tf!("{} DPS · {} EHP · {} m/s", "伤害 {} · 血量 {} · {} m/s", number("/offense/total/dps/total"), number("/defense/ehp/total"), number("/navigation/max_velocity")))))
                    .child(div().text_size(px(20.)).font_weight(FontWeight::BOLD).child(format!("×{}", actor.count.unwrap_or(1.0))))
            }).collect::<Vec<_>>();
            v_flex().flex_1().min_w_0().gap(px(8.)).p(px(12.)).rounded(px(4.)).bg(colors::panel2()).border_t_2().border_color(side_color(side))
                .child(h_flex().w_full().justify_between().child(div().text_color(side_color(side)).font_weight(FontWeight::BOLD).child(side_name(side)))
                    .children(total.map(|total| muted(tf!("Ships: {} · {} DPS · {} EHP", "{} 艘 · 伤害 {} · 血量 {}", total.ships, stats::text(total.dps, 0), stats::text(total.ehp, 0))))))
                .children(ships)
        };
        let card = card().children(said(("said", index), text)).child(h_flex().w_full().items_start().gap(px(14.)).child(side(GroupSide::Friendly)).child(side(GroupSide::Hostile)));
        match result {
            None => card.child(muted(t("Calculating…", "正在计算…"))),
            Some(Err(problem)) => card.child(div().text_color(colors::bad()).child(tf!("Cannot be calculated: {problem}", "算不了：{problem}"))),
            Some(Ok(result)) => card.children(result.summary.engagements.iter().map(|fight| {
                    let target = group.actors.iter().find(|actor| actor.id == fight.target).map(crate::fleet::side).unwrap_or_default();
                    let who = fight.attackers.iter().map(|attacker| format!("{} ×{}", label_of(group, &attacker.source), attacker.amount)).collect::<Vec<_>>().join(t(", ", "、"));
                    let repair = fight.repair.filter(|repair| *repair > 0.0).map(|repair| tf!(", it repairs {} per second", "，它每秒回血 {}", stats::text(repair, 0))).unwrap_or_default();
                    h_flex().w_full().gap(px(14.)).px(px(12.)).py(px(8.)).rounded(px(4.)).bg(colors::panel2()).border_l_2().border_color(side_color(target))
                        .child(v_flex().flex_1().min_w_0().child(div().font_weight(FontWeight::SEMIBOLD).child(label_of(group, &fight.target)))
                            .child(muted(tf!("{who} · {} DPS applied{repair}", "{who} 实际每秒打 {}{repair}", stats::text(fight.dps, 0))).text_size(px(12.))))
                        .child(div().flex_none().text_size(px(20.)).font_weight(FontWeight::BOLD).text_color(if fight.holds == Some(true) { colors::ok() } else { colors::accent2() }).child(outcome(fight)))
                }))
                .children(result.notes.iter().map(|note| div().text_color(colors::warn()).child(note.clone()))),
        }.into_any_element()
    }
}

impl Shown {
    fn fit(&self, id: &str) -> Option<&Value> {
        self.results.as_ref()?.fits.get(id)?.as_ref().ok()
    }
}

fn card() -> Div {
    v_flex().w_full().gap(px(12.)).p(px(16.)).rounded(px(6.)).bg(colors::panel()).border_1().border_color(colors::line())
}
fn title(text: impl Into<SharedString>) -> Div {
    div().text_size(px(17.)).font_weight(FontWeight::BOLD).child(text.into())
}
fn prose(id: impl Into<ElementId>, text: &str) -> AnyElement {
    div().w_full().text_size(px(15.)).line_height(px(24.)).child(TextView::markdown(id, text.to_owned())).into_any_element()
}
fn said(id: impl Into<ElementId>, text: &str) -> Option<AnyElement> {
    (!text.is_empty()).then(|| prose(id, text))
}

/// Everything on board in the order players know: high, mid, low, rigs, then what is in the bays. Equal modules of a rack take one line.
fn equipment(fit: &FitDocument, result: &Value, cx: &App) -> Div {
    type Line = (u64, Option<u64>, bool, u64);
    fn add(lines: &mut Vec<Line>, item: u64, charge: Option<u64>, off: bool, count: u64) {
        match lines.iter_mut().find(|own| (own.0, own.1, own.2) == (item, charge, off)) {
            Some(own) => own.3 += count,
            None => lines.push((item, charge, off, count)),
        }
    }
    let head = |title: &str, count: String| h_flex().w_full().h(px(22.)).px(px(6.)).justify_between().bg(colors::panel2()).text_size(px(12.))
        .child(div().font_weight(FontWeight::SEMIBOLD).text_color(colors::accent()).child(title.to_owned())).child(muted(count));
    let row = |(item, charge, off, count): Line| h_flex().w_full().h(px(26.)).gap(px(8.)).px(px(6.)).text_size(px(13.)).when(off, |view| view.opacity(0.5))
        .child(picture(item, 22., cx)).child(div().flex_1().min_w_0().truncate().child(if off { tf!("{} (offline)", "{}（离线）", catalog::name(item)) } else { catalog::name(item) }))
        .children(charge.map(|charge| h_flex().w(px(200.)).flex_none().gap(px(6.)).text_color(colors::muted()).child(picture(charge, 18., cx)).child(div().min_w_0().truncate().child(catalog::name(charge)))))
        .child(div().w(px(32.)).flex_none().text_right().text_color(colors::accent2()).when(count > 1, |view| view.child(format!("×{count}"))));
    let mut view = v_flex().w_full();
    for (slot, title, key) in racks() {
        let modules: Vec<_> = fit.fit.modules.iter().filter(|module| model::slot_of(module).as_ref() == Some(&slot)).collect();
        let total = stats::number(result, &format!("/resources/slots/{key}/total")) as usize;
        if modules.is_empty() && total == 0 {
            continue;
        }
        let mut lines = Vec::new();
        for module in &modules {
            add(&mut lines, module.type_id, module.charge_type_id.as_ref().copied(), module.state == Some(ModState::Offline), 1);
        }
        let empty = total.saturating_sub(modules.len());
        view = view.child(head(title, format!("{}/{total}", modules.len()))).children(lines.into_iter().map(&row))
            .when(empty > 0, |view| view.child(h_flex().h(px(24.)).pl(px(36.)).text_size(px(12.)).text_color(colors::dim()).child(tf!("[Empty: {title}] ×{empty}", "[空{title}] ×{empty}"))));
    }
    let mut bays = [(t("Drones", "无人机"), Vec::new()), (t("Fighters", "舰载机"), Vec::new()), (t("Implants and boosters", "植入体和增效剂"), Vec::new()), (t("Cargo", "货柜舱"), Vec::new())];
    fit.fit.drones.iter().for_each(|drones| add(&mut bays[0].1, drones.type_id, None, false, drones.quantity));
    fit.fit.fighters.iter().for_each(|fighter| add(&mut bays[1].1, fighter.type_id, None, false, fighter.quantity));
    fit.fit.implants.iter().for_each(|implant| add(&mut bays[2].1, *implant, None, false, 1));
    fit.fit.boosters.iter().filter_map(|booster| booster["type_id"].as_u64()).for_each(|booster| add(&mut bays[2].1, booster, None, false, 1));
    fit.fit.cargo.iter().for_each(|cargo| add(&mut bays[3].1, cargo.type_id, None, false, cargo.quantity));
    for (title, lines) in bays.into_iter().filter(|(_, lines)| !lines.is_empty()) {
        let count = lines.iter().map(|line| line.3).sum::<u64>();
        view = view.child(head(title, count.to_string())).children(lines.into_iter().map(&row));
    }
    view
}
