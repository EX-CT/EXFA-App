//! The library at the far left: collections, sets, fits with their variants, and fleets; and everything that comes in or goes out.
use super::{place::{all_places, is_set}, *};
use exfa_format::{list_collections, Characters, GroupSide, PackageRootKind, Place};
use gpui_kit::component::{input::Input, menu::{ContextMenuExt, DropdownMenu}, scroll::ScrollableElement};

pub enum Row {
    /// Above the collections and above the fits that are in none.
    Title { sorted: bool, count: usize },
    /// A collection, or a set in it.
    Place { folder: String, name: SharedString, open: bool, count: usize },
    /// `open` says whether its variants are listed below; None when it has none.
    Fit { id: String, name: SharedString, ship: u64, depth: usize, open: Option<bool> },
    Variant { key: Key, name: SharedString, depth: usize },
}

/// What the mouse carries through the library.
#[derive(Clone, Debug)]
enum Dragged {
    Fit(String),
    Place(String),
}

struct Carried(SharedString);
impl Render for Carried {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().px(px(8.)).py(px(3.)).rounded(px(3.)).bg(colors::panel2()).border_1().border_color(colors::accent()).text_xs().text_color(colors::fg()).child(self.0.clone())
    }
}

/// Every row of the list is equally high.
const ROW: f32 = 31.;

