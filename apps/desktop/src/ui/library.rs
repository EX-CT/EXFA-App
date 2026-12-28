//! The library at the far left: series, fits and fleets; and everything that comes in or goes out.
use super::*;
use crate::series;
use exfa_format::{Characters, GroupSide, PackageRootKind};
use gpui_kit::component::{input::Input, menu::{ContextMenuExt, DropdownMenu}, scroll::ScrollableElement};

pub enum Row {
    /// Above the series and above the fits that are in none.
    Title { series: bool, count: usize },
    Series { id: String, name: SharedString, open: bool, count: usize },
    Folder { path: String, open: bool, count: usize },
    /// `depth` counts from the starting point of its series.
    Fit { id: String, name: SharedString, ship: u64, depth: usize, series: Option<String> },
}

/// Every row of the list is equally high.
const ROW: f32 = 31.;

impl Main {
    pub(super) fn list_fits(&mut self, cx: &mut Context<Self>) {
        let library = &self.store.library;
        let text = self.fit_search.read(cx).value().trim().to_lowercase();
        let has = |own: &str| own.to_lowercase().contains(&text);
        let found = |fit: &exfa_format::FitDocument| {
            let ship = fit.fit.ship.type_id;
            text.is_empty() || has(&fit.name) || has(&catalog::name(ship)) || has(catalog::english_name(ship)) || fit.tags.iter().flatten().any(|tag| has(tag))
        };
        self.fits.clear();
        let mut all: Vec<_> = library.series.values().collect();
        all.sort_by_cached_key(|series| (series.name.clone(), series.id.clone()));
        self.fits.push(Row::Title { series: true, count: all.len() });
        let mut placed = HashSet::new();
        for own in all {
            let nodes = series::tree(library, own);
            placed.extend(nodes.iter().map(|node| node.fit.clone()));
            let named = has(&own.name) || own.notes.as_deref().is_some_and(has) || own.tags.iter().flatten().any(|tag| has(tag));
            let count = nodes.len();
            let nodes: Vec<_> = nodes.into_iter().filter(|node| named || found(&library.fits[&node.fit])).collect();
            if !named && nodes.is_empty() {
                continue;
            }
            let open = !text.is_empty() || !self.folders_closed.contains(&own.id);
            self.fits.push(Row::Series { id: own.id.clone(), name: own.name.clone().into(), open, count });
            if open {
                self.fits.extend(nodes.into_iter().map(|node| {
                    let fit = &library.fits[&node.fit];
                    Row::Fit { name: fit.name.clone().into(), ship: fit.fit.ship.type_id, id: node.fit, depth: node.depth + 1, series: Some(own.id.clone()) }
                }));
            }
        }
        // Fits without a folder last, below all the folders.
        let mut fits: Vec<_> = library.fits.values().filter(|fit| !placed.contains(&fit.id) && found(fit)).collect();
        self.fits.push(Row::Title { series: false, count: fits.len() });
        let folder = |fit: &exfa_format::FitDocument| fit.folder.clone().unwrap_or_default();
        fits.sort_by_cached_key(|fit| (folder(fit).is_empty(), folder(fit), fit.name.clone(), fit.id.clone()));
        for fits in fits.chunk_by(|left, right| folder(left) == folder(right)) {
            let path = folder(fits[0]);
            let open = path.is_empty() || !text.is_empty() || !self.folders_closed.contains(&path);
            if !path.is_empty() {
                self.fits.push(Row::Folder { path, open, count: fits.len() });
            }
            if open {
                self.fits.extend(fits.iter().map(|fit| Row::Fit { id: fit.id.clone(), name: fit.name.clone().into(), ship: fit.fit.ship.type_id, depth: 0, series: None }));
            }
        }
    }

