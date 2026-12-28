//! Left column, fits and fleets, and everything that comes in or goes out.
use super::*;
use exfa_format::{Characters, GroupSide, PackageRootKind};
use gpui_kit::component::{input::Input, menu::{ContextMenuExt, DropdownMenu}, scroll::ScrollableElement};

pub enum Row {
    Folder { path: String, open: bool, count: usize },
    Fit { id: String, name: SharedString, ship: u64 },
}

impl Main {
    pub(super) fn list_fits(&mut self, cx: &mut Context<Self>) {
        let text = self.fit_search.read(cx).value().trim().to_lowercase();
        let has = |own: &str| own.to_lowercase().contains(&text);
        let mut fits: Vec<_> = self.store.library.fits.values().filter(|fit| {
            let ship = fit.fit.ship.type_id;
            text.is_empty() || has(&fit.name) || has(&catalog::name(ship)) || has(catalog::english_name(ship)) || fit.tags.iter().flatten().any(|tag| has(tag))
        }).collect();
        // Fits without a folder last, below all the folders.
        let folder = |fit: &exfa_format::FitDocument| fit.folder.clone().unwrap_or_default();
        fits.sort_by_cached_key(|fit| (folder(fit).is_empty(), folder(fit), fit.name.clone(), fit.id.clone()));
        self.fits.clear();
        for fits in fits.chunk_by(|left, right| folder(left) == folder(right)) {
            let path = folder(fits[0]);
            let open = path.is_empty() || !text.is_empty() || !self.folders_closed.contains(&path);
            if !path.is_empty() {
                self.fits.push(Row::Folder { path, open, count: fits.len() });
            }
            if open {
                self.fits.extend(fits.iter().map(|fit| Row::Fit { id: fit.id.clone(), name: fit.name.clone().into(), ship: fit.fit.ship.type_id }));
            }
        }
    }

    pub(super) fn library_view(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let empty = if self.store.library.fits.is_empty() { Some("还没有配置。点上面的“新配置”，或者导入一份。") } else if self.fits.is_empty() { Some("没有找到") } else { None };
        v_flex().size_full()
            .child(div().w_full().p(px(5.)).child(Input::new(&self.fit_search).xsmall().cleanable(true)))
            .children(empty.map(|text| muted(text).px(px(6.))))
            .child(uniform_list("fits", self.fits.len(), cx.processor(|this, range: std::ops::Range<usize>, _, cx| {
                range.filter_map(|index| Some(this.fit_row(index, this.fits.get(index)?, cx))).collect::<Vec<_>>()
            })).flex_1().min_h_0().w_full())
            .child(self.fleet_list(cx))
    }