impl Main {
    pub(super) fn list_fits(&mut self, cx: &mut Context<Self>) {
        let library = &self.store.library;
        let text = self.fit_search.read(cx).value().trim().to_lowercase();
        let has = |own: &str| own.to_lowercase().contains(&text);
        let found = |fit: &FitDocument| {
            let ship = fit.fit.ship.type_id;
            text.is_empty() || has(&fit.name) || has(levels::fit_name(fit)) || has(&catalog::name(ship)) || has(catalog::english_name(ship)) || fit.tags.iter().flatten().any(|tag| has(tag))
                || fit.variants.iter().any(|variant| has(&variant.name) || has(levels::part_name(fit, Some(&variant.id))))
        };
        let mut rows = Vec::new();
        let list = |ids: &[String], all: bool, depth: usize, rows: &mut Vec<Row>| for fit in ids.iter().map(|id| &library.fits[id]).filter(|fit| all || found(fit)) {
            // The variants of the fit on screen are always there.
            let open = self.variants_open.contains(&fit.id) || self.fit.as_ref() == Some(&fit.id) && self.variant.is_some();
            rows.push(Row::Fit { id: fit.id.clone(), name: levels::fit_name(fit).to_owned().into(), ship: fit.fit.ship.type_id, depth, open: (!fit.variants.is_empty()).then_some(open) });
            if open {
                rows.extend(fit.variants.iter().map(|variant| Row::Variant { key: Key::variant(&fit.id, &variant.id), name: levels::part_name(fit, Some(&variant.id)).to_owned().into(), depth: depth + 1 }));
            }
        };
        let named = |place: &Place| !text.is_empty() && (has(levels::place_name(place)) || has(levels::place_notes(place)));
        let is_open = |place: &Place| !text.is_empty() || !self.folders_closed.contains(&place.folder);
        let row = |place: &Place, count: usize| Row::Place { folder: place.folder.clone(), name: levels::place_name(place).to_owned().into(), open: is_open(place), count };
        let places = list_collections(library);
        rows.push(Row::Title { sorted: true, count: places.collections.len() });
        for own in &places.collections {
            let all = named(&own.place);
            let mut below = Vec::new();
            for set in &own.sets {
                let all = all || named(set);
                let mut fits = Vec::new();
                list(&set.fits, all, 2, &mut fits);
                if text.is_empty() || all || !fits.is_empty() {
                    below.push(row(set, set.fits.len()));
                    if is_open(set) { below.extend(fits) }
                }
            }
            list(&own.place.fits, all, 1, &mut below);
            if text.is_empty() || all || !below.is_empty() {
                rows.push(row(&own.place, own.place.fits.len() + own.sets.iter().map(|set| set.fits.len()).sum::<usize>()));
                if is_open(&own.place) { rows.extend(below) }
            }
        }
        rows.push(Row::Title { sorted: false, count: places.fits.len() });
        list(&places.fits, false, 0, &mut rows);
        self.fits = rows;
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
        let main = cx.entity().downgrade();
        match row {
            Row::Title { sorted, count } => {
                let sorted = *sorted;
                h_flex().id(("library-title", index)).w_full().h(px(ROW)).px(px(6.)).items_end().pb(px(4.)).justify_between()
                    .child(div().text_color(colors::accent()).font_weight(FontWeight::SEMIBOLD).child(if sorted { tf!("Collections ({count})", "合集 ({count})") } else { tf!("Unsorted ({count})", "未归类 ({count})") }))
                    .when(sorted, |view| view.child(mini("new-collection", t("+ New", "+ 新建")).on_click(cx.listener(|this, _, window, cx| this.new_place(None, window, cx)))))
                    .when(!sorted, |view| view.drag_over::<Dragged>(|style, _, _, _| style.bg(colors::selected())).on_drop(cx.listener(|this, dragged: &Dragged, _, cx| if let Dragged::Fit(id) = dragged { this.file_fit(id, None, cx) })))
                    .into_any_element()
            }
            Row::Place { folder, name, open, count } => {
                let (own, folded, onto, set) = (folder.clone(), folder.clone(), folder.clone(), is_set(folder));
                line(name.clone()).pl(px(if set { 17. } else { 5. })).when(self.place.as_ref() == Some(folder), |view| view.bg(colors::selected()))
                    .child(clickable(("place-fold", index), if *open { t("Fold", "收起") } else { t("Unfold", "展开") }).w(px(14.)).flex_none().text_center().text_color(colors::muted()).child(if *open { "▾" } else { "▸" })
                        .on_click(cx.listener(move |this, _, _, cx| { cx.stop_propagation(); this.fold(&folded, cx); })))
                    .child(div().flex_1().min_w_0().truncate().when(!set, |view| view.font_weight(FontWeight::SEMIBOLD)).child(name.clone()))
                    .child(div().text_size(px(10.)).text_color(colors::muted()).child(count.to_string()))
                    .on_click(cx.listener(move |this, _, window, cx| this.show_place(own.clone(), window, cx)))
                    .on_drag(Dragged::Place(folder.clone()), { let name = name.clone(); move |_, _, _, cx| { let name = name.clone(); cx.new(|_| Carried(name)) } })
                    .drag_over::<Dragged>(|style, _, _, _| style.bg(colors::selected()))
                    .on_drop(cx.listener(move |this, dragged: &Dragged, _, cx| match dragged {
                        Dragged::Fit(id) => this.file_fit(id, Some(&onto), cx),
                        Dragged::Place(from) => {
                            // A set or collection goes into the collection it is dropped on, or the one that holds the set.
                            let into = onto.split('/').next().unwrap_or_default();
                            let own = from.rsplit('/').next().unwrap_or_default();
                            if from != into && *from != onto { this.move_place(from, &format!("{into}/{own}"), cx) }
                        }
                    }))
                    .context_menu(self.place_menu(folder.clone(), main)).into_any_element()
            }
            Row::Fit { id, name, ship, depth, open } => {
                let (key, folded) = (Key::main(id.as_str()), id.clone());
                line(name.clone()).pl(px(5. + *depth as f32 * 12.)).when(self.place.is_none() && self.key().as_ref() == Some(&key), |view| view.bg(colors::selected())).child(picture(*ship, 22., cx))
                    .child(v_flex().flex_1().min_w_0().child(div().line_height(px(16.)).truncate().child(name.clone()))
                        .child(div().text_size(px(10.)).line_height(px(13.)).text_color(colors::muted()).truncate().child(catalog::name(*ship))))
                    .children(self.join_buttons(index, &key, cx))
                    .children(open.map(|open| mini(("variants-fold", index), if open { "▾" } else { "▸" }).on_click(cx.listener(move |this, _, _, cx| {
                        cx.stop_propagation();
                        if !this.variants_open.remove(&folded) { this.variants_open.insert(folded.clone()); }
                        this.list_fits(cx);
                        cx.notify();
                    }))))
                    .on_drag(Dragged::Fit(id.clone()), { let name = name.clone(); move |_, _, _, cx| { let name = name.clone(); cx.new(|_| Carried(name)) } })
                    .on_click({ let key = key.clone(); cx.listener(move |this, _, window, cx| this.open(key.clone(), window, cx)) })
                    .context_menu(self.fit_menu(key, main)).into_any_element()
            }
            Row::Variant { key, name, depth } => {
                let own = key.clone();
                line(name.clone()).pl(px(9. + *depth as f32 * 12.)).when(self.place.is_none() && self.key().as_ref() == Some(key), |view| view.bg(colors::selected()))
                    .child(div().flex_none().text_color(colors::dim()).child("└")).child(div().flex_1().min_w_0().truncate().child(name.clone()))
                    .children(self.join_buttons(index, key, cx))
                    .on_click(cx.listener(move |this, _, window, cx| this.open(own.clone(), window, cx)))
                    .context_menu(self.fit_menu(key.clone(), main)).into_any_element()
            }
        }
    }

