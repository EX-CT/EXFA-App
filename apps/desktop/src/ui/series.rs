//! A series on one page: what it is about, its versions and how each differs from the one it was made from, and what it has to do
//! with other series, fleets and fits.
use super::{dock::{changed, comparison}, history::change_lines, *};
use crate::{compare::{metric, METRICS}, diff, series};
use exfa_format::Series;
use gpui_kit::component::{input::{Input, Textarea}, menu::DropdownMenu, scroll::ScrollableElement};

/// The member or relation whose note is being written.
#[derive(Clone, Debug, PartialEq)]
pub enum Noting {
    Member(String),
    Relation(String),
}

const MOST_COLUMNS: usize = 8;

impl Main {
    pub fn open_series(&mut self, id: String, window: &mut Window, cx: &mut Context<Self>) {
        self.take_names(cx);
        self.noting = None;
        self.series = Some(id);
        self.show_names(window, cx);
        self.calculate_series(cx);
        cx.notify();
    }

    pub(super) fn close_series(&mut self, cx: &mut Context<Self>) {
        self.take_names(cx);
        self.series = None;
        cx.notify();
    }

    pub(super) fn new_series(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let series = exfa_format::new_series(Some(t("New series", "新系列")), None);
        let id = series.id.clone();
        self.store.put_series(series);
        self.open_series(id, window, cx);
        self.changed(cx);
        self.series_name.focus_handle(cx).focus(window, cx);
    }

    pub(super) fn calculate_series(&mut self, cx: &mut Context<Self>) {
        let library = &self.store.library;
        let Some(own) = self.series.as_ref().and_then(|id| library.series.get(id)) else { return self.series_calculation = Task::ready(()) };
        let requests: Vec<_> = series::tree(library, own).into_iter().map(|node| { let request = stats::request(library, &node.fit); (node.fit, request) }).collect();
        self.series_calculation = cx.spawn(async move |this, cx| {
            let results = cx.background_executor().spawn(async move {
                requests.into_iter().map(|(id, request)| (id, request.and_then(|request| stats::run(&request)))).collect()
            }).await;
            let _ = this.update(cx, |this, cx| { this.series_results = results; cx.notify(); });
        });
    }

    fn edit_open_series(&mut self, cx: &mut Context<Self>, change: impl FnOnce(&mut Series)) {
        if let Some(id) = self.series.clone() {
            self.store.edit_series(&id, change);
            self.changed(cx);
        }
    }

    /// Starts writing a note in place.
    fn note_on(&mut self, noting: Noting, text: String, window: &mut Window, cx: &mut Context<Self>) {
        self.take_note(cx);
        self.note.update(cx, |input, cx| input.set_value(text, window, cx));
        self.note.focus_handle(cx).focus(window, cx);
        self.noting = Some(noting);
        cx.notify();
    }

    pub(super) fn take_note(&mut self, cx: &mut Context<Self>) {
        let Some(noting) = self.noting.take() else { return };
        let note = Some(self.note.read(cx).value().trim().to_owned()).filter(|text| !text.is_empty());
        self.edit_open_series(cx, |series| match &noting {
            Noting::Member(fit) => series.members.iter_mut().filter(|member| member.fit_id == *fit).for_each(|member| member.note = note.clone()),
            Noting::Relation(id) => series.relations.iter_mut().filter(|relation| relation.id == *id).for_each(|relation| relation.note = note.clone()),
        });
        cx.notify();
    }

    /// Copies a fit as the next version and opens it.
    pub(super) fn new_version(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.take_names(cx);
        if let Some(id) = self.store.new_version(id) {
            self.open_fit(id, window, cx);
            self.tell(t("A new version in the same series. Change it; the one before stays as it is", "同一系列里的新版本；随便改，前一版不会动"), false, cx);
            self.changed(cx);
        }
    }