    /// The far left: everything in the folder and how it belongs together. Closed, it is a strip that opens it again.
    pub(super) fn library_column(&self, open: bool, cx: &mut Context<Self>) -> AnyElement {
        if !open {
            return clickable("library-open", t("Open the library", "打开配置库")).w(px(24.)).h_full().flex_none().flex().flex_col().items_center().gap(px(6.)).pt(px(5.)).bg(colors::panel()).border_r_1().border_color(colors::line())
                .text_color(colors::muted()).hover(|style| style.text_color(colors::accent2()).bg(colors::hover())).child("»")
                .on_click(cx.listener(|this, _, _, cx| { this.library_open = Some(true); cx.notify(); })).into_any_element();
        }
        let empty = self.store.library.fits.is_empty().then(|| t("No fits yet. Use New fit above, or import one.", "还没有配置。点上面的“新配置”，或者导入一份。"));
        v_flex().w(px(LIBRARY)).h_full().flex_none().bg(colors::panel()).border_r_1().border_color(colors::line())
            .child(h_flex().w_full().h(px(25.)).flex_none().px(px(6.)).justify_between().border_b_1().border_color(colors::line())
                .child(div().font_weight(FontWeight::BOLD).child(tf!("Library ({})", "配置库 ({})", self.store.library.fits.len())))
                .child(mini("library-close", "«").on_click(cx.listener(|this, _, _, cx| { this.library_open = Some(false); cx.notify(); }))))
            .child(div().w_full().p(px(5.)).child(Input::new(&self.fit_search).xsmall().cleanable(true)))
            .children(empty.map(|text| muted(text).px(px(6.)).pb(px(6.))))
            .child(uniform_list("fits", self.fits.len(), cx.processor(|this, range: std::ops::Range<usize>, _, cx| {
                range.filter_map(|index| Some(this.fit_row(index, this.fits.get(index)?, cx))).collect::<Vec<_>>()
            })).flex_1().min_h_0().w_full())
            .child(self.fleet_list(cx)).into_any_element()
    }

    fn fold(&mut self, key: &str, cx: &mut Context<Self>) {
        if !self.folders_closed.remove(key) {
            self.folders_closed.insert(key.to_owned());
        }
        self.list_fits(cx);
        cx.notify();
    }