    /// While a fleet is open: puts a fit on one of its sides.
    fn join_buttons(&self, index: usize, key: &Key, cx: &mut Context<Self>) -> Vec<AnyElement> {
        if self.fleet.is_none() || !self.dock_open || self.dock != Dock::Fleet || self.place.is_some() {
            return Vec::new();
        }
        [("join-friendly", t("+ Us", "+我方"), GroupSide::Friendly), ("join-hostile", t("+ Them", "+对面"), GroupSide::Hostile)].into_iter().map(|(name, label, side)| {
            let key = key.clone();
            mini((name, index), label).on_click(cx.listener(move |this, _, window, cx| {
                cx.stop_propagation();
                this.add_ship(&key, side, window, cx);
            })).into_any_element()
        }).collect()
    }

    /// The menu of a collection or set.
    fn place_menu(&self, folder: String, main: WeakEntity<Main>) -> impl Fn(PopupMenu, &mut Window, &mut Context<PopupMenu>) -> PopupMenu + 'static {
        let set = is_set(&folder);
        // A set goes into another collection; a collection without sets can become one.
        let places = list_collections(&self.store.library).collections;
        let whole = set || places.iter().any(|own| own.place.folder == folder && own.sets.is_empty());
        let home = folder.split('/').next().unwrap_or_default().to_owned();
        let targets: Vec<_> = places.iter().filter(|own| whole && own.place.folder != home).map(|own| (own.place.folder.clone(), levels::place_name(&own.place).to_owned())).collect();
        move |menu, window, cx| {
            let with = |menu: PopupMenu, label: &'static str, run: fn(&mut Main, &str, &mut Window, &mut Context<Main>)| {
                let folder = folder.clone();
                choice(menu, &main, label, false, move |this, window, cx| run(this, &folder, window, cx))
            };
            let menu = if set { menu } else { with(menu, t("New set in it", "在里面新建一个组"), |this, folder, window, cx| this.new_place(Some(folder), window, cx)) };
            let menu = with(menu, t("New fit in it", "在里面新建一个配置"), |this, folder, window, cx| { this.close_place(cx); this.new_in = Some(folder.to_owned()); this.look_for_hull(window, cx); });
            let menu = with(menu, t("Name and notes", "改名字和备注"), |this, folder, window, cx| { this.show_place(folder.to_owned(), window, cx); this.line(What::PlaceName).focus_handle(cx).focus(window, cx); }).separator();
            let menu = if targets.is_empty() { menu } else {
                let (targets, main, folder) = (targets.clone(), main.clone(), folder.clone());
                menu.submenu(t("Move into", "移进"), window, cx, move |menu, _, _| targets.iter().fold(menu.scrollable(true).max_h(px(420.)), |menu, (to, name)| {
                    let (folder, to) = (folder.clone(), format!("{to}/{}", folder.rsplit('/').next().unwrap_or_default()));
                    choice(menu, &main, name.clone(), false, move |this, _, cx| this.move_place(&folder, &to, cx))
                }))
            };
            let menu = if !set { menu } else {
                let own = folder.rsplit('/').next().unwrap_or_default().to_owned();
                let folder = folder.clone();
                choice(menu, &main, t("Make it a collection", "提成一个合集"), false, move |this, _, cx| this.move_place(&folder, &own, cx))
            };
            let menu = with(menu, t("Share as one file…", "打包分享…"), |this, folder, window, cx| this.share(PackageRootKind::Folder, folder, Characters::None, window, cx)).separator();
            let menu = with(menu, t("Dissolve, keep the fits", "解散，配置留下"), |this, folder, _, cx| this.dissolve_place(folder, cx));
            with(menu, t("Delete with all its fits (can be undone)", "连同里面的配置一起删除（可以撤销）"), |this, folder, _, cx| this.remove_place(folder, cx))
        }
    }

    /// The menu of a fit or of one of its variants.
    pub(super) fn fit_menu(&self, key: Key, main: WeakEntity<Main>) -> impl Fn(PopupMenu, &mut Window, &mut Context<PopupMenu>) -> PopupMenu + 'static {
        let places = all_places(&self.store.library);
        let folder = self.store.library.fits.get(&key.fit).and_then(|fit| fit.folder.clone()).filter(|folder| !folder.is_empty());
        let several = self.store.library.fits.get(&key.fit).is_some_and(|fit| !fit.variants.is_empty());
        move |menu, window, cx| {
            let with = |menu: PopupMenu, label: &'static str, run: fn(&mut Main, &Key, &mut Window, &mut Context<Main>)| {
                let key = key.clone();
                choice(menu, &main, label, false, move |this, window, cx| run(this, &key, window, cx))
            };
            let menu = with(menu, t("New variant from it", "从它做一个变体"), |this, key, window, cx| this.new_variant(key, window, cx));
            let menu = with(menu, if key.variant.is_some() { t("Copy as a fit of its own", "复制成单独的配置") } else { t("Duplicate", "复制一份") }, |this, key, window, cx| this.copy(key, window, cx));
            let menu = with(menu, t("Name and notes", "改名字和备注"), |this, key, window, cx| {
                this.open(key.clone(), window, cx);
                this.show_about(cx);
                let field = if key.variant.is_some() { What::PartName } else { What::FitName };
                this.line(field).focus_handle(cx).focus(window, cx);
            });
            let menu = with(menu, t("Add to comparison", "加进对比"), |this, key, _, cx| this.compare_with([key.clone()], cx));
            let menu = if several && key.variant.is_none() {
                with(menu, t("Compare all its variants", "对比它的所有变体"), |this, key, window, cx| this.compare_variants(&key.fit, window, cx))
            } else { menu }.separator();
            if key.variant.is_some() {
                return with(menu, t("Delete this variant (can be undone)", "删除这个变体（可以撤销）"), |this, key, window, cx| this.remove_variant(key, window, cx));
            }
            let (places, target, id, now) = (places.clone(), main.clone(), key.fit.clone(), folder.clone());
            let menu = menu.submenu(t("Move to", "移到"), window, cx, move |menu, _, _| places.iter().fold(menu.scrollable(true).max_h(px(420.)), |menu, (folder, name)| {
                let (id, to) = (id.clone(), folder.clone());
                choice(menu, &target, name.clone(), *folder == now, move |this, _, cx| this.file_fit(&id, to.as_deref(), cx))
            })).separator();
            with(menu, t("Delete (can be undone)", "删除（可以撤销）"), |this, key, _, cx| {
                this.store.remove_fit(&key.fit);
                this.tell(t("Deleted. Undo brings it back", "已删除，可以撤销"), false, cx);
                this.changed(cx);
            })
        }
    }

    fn copy(&mut self, key: &Key, window: &mut Window, cx: &mut Context<Self>) {
        self.take_names(cx);
        if let Some(id) = self.store.copy_fit(key) {
            self.open_fit(id, window, cx);
            self.changed(cx);
        }
    }

    /// Copies the main or a variant inside its fit and opens it, ready to get a name.
    pub(super) fn new_variant(&mut self, key: &Key, window: &mut Window, cx: &mut Context<Self>) {
        self.take_names(cx);
        if let Some(key) = self.store.new_variant(key) {
            self.variants_open.insert(key.fit.clone());
            self.open(key, window, cx);
            self.show_about(cx);
            self.tell(t("A new variant. Change it; the one it came from stays as it is", "新变体；随便改，原来那个不会动"), false, cx);
            self.changed(cx);
            self.line(What::PartName).focus_handle(cx).focus(window, cx);
        }
    }

    pub(super) fn remove_variant(&mut self, key: &Key, window: &mut Window, cx: &mut Context<Self>) {
        self.take_names(cx);
        self.store.remove_variant(key);
        if self.key().as_ref() == Some(key) {
            self.open_fit(key.fit.clone(), window, cx);
        }
        self.tell(t("The variant is gone. Undo brings it back", "变体删掉了，可以撤销"), false, cx);
        self.changed(cx);
    }

    /// Main and variants next to each other, below the fit.
    pub(super) fn compare_variants(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(keys) = self.store.library.fits.get(id).map(levels::keys) else { return };
        if self.fit.as_deref() != Some(id) || self.place.is_some() {
            self.open_fit(id.to_owned(), window, cx);
        }
        self.compared.clear();
        self.dock = Dock::Fits;
        self.compare_with(keys, cx);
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
                    .on_click(cx.listener(move |this, _, window, cx| { this.place = None; this.open_fleet(id.clone(), window, cx) }))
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
            match kind {
                PackageRootKind::Group => { self.place = None; self.open_fleet(id, window, cx) }
                PackageRootKind::Folder => self.show_place(id, window, cx),
                PackageRootKind::Fit => self.open_fit(id, window, cx),
            }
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
    /// A copy that leaves the library is always of the whole fit; the text for the game is of what is on screen.
    pub(super) fn share_buttons(&self, kind: PackageRootKind, id: &str, cx: &mut Context<Self>) -> impl IntoElement {
        let main = cx.entity().downgrade();
        let own = id.to_owned();
        let is_fit = kind == PackageRootKind::Fit;
        let deleted = id.to_owned();
        let shown = self.key().unwrap_or_default();
        let copied = shown.clone();
        h_flex().gap_1().flex_none()
            .child(Button::new(if is_fit { "share" } else { "share-fleet" }).xsmall().outline().dropdown_caret(true).label(t("Share", "分享")).dropdown_menu(move |menu, _, _| {
                let menu = if is_fit {
                    let key = shown.clone();
                    choice(menu, &main, t("Copy as EFT text (works in the game)", "复制成 EFT 文字（游戏里能用）"), false, move |this, _, cx| match model::eft_text(&this.store.library, &key) {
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
                .on_click(cx.listener(move |this, _, window, cx| this.copy(&copied, window, cx)))))
            .child(mini(if is_fit { "delete" } else { "delete-fleet" }, t("Delete", "删除")).on_click(cx.listener(move |this, _, _, cx| {
                if is_fit { this.store.remove_fit(&deleted) } else { this.store.remove_group(&deleted) }
                this.tell(t("Deleted. Undo brings it back", "已删除，可以撤销"), false, cx);
                this.changed(cx);
            })))
    }

    pub(super) fn share(&mut self, kind: PackageRootKind, id: &str, characters: Characters, window: &mut Window, cx: &mut Context<Self>) {
        self.take_names(cx);
        let package = match exfa_format::share_package(&self.store.library, kind.clone(), id, characters) {
            Ok(package) => package,
            Err(_) if kind == PackageRootKind::Folder => return self.tell(t("There is nothing in here to share yet", "里面还没有东西可以分享"), true, cx),
            Err(error) => return self.tell(error.message, true, cx),
        };
        let name = match kind {
            PackageRootKind::Group => self.group_name(),
            PackageRootKind::Folder => levels::place(&self.store.library, id).map(|place| levels::place_name(&place).to_owned()),
            PackageRootKind::Fit => self.store.library.fits.get(id).map(|fit| levels::fit_name(fit).to_owned()),
        };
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
