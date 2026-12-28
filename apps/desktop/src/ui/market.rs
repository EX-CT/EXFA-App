//! Second column, market: the tree of the game, search, and facts about one item. Also the records a fit refers to.
use super::*;
use crate::catalog::Kind;
use gpui_kit::component::{input::Input, menu::ContextMenuExt, scroll::ScrollableElement};

fn kinds() -> [(&'static str, &'static [Kind]); 8] {
    [(t("All", "全部"), &[]), (t("Ships", "舰船"), &[Kind::Ship]), (t("Modules", "模块"), &[Kind::Module]), (t("Ammo", "弹药"), &[Kind::Charge]), (t("Drones", "无人机"), &[Kind::Drone]),
        (t("Fighters", "舰载机"), &[Kind::Fighter]), (t("Implants", "植入体"), &[Kind::Implant]), (t("Boosters", "增效剂"), &[Kind::Booster])]
}

#[derive(Default)]
pub struct Market {
    kind: usize,
    open: HashSet<u32>,
    rows: Vec<MarketRow>,
    scroll: UniformListScrollHandle,
}

impl Main {
    fn market_text(&self, cx: &App) -> String {
        self.item_search.read(cx).value().trim().to_owned()
    }

    pub(super) fn list_market(&mut self, cx: &mut Context<Self>) {
        let (text, kinds) = (self.market_text(cx), kinds()[self.market.kind].1);
        self.market.rows = if text.is_empty() { catalog::market_rows(&self.market.open, kinds) } else {
            catalog::search(&text, kinds, 200).into_iter().map(|id| MarketRow::Item { id, depth: 0 }).collect()
        };
    }

    pub(super) fn first_found(&self, cx: &App) -> Option<u64> {
        let found = self.market.rows.iter().find_map(|row| if let MarketRow::Item { id, .. } = row { Some(*id) } else { None });
        found.filter(|_| !self.market_text(cx).is_empty())
    }

    /// The market, ready to type the name of a ship.
    pub(super) fn look_for_hull(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.side = Side::Market;
        self.market.kind = 1;
        self.item_search.update(cx, |input, cx| input.set_value("", window, cx));
        self.list_market(cx);
        self.item_search.focus_handle(cx).focus(window, cx);
        self.tell(t("Type a ship name and press Enter, or double-click a ship", "打船名后按回车，或者双击一艘船"), false, cx);
    }

    /// Unfolds the tree down to an item.
    pub(super) fn find_in_market(&mut self, item: u64, window: &mut Window, cx: &mut Context<Self>) {
        self.side = Side::Market;
        self.market.kind = 0;
        self.market.open.extend(catalog::market_path(item));
        self.item_search.update(cx, |input, cx| input.set_value("", window, cx));
        self.list_market(cx);
        if let Some(index) = self.market.rows.iter().position(|row| matches!(row, MarketRow::Item { id, .. } if *id == item)) {
            self.market.scroll.scroll_to_item(index, ScrollStrategy::Center);
        }
        self.look_at(item, cx);
    }

    pub(super) fn market_view(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let empty = self.market.rows.is_empty() && !self.item_search.read(cx).is_composing();
        v_flex().size_full()
            .child(div().w_full().p(px(5.)).child(Input::new(&self.item_search).xsmall().cleanable(true)))
            .child(h_flex().w_full().flex_wrap().gap(px(3.)).px(px(5.)).pb(px(5.)).children(kinds().iter().enumerate().map(|(index, (label, _))| {
                choice_button(("market-kind", index), *label, self.market.kind == index).on_click(cx.listener(move |this, _, _, cx| {
                    this.market.kind = index;
                    this.list_market(cx);
                    cx.notify();
                }))
            })))
            .when(empty, |view| view.child(muted(t("Nothing found", "没有找到")).px(px(6.))))
            .child(uniform_list("market", self.market.rows.len(), cx.processor(|this, range: std::ops::Range<usize>, _, cx| {
                range.filter_map(|index| Some(this.market_row(index, this.market.rows.get(index)?, cx))).collect::<Vec<_>>()
            })).track_scroll(&self.market.scroll).flex_1().min_h_0().w_full())
            .children(self.info_view(cx))
    }