    fn note_line(&self, noting: Noting, index: usize, note: Option<&String>, cx: &mut Context<Self>) -> AnyElement {
        if self.noting.as_ref() == Some(&noting) {
            return div().w_full().max_w(px(520.)).child(Input::new(&self.note).xsmall()).into_any_element();
        }
        let (key, text) = (if matches!(noting, Noting::Member(_)) { "member-note" } else { "relation-note" }, note.cloned().unwrap_or_default());
        let shown = if text.is_empty() { t("+ note", "+ 备注").to_owned() } else { text.clone() };
        clickable((key, index), shown.clone()).min_w_0().text_color(if text.is_empty() { colors::dim() } else { colors::fg() }).hover(|style| style.text_color(colors::accent2())).child(shown)
            .on_click(cx.listener(move |this, _, window, cx| this.note_on(noting.clone(), text.clone(), window, cx))).into_any_element()
    }

    pub(super) fn series_view(&self, id: &str, cx: &mut Context<Self>) -> AnyElement {
        let library = &self.store.library;
        let Some(own) = library.series.get(id) else { return div().into_any_element() };
        let main = cx.entity().downgrade();
        let nodes = series::tree(library, own);
        let missing = own.members.len() - nodes.len();
        let mut others: Vec<_> = library.fits.values().filter(|fit| !series::has(own, &fit.id)).map(|fit| (fit.id.clone(), format!("{} · {}", fit.name, catalog::name(fit.fit.ship.type_id)))).collect();
        others.sort_by(|left, right| left.1.cmp(&right.1));
        let add = {
            let main = main.clone();
            Button::new("series-add").xsmall().outline().dropdown_caret(true).label(t("Add a fit", "加一个配置")).disabled(others.is_empty()).dropdown_menu(move |menu, _, _| {
                others.iter().fold(menu.scrollable(true).max_h(px(420.)), |menu, (id, name)| {
                    let id = id.clone();
                    choice(menu, &main, name.clone(), false, move |this, _, cx| this.edit_open_series(cx, |series| series::add(series, &id, None)))
                })
            })
        };
        let removed = id.to_owned();
        let head = h_flex().w_full().flex_none().gap(px(8.)).px(px(14.)).py(px(8.)).bg(colors::panel()).border_b_1().border_color(colors::line())
            .child(div().text_color(colors::accent()).font_weight(FontWeight::BOLD).child(t("SERIES", "系列")))
            .child(div().w(px(320.)).child(Input::new(&self.series_name).small()))
            .child(muted(tf!("{} fits", "{} 套配置", nodes.len()))).child(div().flex_1()).child(add)
            .child(mini("series-delete", t("Delete series", "删除系列")).on_click(cx.listener(move |this, _, _, cx| {
                this.series = None;
                this.store.remove_series(&removed);
                this.tell(t("The series is gone, its fits are still here. Undo brings it back", "系列删掉了，里面的配置还在；可以撤销"), false, cx);
                this.changed(cx);
            })))
            .child(mini("series-close", t("Close ✕", "关闭 ✕")).on_click(cx.listener(|this, _, _, cx| this.close_series(cx))));

        let ids: Vec<_> = nodes.iter().take(MOST_COLUMNS).map(|node| node.fit.clone()).collect();
        let results: Vec<_> = ids.iter().map(|id| self.series_results.get(id).and_then(|result| result.as_ref().ok())).collect();
        let versions = nodes.iter().enumerate().map(|(index, node)| self.member_row(index, node, own, cx)).collect::<Vec<_>>();
        let title = |text: &'static str| div().text_color(colors::accent()).font_weight(FontWeight::SEMIBOLD).text_size(px(13.)).child(text);
        v_flex().flex_1().min_w_0().h_full().child(head)
            .child(div().id("series-page").flex_1().min_h_0().w_full().overflow_y_scrollbar().child(v_flex().w_full().p(px(14.)).gap(px(16.))
                .child(div().w_full().max_w(px(900.)).child(Textarea::new(&self.series_notes)))
                .child(h_flex().w_full().items_start().gap(px(20.))
                    .child(v_flex().flex_1().min_w_0().gap(px(6.)).child(title(t("Versions", "版本")))
                        .when(nodes.is_empty(), |view| view.child(muted(t("Add the fit it all starts from. Right-click a fit in the library to make a new version of it.", "先加进最初的那一套。在左边的配置上点右键，可以从它做一个新版本。"))))
                        .children(versions)
                        .when(missing > 0, |view| view.child(muted(tf!("{missing} more are not in this folder", "还有 {missing} 套不在这个文件夹里")))))
                    .child(v_flex().w(px(300.)).flex_none().gap(px(6.)).child(h_flex().justify_between().child(title(t("Related", "关系"))).child(self.relate_button(id, cx))).child(self.relatives(id, cx))))
                .when(ids.len() > 1, |view| view.child(v_flex().w_full().gap(px(4.)).child(title(t("Side by side", "并排对比")))
                    .child(div().id("series-table").w_full().overflow_x_scroll().border_1().border_color(colors::line()).bg(colors::panel())
                        .child(comparison(library, &ids, &results, &METRICS.iter().collect::<Vec<_>>(), None, false, cx)))))))
            .into_any_element()
    }

