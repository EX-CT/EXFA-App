//! Left side: fits and fleets, and everything that comes in or goes out.
use super::*;
use exfa_format::{Characters, GroupSide, PackageRootKind};
use gpui_kit::component::{input::Input, menu::DropdownMenu, scroll::ScrollableElement, tab::{Tab, TabBar}};

impl Main {
    pub(super) fn library_view(&self, cx: &mut Context<Self>) -> impl IntoElement {
        v_flex().size_full().gap_2().p_2()
            .child(TabBar::new("library-tabs").segmented().w_full().selected_index(usize::from(self.fleets_shown))
                .child(Tab::new().flex_1().label(format!("配置 {}", self.store.library.fits.len())))
                .child(Tab::new().flex_1().label(format!("舰队 {}", self.store.library.groups.len())))
                .on_click(cx.listener(|this, index: &usize, _, cx| { this.fleets_shown = *index == 1; cx.notify(); })))
            .map(|view| if self.fleets_shown { view.child(self.fleet_list(cx)) } else {
                view.child(Input::new(&self.fit_search).small().cleanable(true)).child(self.fit_list(cx))
            })
    }

    fn fit_list(&self, cx: &mut Context<Self>) -> impl IntoElement {
        if self.fits.is_empty() {
            return hint(if self.store.library.fits.is_empty() { "这里还是空的" } else { "没有找到" }, cx).p_2().into_any_element();
        }
        uniform_list("fits", self.fits.len(), cx.processor(|this, range: std::ops::Range<usize>, _, cx| {
            range.filter_map(|index| Some(this.fit_row(index, this.fits.get(index)?, cx))).collect::<Vec<_>>()
        })).flex_1().w_full().into_any_element()
    }

    fn fit_row(&self, index: usize, row: &FitRow, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let id = row.id.clone();
        let chosen = self.open == Open::Fit(id.clone());
        let theme = cx.theme();
        let (active, hover, muted) = (theme.list_active, theme.list_hover, theme.muted_foreground);
        let join = |side: GroupSide, name: &'static str, label: &'static str, cx: &mut Context<Self>| {
            let id = row.id.clone();
            Button::new((name, index)).xsmall().label(label).on_click(cx.listener(move |this, _, window, cx| {
                cx.stop_propagation();
                this.add_ship(&id, side, window, cx);
            }))
        };
        h_flex().id(("fit", index)).role(Role::Button).aria_label(row.name.clone()).w_full().h(px(44.)).px_2().gap_1().rounded(px(4.)).cursor_pointer()
            .when(chosen, |row| row.bg(active)).hover(|row| row.bg(hover))
            .child(v_flex().flex_1().min_w_0().child(div().truncate().child(row.name.clone())).child(div().text_xs().text_color(muted).truncate().child(row.ship.clone())))
            .when(matches!(self.open, Open::Fleet(_)), |view| view.child(join(GroupSide::Friendly, "join-friendly", "+我方", cx)).child(join(GroupSide::Hostile, "join-hostile", "+对面", cx)))
            .on_click(cx.listener(move |this, _, window, cx| if !matches!(this.open, Open::Fleet(_)) { this.show(Open::Fit(id.clone()), window, cx) }
                else { this.tell("用右边的按钮把它加进舰队；要打开它，先关掉舰队", false, cx) }))
    }

    fn fleet_list(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let mut groups: Vec<_> = self.store.library.groups.values().collect();
        groups.sort_by(|left, right| (&left.name, &left.id).cmp(&(&right.name, &right.id)));
        if groups.is_empty() {
            return hint("还没有舰队。舰队里可以放我方和对面的船，算谁打谁。", cx).p_2().into_any_element();
        }
        let (active, hover) = (cx.theme().list_active, cx.theme().list_hover);
        v_flex().id("fleets").flex_1().min_h_0().w_full().overflow_y_scrollbar().children(groups.into_iter().enumerate().map(|(index, group)| {
            let id = group.id.clone();
            h_flex().id(("fleet", index)).role(Role::Button).aria_label(group.name.clone()).w_full().h(px(32.)).px_2().rounded(px(4.)).cursor_pointer()
                .when(self.open == Open::Fleet(id.clone()), |row| row.bg(active)).hover(|row| row.bg(hover))
                .child(div().truncate().child(group.name.clone()))
                .on_click(cx.listener(move |this, _, window, cx| { this.show(Open::Fleet(id.clone()), window, cx); this.fleets_shown = false; }))
        })).into_any_element()
    }

    pub(super) fn import_button(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let main = cx.entity().downgrade();
        Button::new("import").small().icon(IconName::Download).label("导入").dropdown_menu(move |menu, _, _| {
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
        let (mut last, mut messages, mut bad) = (None, Vec::new(), false);
        for text in texts {
            let result = if text.contains("exfa/package@") { self.install(&text) } else {
                self.read_fits(&text).map(|fits| {
                    let names = fits.iter().map(|fit| fit.name.clone()).collect::<Vec<_>>().join("、");
                    let mut open = Open::Nothing;
                    for fit in fits {
                        open = Open::Fit(fit.id.clone());
                        self.store.put_fit(fit);
                    }
                    (open, format!("导入了 {names}"))
                })
            };
            match result {
                Ok((open, message)) => { last = Some(open); messages.push(message); }
                Err(message) => { bad = true; messages.push(format!("没有导入：{message}")); }
            }
        }
        if let Some(open) = last {
            self.show(open, window, cx);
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

    fn install(&mut self, text: &str) -> Result<(Open, String), String> {
        let package = exfa_format::parse_package(text).map_err(|error| error.message)?;
        let result = self.store.install(&package).map_err(|error| error.message)?;
        let id = result.root.id.clone();
        let open = if result.root.kind == PackageRootKind::Group { Open::Fleet(id) } else { Open::Fit(id) };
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
            .child(Button::new("share").small().icon(IconName::Share2).label("分享").dropdown_menu(move |menu, _, _| {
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
            .when(is_fit, |view| view.child(Button::new("copy").small().icon(IconName::Copy).tooltip("复制一份").accessibility_label("复制一份")
                .on_click(cx.listener(move |this, _, window, cx| if let Some(id) = this.store.copy_fit(&copied) {
                    this.show(Open::Fit(id), window, cx);
                    this.changed(cx);
                }))))
            .child(Button::new("delete").small().icon(IconName::Trash).tooltip("删除（可以撤销）").accessibility_label("删除").on_click(cx.listener(move |this, _, _, cx| {
                if is_fit { this.store.remove_fit(&deleted) } else { this.store.remove_group(&deleted) }
                this.tell("已删除，可以撤销", false, cx);
                this.changed(cx);
            })))
    }

    fn share(&mut self, kind: PackageRootKind, id: &str, characters: Characters, window: &mut Window, cx: &mut Context<Self>) {
        self.take_name(cx);
        let package = match exfa_format::share_package(&self.store.library, kind, id, characters) {
            Ok(package) => package,
            Err(error) => return self.tell(error.message, true, cx),
        };
        let name: String = self.open_name().unwrap_or_default().chars().map(|c| if c.is_control() || "<>:\"/\\|?*".contains(c) { '_' } else { c }).collect();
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