    fn fit_row(&self, index: usize, row: &Row, cx: &mut Context<Self>) -> AnyElement {
        let line = |label: SharedString| clickable(("fit", index), label).flex().items_center().w_full().h(px(ROW)).gap(px(6.)).px(px(5.)).hover(|style| style.bg(colors::hover()));
        match row {
            Row::Title { series, count } => h_flex().w_full().h(px(ROW)).px(px(6.)).items_end().pb(px(4.)).justify_between()
                .child(div().text_color(colors::accent()).font_weight(FontWeight::SEMIBOLD).child(match (series, count) {
                    (true, _) => tf!("Series ({count})", "系列 ({count})"),
                    (false, _) => tf!("Not in a series ({count})", "不在系列里 ({count})"),
                }))
                .when(*series, |view| view.child(mini("new-series", t("+ New", "+ 新建")).on_click(cx.listener(|this, _, window, cx| this.new_series(window, cx))))).into_any_element(),
            Row::Series { id, name, open, count } => {
                let (own, folded) = (id.clone(), id.clone());
                line(name.clone()).when(self.series.as_ref() == Some(id), |view| view.bg(colors::selected()))
                    .child(clickable(("series-fold", index), if *open { t("Fold", "收起") } else { t("Unfold", "展开") }).w(px(14.)).flex_none().text_center().text_color(colors::muted()).child(if *open { "▾" } else { "▸" })
                        .on_click(cx.listener(move |this, _, _, cx| { cx.stop_propagation(); this.fold(&folded, cx); })))
                    .child(div().flex_1().min_w_0().truncate().font_weight(FontWeight::SEMIBOLD).child(name.clone()))
                    .child(div().text_size(px(10.)).text_color(colors::muted()).child(count.to_string()))
                    .on_click(cx.listener(move |this, _, window, cx| this.open_series(own.clone(), window, cx))).into_any_element()
            }
            Row::Folder { path, open, count } => {
                let own = path.clone();
                line(path.clone().into()).text_color(colors::muted()).child(if *open { "▾" } else { "▸" }).child(div().flex_1().min_w_0().truncate().child(path.clone()))
                    .child(div().text_size(px(10.)).child(count.to_string())).on_click(cx.listener(move |this, _, _, cx| this.fold(&own, cx))).into_any_element()
            }
            Row::Fit { id, name, ship, depth, series } => {
                let (own, main) = (id.clone(), cx.entity().downgrade());
                let join = |key: &'static str, label: &'static str, side: GroupSide, cx: &mut Context<Self>| {
                    let id = id.clone();
                    mini((key, index), label).on_click(cx.listener(move |this, _, window, cx| {
                        cx.stop_propagation();
                        this.add_ship(&id, side, window, cx);
                    }))
                };
                let (menu_id, inside) = (id.clone(), series.clone());
                let mut all: Vec<_> = self.store.library.series.values().filter(|own| !series::has(own, id)).map(|own| (own.id.clone(), own.name.clone())).collect();
                all.sort_by(|left, right| left.1.cmp(&right.1));
                line(name.clone()).pl(px(5. + *depth as f32 * 12.)).when(self.series.is_none() && self.fit.as_ref() == Some(id), |view| view.bg(colors::selected())).child(picture(*ship, 22., cx))
                    .child(v_flex().flex_1().min_w_0().child(div().line_height(px(16.)).truncate().child(name.clone()))
                        .child(div().text_size(px(10.)).line_height(px(13.)).text_color(colors::muted()).truncate().child(catalog::name(*ship))))
                    .when(self.fleet.is_some() && self.dock_open && self.dock == Dock::Fleet && self.series.is_none(), |view| view
                        .child(join("join-friendly", t("+ Us", "+我方"), GroupSide::Friendly, cx)).child(join("join-hostile", t("+ Them", "+对面"), GroupSide::Hostile, cx)))
                    .on_click(cx.listener(move |this, _, window, cx| this.open_fit(own.clone(), window, cx)))
                    .context_menu(move |menu, window, cx| {
                        let own = menu_id.clone();
                        let menu = choice(menu, &main, t("New version in its series", "在系列里做一个新版本"), false, move |this, window, cx| this.new_version(&own, window, cx));
                        let own = menu_id.clone();
                        let menu = choice(menu, &main, t("Duplicate", "复制一份"), false, move |this, window, cx| if let Some(id) = this.store.copy_fit(&own) {
                            this.open_fit(id, window, cx);
                            this.changed(cx);
                        });
                        let own = menu_id.clone();
                        let menu = choice(menu, &main, t("Add to comparison", "加进对比"), false, move |this, _, cx| this.compare_with(own.clone(), cx)).separator();
                        let (own, all, target) = (menu_id.clone(), all.clone(), main.clone());
                        let menu = menu.submenu(t("Add to series", "加进系列"), window, cx, move |menu, _, _| {
                            let fit = own.clone();
                            let menu = choice(menu.scrollable(true).max_h(px(420.)), &target, t("New series", "新系列"), false, move |this, window, cx| {
                                let name = this.store.library.fits.get(&fit).map(|fit| fit.name.clone());
                                let mut series = exfa_format::new_series(name.as_deref(), None);
                                series::add(&mut series, &fit, None);
                                let id = series.id.clone();
                                this.store.put_series(series);
                                this.open_series(id, window, cx);
                                this.changed(cx);
                            });
                            all.iter().fold(menu, |menu, (id, name)| {
                                let (id, fit) = (id.clone(), own.clone());
                                choice(menu, &target, name.clone(), false, move |this, _, cx| {
                                    this.store.edit_series(&id, |series| series::add(series, &fit, None));
                                    this.changed(cx);
                                })
                            })
                        });
                        let menu = match inside.clone() {
                            Some(series) => {
                                let own = menu_id.clone();
                                choice(menu, &main, t("Take out of the series", "移出系列（配置还在）"), false, move |this, _, cx| {
                                    this.store.edit_series(&series, |series| series::remove(series, &own));
                                    this.changed(cx);
                                })
                            }
                            None => menu,
                        };
                        let own = menu_id.clone();
                        choice(menu.separator(), &main, t("Delete (can be undone)", "删除（可以撤销）"), false, move |this, _, cx| {
                            this.store.remove_fit(&own);
                            this.tell(t("Deleted. Undo brings it back", "已删除，可以撤销"), false, cx);
                            this.changed(cx);
                        })
                    }).into_any_element()
            }
        }
    }