    /// One version, indented below the one it was made from.
    fn member_row(&self, index: usize, node: &series::Node, own: &Series, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let library = &self.store.library;
        let fit = &library.fits[&node.fit];
        let before = node.from.as_ref().and_then(|id| library.fits.get(id));
        let changes = before.map(|before| diff::changes(&before.fit, &fit.fit));
        let result = |id: &String| self.series_results.get(id).and_then(|result| result.as_ref().ok());
        let (now, old) = (result(&node.fit), node.from.as_ref().and_then(result));
        let numbers = ["dps", "ehp", "speed", "price"].map(|key| metric(key).expect("a metric")).map(|metric| {
            v_flex().w(px(104.)).flex_none().items_end().child(div().text_size(px(10.)).text_color(colors::muted()).child(metric.label()))
                .child(changed(metric, now.and_then(|now| metric.value(now, None)), old.and_then(|old| metric.value(old, None))))
        });
        let (open, main) = (node.fit.clone(), cx.entity().downgrade());
        let menu = {
            let (id, from, main) = (node.fit.clone(), node.from.clone(), main.clone());
            let others: Vec<_> = own.members.iter().filter(|member| member.fit_id != node.fit).filter_map(|member| Some((member.fit_id.clone(), library.fits.get(&member.fit_id)?.name.clone()))).collect();
            Button::new(("member-menu", index)).xsmall().ghost().label("⋯").dropdown_menu(move |menu, _, _| {
                let own = id.clone();
                let menu = choice(menu, &main, t("New version from this", "从它做一个新版本"), false, move |this, window, cx| this.new_version(&own, window, cx));
                let own = id.clone();
                let menu = choice(menu, &main, t("Take out of the series", "移出系列（配置还在）"), false, move |this, _, cx| this.edit_open_series(cx, |series| series::remove(series, &own))).separator();
                let set = |menu: PopupMenu, name: String, value: Option<String>| {
                    let own = id.clone();
                    choice(menu, &main, name, from == value, move |this, _, cx| this.edit_open_series(cx, |series| {
                        series.members.iter_mut().filter(|member| member.fit_id == own).for_each(|member| member.from = value.clone());
                    }))
                };
                let menu = set(menu, t("A starting point", "它是起点").to_owned(), None);
                others.iter().fold(menu, |menu, (id, name)| set(menu, tf!("Made from {name}", "从 {name} 改来"), Some(id.clone())))
            })
        };
        h_flex().w_full().items_start().pl(px(node.depth as f32 * 26.))
            .when(node.depth > 0, |row| row.child(div().w(px(14.)).h(px(20.)).flex_none().mr(px(4.)).border_l_1().border_b_1().border_color(colors::line2())))
            .child(h_flex().flex_1().min_w_0().items_start().gap(px(9.)).p(px(8.)).bg(colors::panel()).border_1().border_color(colors::line()).rounded(px(3.))
                .child(picture(fit.fit.ship.type_id, 40., cx))
                .child(v_flex().flex_1().min_w_0().gap(px(3.))
                    .child(h_flex().gap(px(6.)).child(clickable(("member", index), fit.name.clone()).min_w_0().truncate().text_size(px(13.)).font_weight(FontWeight::SEMIBOLD).hover(|style| style.text_color(colors::accent2())).child(fit.name.clone())
                        .on_click(cx.listener(move |this, _, window, cx| this.open_fit(open.clone(), window, cx)))).child(muted(catalog::name(fit.fit.ship.type_id)).flex_none()))
                    .child(match (&changes, before) {
                        (Some(changes), Some(before)) => v_flex().gap(px(2.)).child(muted(if changes.is_empty() { tf!("Same as {}", "和 {} 一样", before.name) } else { tf!("Made from {}:", "从 {} 改来：", before.name) })).child(change_lines(changes, cx)),
                        _ => muted(t("Starting point", "起点")),
                    })
                    .child(self.note_line(Noting::Member(node.fit.clone()), index, node.note.as_ref(), cx)))
                .children(numbers).child(menu))
    }