    fn market_row(&self, index: usize, row: &MarketRow, cx: &mut Context<Self>) -> AnyElement {
        match *row {
            MarketRow::Group { id, name, depth, open, count } => clickable(("market-group", id as usize), name).flex().items_center().w_full().h(px(20.)).gap(px(4.)).pr(px(6.))
                .pl(px(5. + depth as f32 * 10.)).hover(|style| style.bg(colors::hover()))
                .child(div().w(px(8.)).flex_none().text_color(colors::dim()).child(if open { "▾" } else { "▸" }))
                .child(div().flex_1().min_w_0().truncate().child(name)).child(div().text_size(px(10.)).text_color(colors::dim()).child(count.to_string()))
                .on_click(cx.listener(move |this, _, _, cx| {
                    if !this.market.open.remove(&id) {
                        this.market.open.insert(id);
                    }
                    this.list_market(cx);
                    cx.notify();
                })).into_any_element(),
            MarketRow::Item { id, depth } => {
                let slot = catalog::slot(id).map(|slot| {
                    use exfa_format::Slot::*;
                    match slot { High => ("H", colors::bad()), Mid => ("M", colors::info()), Low => ("L", colors::warn()), Rig => ("R", colors::ok()), Subsystem | Service => ("S", colors::officer()) }
                });
                let main = cx.entity().downgrade();
                let could_replace = self.picked.is_some_and(|picked| self.could_be_option(picked, id));
                clickable(("market-item", index), catalog::name(id)).flex().items_center().w_full().h(px(20.)).gap(px(4.)).pr(px(6.)).pl(px(5. + depth as f32 * 10.))
                    .when(self.preview == Some(id), |view| view.bg(colors::selected())).hover(|style| style.bg(colors::hover()))
                    .child(picture(id, 16., cx)).child(div().flex_1().min_w_0().truncate().child(catalog::name(id))).children(meta_mark(id))
                    .children(slot.map(|(letter, color)| div().flex_none().text_size(px(10.)).text_color(color).child(letter)))
                    .on_click(cx.listener(move |this, event: &ClickEvent, window, cx| if event.click_count() >= 2 { this.pick(id, window, cx) } else { this.look_at(id, cx) }))
                    .context_menu(move |menu, _, _| {
                        let menu = choice(menu, &main, t("Fit it", "装上"), false, move |this, window, cx| this.pick(id, window, cx));
                        let menu = choice(menu, &main, t("Find in market", "在市场里找到它"), false, move |this, window, cx| this.find_in_market(id, window, cx));
                        // Only while a row of the fit is chosen that it could take the place of.
                        if !could_replace { return menu }
                        choice(menu, &main, t("Add as an alternative to the chosen row", "设为选中那件的可替代"), false, move |this, _, cx| if let Some(picked) = this.picked { this.add_option(picked, id, cx) })
                    }).into_any_element()
            }
        }
    }

    /// The item the info panel is about: the one being looked at, the chosen row, or the ship.
    fn shown_item(&self) -> Option<u64> {
        let fit = || self.document();
        self.preview.or_else(|| model::item_at(&fit()?.fit, self.picked?)).or_else(|| Some(fit()?.fit.ship.type_id))
    }