    fn fleet_list(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let mut groups: Vec<_> = self.store.library.groups.values().collect();
        groups.sort_by(|left, right| (&left.name, &left.id).cmp(&(&right.name, &right.id)));
        let empty = groups.is_empty();
        v_flex().w_full().flex_none().max_h(px(220.)).border_t_1().border_color(colors::line())
            .child(div().px(px(6.)).py(px(4.)).text_color(colors::accent()).font_weight(FontWeight::SEMIBOLD).child(tf!("Fleets ({})", "舰队 ({})", groups.len())))
            .when(empty, |view| view.child(muted(t("Put ships on both sides and see who beats whom.", "放进我方和对面的船，算谁打谁。")).px(px(6.)).pb(px(5.))))
            .child(div().id("fleets").min_h_0().w_full().overflow_y_scrollbar().children(groups.into_iter().enumerate().map(|(index, group)| {
                let id = group.id.clone();
                clickable(("fleet", index), group.name.clone()).flex().items_center().w_full().h(px(22.)).gap(px(6.)).px(px(6.)).hover(|style| style.bg(colors::hover()))
                    .when(self.fleet.as_ref() == Some(&id), |row| row.bg(colors::selected()))
                    .child(div().flex_1().min_w_0().truncate().child(group.name.clone())).child(muted(tf!("{} groups", "{} 组船", group.actors.len())))
                    .on_click(cx.listener(move |this, _, window, cx| { this.series = None; this.open_fleet(id.clone(), window, cx) }))
            })))
    }

    pub(super) fn import_button(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let main = cx.entity().downgrade();
        Button::new("import").xsmall().outline().dropdown_caret(true).label(t("Import", "导入")).dropdown_menu(move |menu, _, _| {
            let menu = choice(menu, &main, t("Paste (EFT, DNA, XML or a package)", "粘贴（EFT、DNA、XML 或配置包）"), false, |this, window, cx| {
                let text = cx.read_from_clipboard().and_then(|item| item.text()).unwrap_or_default();
                this.import(vec![text], window, cx);
            });
            choice(menu, &main, t("Choose files…", "选择文件…"), false, |this, window, cx| this.import_files(window, cx))
        })
    }

    fn import_files(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let answer = cx.prompt_for_paths(PathPromptOptions { files: true, directories: false, multiple: true, prompt: Some(t("Import", "导入").into()) });
        cx.spawn_in(window, async move |this, cx| {
            let Ok(Ok(Some(paths))) = answer.await else { return };
            let read = cx.background_executor().spawn(async move { paths.iter().map(std::fs::read_to_string).collect::<Result<Vec<_>, _>>() }).await;
            let _ = this.update_in(cx, |this, window, cx| match read {
                Ok(texts) => this.import(texts, window, cx),
                Err(error) => this.tell(tf!("This file cannot be read: {error}", "读不了这个文件：{error}"), true, cx),
            });
        }).detach();
    }

    /// Packages, fit documents and the text formats of the game and other tools.
    pub fn import(&mut self, texts: Vec<String>, window: &mut Window, cx: &mut Context<Self>) {
        let (mut last, mut messages, mut bad) = (Vec::new(), Vec::new(), false);
        for text in texts {
            let result = if text.contains("exfa/package@") { self.install(&text) } else {
                self.read_fits(&text).map(|fits| {
                    let names = fits.iter().map(|fit| fit.name.clone()).collect::<Vec<_>>().join(t(", ", "、"));
                    let mut id = String::new();
                    for fit in fits {
                        id = fit.id.clone();
                        self.store.put_fit(fit);
                    }
                    ((PackageRootKind::Fit, id), tf!("Imported {names}", "导入了 {names}"))
                })
            };
            match result {
                Ok((open, message)) => { last.push(open); messages.push(message); }
                Err(message) => { bad = true; messages.push(tf!("Not imported: {message}", "没有导入：{message}")); }
            }
        }
        if let Some((kind, id)) = last.pop() {
            if kind == PackageRootKind::Group { self.open_fleet(id, window, cx) } else { self.open_fit(id, window, cx) }
            self.changed(cx);
        }
        self.tell(messages.join(t("; ", "；")), bad, cx);
    }

    fn read_fits(&self, text: &str) -> Result<Vec<exfa_format::FitDocument>, String> {
        let document = serde_json::from_str::<Value>(text).ok().filter(|value| value["format"].as_str().is_some_and(|format| format.starts_with("exfa/")));
        let Some(document) = document else { return model::import_text(text) };
        let mut fit = exfa_format::migrate_fit_document(document, &model::new_id()).map_err(|error| error.message)?;
        if self.store.library.fits.contains_key(&fit.id) {
            fit.id = model::new_id();
        }
        Ok(vec![fit])
    }