    fn relate_button(&self, id: &str, cx: &mut Context<Self>) -> impl IntoElement {
        let library = &self.store.library;
        let sort = |mut list: Vec<(&'static str, String, String)>| { list.sort_by(|left, right| left.2.cmp(&right.2)); list };
        let mut targets = sort(library.series.values().filter(|own| own.id != id).map(|own| ("series", own.id.clone(), tf!("Series: {}", "系列：{}", own.name))).collect());
        targets.extend(sort(library.groups.values().map(|own| ("group", own.id.clone(), tf!("Fleet: {}", "舰队：{}", own.name))).collect()));
        targets.extend(sort(library.fits.values().map(|own| ("fit", own.id.clone(), tf!("Fit: {}", "配置：{}", own.name))).collect()));
        let (targets, main) = (Rc::new(targets), cx.entity().downgrade());
        Button::new("relate").xsmall().outline().dropdown_caret(true).label(t("Add", "添加")).disabled(targets.is_empty()).dropdown_menu(move |menu, window, cx| {
            series::KINDS.into_iter().fold(menu, |menu, kind| {
                let (targets, main) = (targets.clone(), main.clone());
                menu.submenu(series::kind_name(kind, false), window, cx, move |menu, _, _| targets.iter().fold(menu.scrollable(true).max_h(px(420.)), |menu, (target_kind, target, name)| {
                    let (target_kind, target) = (*target_kind, target.clone());
                    choice(menu, &main, name.clone(), false, move |this, _, cx| this.edit_open_series(cx, |series| series::relate(series, kind, target_kind, &target)))
                }))
            })
        })
    }

    fn relatives(&self, id: &str, cx: &mut Context<Self>) -> impl IntoElement {
        let list = series::relatives(&self.store.library, id);
        v_flex().w_full().gap(px(6.))
            .when(list.is_empty(), |view| view.child(muted(t("What does this series beat, support or replace?", "这个系列克制谁、支援谁、替代谁？"))))
            .children(list.into_iter().enumerate().map(|(index, relative)| {
                let target = relative.target.clone();
                v_flex().w_full().gap(px(2.)).p(px(8.)).bg(colors::panel()).border_1().border_color(colors::line()).rounded(px(3.))
                    .child(h_flex().w_full().gap(px(6.)).child(div().flex_none().text_color(colors::info()).child(relative.kind.clone()))
                        .child(clickable(("relative", index), relative.name.clone()).flex_1().min_w_0().truncate().hover(|style| style.text_color(colors::accent2())).child(relative.name.clone())
                            .on_click(cx.listener(move |this, _, window, cx| match target.kind.as_str() {
                                "series" => this.open_series(target.id.clone(), window, cx),
                                "group" => { this.series = None; this.open_fleet(target.id.clone(), window, cx) }
                                _ => this.open_fit(target.id.clone(), window, cx),
                            })))
                        .children(relative.own.clone().map(|own| mini(("relation-out", index), "✕").on_click(cx.listener(move |this, _, _, cx| this.edit_open_series(cx, |series| series.relations.retain(|relation| relation.id != own)))))))
                    .child(match &relative.own {
                        Some(own) => self.note_line(Noting::Relation(own.clone()), index, relative.note.as_ref(), cx),
                        None => muted(relative.note.clone().unwrap_or_default()).into_any_element(),
                    })
            }))
    }
}