    fn fit_row(&self, index: usize, row: &Row, cx: &mut Context<Self>) -> AnyElement {
        let line = |label: SharedString| clickable(("fit", index), label).flex().items_center().w_full().h(px(30.)).gap(px(6.)).px(px(5.)).hover(|style| style.bg(colors::hover()));
        match row {
            Row::Folder { path, open, count } => {
                let own = path.clone();
                line(path.clone().into()).text_color(colors::muted()).child(if *open { "▾" } else { "▸" }).child(div().flex_1().min_w_0().truncate().child(path.clone()))
                    .child(div().text_size(px(10.)).child(count.to_string()))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if !this.folders_closed.remove(&own) {
                            this.folders_closed.insert(own.clone());
                        }
                        this.list_fits(cx);
                        cx.notify();
                    })).into_any_element()
            }
            Row::Fit { id, name, ship } => {
                let (own, main) = (id.clone(), cx.entity().downgrade());
                let join = |key: &'static str, label: &'static str, side: GroupSide, cx: &mut Context<Self>| {
                    let id = id.clone();
                    mini((key, index), label).on_click(cx.listener(move |this, _, window, cx| {
                        cx.stop_propagation();
                        this.add_ship(&id, side, window, cx);
                    }))
                };
                let menu_id = id.clone();
                line(name.clone()).when(self.fit.as_ref() == Some(id), |view| view.bg(colors::selected())).child(picture(*ship, 26., cx))
                    .child(v_flex().flex_1().min_w_0().line_height(px(13.)).child(div().truncate().child(name.clone()))
                        .child(div().text_size(px(10.)).text_color(colors::muted()).truncate().child(catalog::name(*ship))))
                    .when(self.fleet.is_some() && self.dock_open && self.dock == Dock::Fleet, |view| view
                        .child(join("join-friendly", "+我方", GroupSide::Friendly, cx)).child(join("join-hostile", "+对面", GroupSide::Hostile, cx)))
                    .on_click(cx.listener(move |this, _, window, cx| this.open_fit(own.clone(), window, cx)))
                    .context_menu(move |menu, _, _| {
                        let (compared, copied, removed) = (menu_id.clone(), menu_id.clone(), menu_id.clone());
                        let menu = choice(menu, &main, "加进对比", false, move |this, _, cx| this.compare_with(compared.clone(), cx));
                        let menu = choice(menu, &main, "复制一份", false, move |this, window, cx| if let Some(id) = this.store.copy_fit(&copied) {
                            this.open_fit(id, window, cx);
                            this.changed(cx);
                        });
                        choice(menu, &main, "删除（可以撤销）", false, move |this, _, cx| {
                            this.store.remove_fit(&removed);
                            this.tell("已删除，可以撤销", false, cx);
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
            .child(div().px(px(6.)).py(px(4.)).text_color(colors::accent()).font_weight(FontWeight::SEMIBOLD).child(format!("舰队 ({})", groups.len())))
            .when(empty, |view| view.child(muted("放进我方和对面的船，算谁打谁。").px(px(6.)).pb(px(5.))))
            .child(div().id("fleets").min_h_0().w_full().overflow_y_scrollbar().children(groups.into_iter().enumerate().map(|(index, group)| {
                let id = group.id.clone();
                clickable(("fleet", index), group.name.clone()).flex().items_center().w_full().h(px(22.)).gap(px(6.)).px(px(6.)).hover(|style| style.bg(colors::hover()))
                    .when(self.fleet.as_ref() == Some(&id), |row| row.bg(colors::selected()))
                    .child(div().flex_1().min_w_0().truncate().child(group.name.clone())).child(muted(format!("{} 组船", group.actors.len())))
                    .on_click(cx.listener(move |this, _, window, cx| this.open_fleet(id.clone(), window, cx)))
            })))
    }

    pub(super) fn import_button(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let main = cx.entity().downgrade();
        Button::new("import").xsmall().outline().dropdown_caret(true).label("导入").dropdown_menu(move |menu, _, _| {
            let menu = choice(menu, &main, "粘贴（EFT、DNA、XML 或配置包）", false, |this, window, cx| {
                let text = cx.read_from_clipboard().and_then(|item| item.text()).unwrap_or_default();
                this.import(vec![text], window, cx);
            });
            choice(menu, &main, "选择文件…", false, |this, window, cx| this.import_files(window, cx))
        })
    }

    fn import_files(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let answer = cx.prompt_for_paths(PathPromptOptions { files: true, directories: false, multiple: true, prompt: Some("导入".into()) });
        cx.spawn_in(window, async move |this, cx| {
            let Ok(Ok(Some(paths))) = answer.await else { return };
            let read = cx.background_executor().spawn(async move { paths.iter().map(std::fs::read_to_string).collect::<Result<Vec<_>, _>>() }).await;
            let _ = this.update_in(cx, |this, window, cx| match read {
                Ok(texts) => this.import(texts, window, cx),
                Err(error) => this.tell(format!("读不了这个文件：{error}"), true, cx),
            });
        }).detach();
    }

    /// Packages, fit documents and the text formats of the game and other tools.
    pub fn import(&mut self, texts: Vec<String>, window: &mut Window, cx: &mut Context<Self>) {
        let (mut last, mut messages, mut bad) = (Vec::new(), Vec::new(), false);
        for text in texts {
            let result = if text.contains("exfa/package@") { self.install(&text) } else {
                self.read_fits(&text).map(|fits| {
                    let names = fits.iter().map(|fit| fit.name.clone()).collect::<Vec<_>>().join("、");
                    let mut id = String::new();
                    for fit in fits {
                        id = fit.id.clone();
                        self.store.put_fit(fit);
                    }
                    ((PackageRootKind::Fit, id), format!("导入了 {names}"))
                })
            };
            match result {
                Ok((open, message)) => { last.push(open); messages.push(message); }
                Err(message) => { bad = true; messages.push(format!("没有导入：{message}")); }
            }
        }
        if let Some((kind, id)) = last.pop() {
            if kind == PackageRootKind::Group { self.open_fleet(id, window, cx) } else { self.open_fit(id, window, cx) }
            self.side = Side::Fits;
            self.changed(cx);
        }
        self.tell(messages.join("；"), bad, cx);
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
            (0, 0, 0) => "已经有了，没有变化".to_owned(),
            (added, updated, 0) => format!("新增 {added} 项，更新 {updated} 项"),
            (added, updated, kept) => format!("新增 {added} 项，更新 {updated} 项；你改过的 {kept} 项没有动"),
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
            .child(Button::new(if is_fit { "share" } else { "share-fleet" }).xsmall().outline().dropdown_caret(true).label("分享").dropdown_menu(move |menu, _, _| {
                let menu = if is_fit {
                    let id = own.clone();
                    choice(menu, &main, "复制成 EFT 文字（游戏里能用）", false, move |this, _, cx| match model::eft_text(&this.store.library, &id) {
                        Ok(text) => { cx.write_to_clipboard(ClipboardItem::new_string(text)); this.tell("已复制", false, cx); }
                        Err(problem) => this.tell(problem, true, cx),
                    })
                } else { menu };
                let (id, with_skills) = (own.clone(), own.clone());
                let (kind, kind_too) = if is_fit { (PackageRootKind::Fit, PackageRootKind::Fit) } else { (PackageRootKind::Group, PackageRootKind::Group) };
                let menu = choice(menu, &main, "存成配置包文件…", false, move |this, window, cx| this.share(kind.clone(), &id, Characters::None, window, cx));
                choice(menu, &main, "存成配置包文件，带上我的技能等级…", false, move |this, window, cx| this.share(kind_too.clone(), &with_skills, Characters::Skills, window, cx))
            }))
            .when(is_fit, |view| view.child(mini("copy", "复制")
                .on_click(cx.listener(move |this, _, window, cx| if let Some(id) = this.store.copy_fit(&copied) {
                    this.open_fit(id, window, cx);
                    this.changed(cx);
                }))))
            .child(mini(if is_fit { "delete" } else { "delete-fleet" }, "删除").on_click(cx.listener(move |this, _, _, cx| {
                if is_fit { this.store.remove_fit(&deleted) } else { this.store.remove_group(&deleted) }
                this.tell("已删除，可以撤销", false, cx);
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
                Ok(()) => this.tell(format!("存好了：{shown}"), false, cx),
                Err(error) => this.tell(format!("没有存上：{error}"), true, cx),
            });
        }).detach();
    }
}