    fn install(&mut self, text: &str) -> Result<((PackageRootKind, String), String), String> {
        let package = exfa_format::parse_package(text).map_err(|error| error.message)?;
        let result = self.store.install(&package).map_err(|error| error.message)?;
        let open = (result.root.kind.clone(), result.root.id.clone());
        let message = match (result.added.len(), result.updated.len(), result.kept.len()) {
            (0, 0, 0) => t("Already here, nothing changed", "已经有了，没有变化").to_owned(),
            (added, updated, 0) => tf!("{added} added, {updated} updated", "新增 {added} 项，更新 {updated} 项"),
            (added, updated, kept) => tf!("{added} added, {updated} updated; {kept} that you changed were left alone", "新增 {added} 项，更新 {updated} 项；你改过的 {kept} 项没有动"),
        };
        Ok((open, message))
    }

    /// Copy, share and delete, for the open fit or fleet.
    pub(super) fn share_buttons(&self, kind: PackageRootKind, id: &str, cx: &mut Context<Self>) -> impl IntoElement {
        let main = cx.entity().downgrade();
        let own = id.to_owned();
        let is_fit = kind == PackageRootKind::Fit;
        let (copied, deleted) = (id.to_owned(), id.to_owned());
        h_flex().gap_1().flex_none()
            .child(Button::new(if is_fit { "share" } else { "share-fleet" }).xsmall().outline().dropdown_caret(true).label(t("Share", "分享")).dropdown_menu(move |menu, _, _| {
                let menu = if is_fit {
                    let id = own.clone();
                    choice(menu, &main, t("Copy as EFT text (works in the game)", "复制成 EFT 文字（游戏里能用）"), false, move |this, _, cx| match model::eft_text(&this.store.library, &id) {
                        Ok(text) => { cx.write_to_clipboard(ClipboardItem::new_string(text)); this.tell(t("Copied", "已复制"), false, cx); }
                        Err(problem) => this.tell(problem, true, cx),
                    })
                } else { menu };
                let (id, with_skills) = (own.clone(), own.clone());
                let (kind, kind_too) = if is_fit { (PackageRootKind::Fit, PackageRootKind::Fit) } else { (PackageRootKind::Group, PackageRootKind::Group) };
                let menu = choice(menu, &main, t("Save as a package file…", "存成配置包文件…"), false, move |this, window, cx| this.share(kind.clone(), &id, Characters::None, window, cx));
                choice(menu, &main, t("Save as a package file with my skill levels…", "存成配置包文件，带上我的技能等级…"), false, move |this, window, cx| this.share(kind_too.clone(), &with_skills, Characters::Skills, window, cx))
            }))
            .when(is_fit, |view| view.child(mini("copy", t("Duplicate", "复制"))
                .on_click(cx.listener(move |this, _, window, cx| if let Some(id) = this.store.copy_fit(&copied) {
                    this.open_fit(id, window, cx);
                    this.changed(cx);
                }))))
            .child(mini(if is_fit { "delete" } else { "delete-fleet" }, t("Delete", "删除")).on_click(cx.listener(move |this, _, _, cx| {
                if is_fit { this.store.remove_fit(&deleted) } else { this.store.remove_group(&deleted) }
                this.tell(t("Deleted. Undo brings it back", "已删除，可以撤销"), false, cx);
                this.changed(cx);
            })))
    }

    fn share(&mut self, kind: PackageRootKind, id: &str, characters: Characters, window: &mut Window, cx: &mut Context<Self>) {
        self.take_names(cx);
        let package = match exfa_format::share_package(&self.store.library, kind.clone(), id, characters) {
            Ok(package) => package,
            Err(error) => return self.tell(error.message, true, cx),
        };
        let name = if kind == PackageRootKind::Group { self.group_name() } else { self.fit_name() };
        let name: String = name.unwrap_or_default().chars().map(|c| if c.is_control() || "<>:\"/\\|?*".contains(c) { '_' } else { c }).collect();
        let answer = cx.prompt_for_new_path(&dirs::download_dir().unwrap_or_default(), Some(&format!("{name}.exfa.json")));
        cx.spawn_in(window, async move |this, cx| {
            let Ok(Ok(Some(path))) = answer.await else { return };
            let text = serde_json::to_string_pretty(&package).unwrap_or_default();
            let shown = path.display().to_string();
            let written = cx.background_executor().spawn(async move { std::fs::write(path, text) }).await;
            let _ = this.update(cx, |this, cx| match written {
                Ok(()) => this.tell(tf!("Saved: {shown}", "存好了：{shown}"), false, cx),
                Err(error) => this.tell(tf!("Not saved: {error}", "没有存上：{error}"), true, cx),
            });
        }).detach();
    }
}