    fn info_view(&self, cx: &mut Context<Self>) -> Option<impl IntoElement + use<>> {
        let item = self.shown_item()?;
        let variations = catalog::variations(item);
        let row = self.picked.filter(|_| self.preview.is_none());
        Some(v_flex().w_full().flex_none().h(px(200.)).border_t_1().border_color(colors::line()).bg(colors::panel2())
            .child(h_flex().w_full().flex_none().gap(px(6.)).p(px(5.)).child(picture(item, 32., cx))
                .child(v_flex().flex_1().min_w_0().child(line("info-name", catalog::name(item)).font_weight(FontWeight::SEMIBOLD))
                    .child(div().text_size(px(10.)).text_color(colors::dim()).truncate().child(format!("#{item} · {}", catalog::group_name(item))))))
            .child(div().id("info").flex_1().min_h_0().w_full().overflow_y_scrollbar().child(v_flex().w_full().px(px(5.)).pb(px(5.)).gap(px(5.))
                .child(h_flex().w_full().flex_wrap().gap_x(px(8.)).children(catalog::quick_attributes(item).into_iter().map(|(name, value)| {
                    h_flex().gap(px(3.)).child(muted(name)).child(value)
                })))
                .when(variations.len() > 1, |view| view.child(v_flex().w_full().child(muted(t("Variations", "其他版本"))).children(variations.into_iter().enumerate().map(|(index, other)| {
                    h_flex().w_full().h(px(20.)).gap(px(4.)).child(picture(other, 16., cx))
                        .child(clickable(("variation", index), catalog::name(other)).flex_1().min_w_0().truncate().when(other == item, |view| view.text_color(colors::accent2()))
                            .child(catalog::name(other)).on_click(cx.listener(move |this, _, _, cx| this.look_at(other, cx))))
                        .children(meta_mark(other))
                        .children(row.filter(|_| other != item).map(|picked| mini(("swap", index), t("Swap", "更换")).on_click(cx.listener(move |this, _, _, cx| this.replace(picked, other, cx)))))
                })))))))
    }

    /// Another version in place of a row of the fit.
    pub(super) fn replace(&mut self, picked: Picked, item: u64, cx: &mut Context<Self>) {
        let Some(key) = self.key() else { return };
        self.store.edit(&key, |document| { let _ = model::place(&mut document.fit, Some(picked), item, How::Replace); });
        self.changed(cx);
    }

    /// Characters, damage patterns and targets; one click uses a record for the open fit.
    pub(super) fn records_view(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let library = &self.store.library;
        let refs = self.fit.as_ref().and_then(|id| library.fits.get(id)).map(|fit| fit.refs.clone()).unwrap_or_default();
        let characters = library.characters.values().map(|record| (record.id.clone(), record.name.clone(), tf!("Level {} by default", "默认 {} 级", record.default_level))).collect();
        let damage = library.damage_patterns.values().map(|record| (record.id.clone(), record.name.clone(),
            [record.em, record.thermal, record.kinetic, record.explosive].map(|part| stats::text(part, 0)).join(" / "))).collect();
        let targets = library.target_profiles.values().map(|record| {
            let value = |field: &exfa_format::Presence<f64>| field.as_ref().map_or("—".to_owned(), |value| stats::text(*value, 0));
            (record.id.clone(), record.name.clone(), format!("{} m · {} m/s", value(&record.signature_radius), value(&record.max_velocity)))
        }).collect();
        let list = |which: &'static str, title: &'static str, chosen: String, records: Vec<(String, String, String)>, cx: &mut Context<Self>| {
            section(title, None).children(records.into_iter().enumerate().map(|(index, (id, name, facts))| {
                clickable((which, index), name.clone()).flex().items_center().w_full().h(px(20.)).gap(px(6.)).px(px(4.)).rounded(px(3.))
                    .when(id == chosen, |view| view.bg(colors::selected()).text_color(colors::accent2())).hover(|style| style.bg(colors::hover()))
                    .child(div().flex_1().min_w_0().truncate().child(name)).child(muted(facts))
                    .on_click(cx.listener(move |this, _, _, cx| this.use_record(which, id.clone(), cx)))
            }))
        };
        div().id("records").size_full().overflow_y_scrollbar().child(v_flex().w_full()
            .child(list("character", t("Skills", "技能"), refs.character_id, characters, cx))
            .child(list("damage", t("Incoming damage (EM / thermal / kinetic / explosive)", "承受伤害（电磁 / 热能 / 动能 / 爆炸）"), refs.damage_pattern_id, damage, cx))
            .child(list("target", t("Target", "目标"), refs.target_profile_id, targets, cx)))
    }

    pub(super) fn use_record(&mut self, which: &str, record: String, cx: &mut Context<Self>) {
        let Some(id) = self.fit.clone() else { return };
        self.store.edit_fit(&id, |document| match which {
            "character" => document.refs.character_id = record,
            "damage" => document.refs.damage_pattern_id = record,
            _ => document.refs.target_profile_id = record,
        });
        self.changed(cx);
    }
}
