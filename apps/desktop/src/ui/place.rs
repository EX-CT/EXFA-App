//! A collection or set on one page: what it is for, the fits in it side by side, and what can be done with all of them.
use super::{dock::{changed, comparison, Head}, *};
use crate::compare::{metric, METRICS};
use exfa_format::{list_collections, PackageRootKind, Place};
use gpui_kit::component::{input::{Input, Textarea}, menu::DropdownMenu, scroll::ScrollableElement};

const MOST_COLUMNS: usize = 8;

/// Where a fit can be: nowhere, or in a collection or set. Names as they are shown.
pub(super) fn all_places(library: &exfa_format::Library) -> Vec<(Option<String>, String)> {
    let mut places = vec![(None, t("Unsorted", "未归类").to_owned())];
    for own in list_collections(library).collections {
        let name = levels::place_name(&own.place).to_owned();
        places.push((Some(own.place.folder.clone()), name.clone()));
        places.extend(own.sets.iter().map(|set| (Some(set.folder.clone()), format!("{name} / {}", levels::place_name(set)))));
    }
    places
}

pub(super) fn is_set(folder: &str) -> bool {
    folder.contains('/')
}

impl Main {
    pub(super) fn open_place(&self) -> Option<Place> {
        levels::place(&self.store.library, self.place.as_ref()?)
    }

    pub fn show_place(&mut self, folder: String, window: &mut Window, cx: &mut Context<Self>) {
        self.take_names(cx);
        self.take_note(cx);
        self.place = Some(folder);
        self.show_names(window, cx);
        self.calculate_place(cx);
        cx.notify();
    }

    pub(super) fn close_place(&mut self, cx: &mut Context<Self>) {
        self.take_names(cx);
        self.place = None;
        cx.notify();
    }

    /// A new collection, or a new set in one; its name is written next.
    pub(super) fn new_place(&mut self, collection: Option<&str>, window: &mut Window, cx: &mut Context<Self>) {
        self.take_names(cx);
        let folder = self.store.new_folder(collection);
        if let Some(collection) = collection { self.folders_closed.remove(collection); }
        self.show_place(folder, window, cx);
        self.changed(cx);
        self.line(What::PlaceName).focus_handle(cx).focus(window, cx);
    }

    pub(super) fn rename_place(&mut self, name: &str, cx: &mut Context<Self>) {
        let Some(folder) = self.place.clone() else { return };
        let mut translated = false;
        if levels::place(&self.store.library, &folder).and_then(|place| place.info).is_some_and(|mut info| levels::translate_place(&mut info, name)) {
            self.store.describe_folder(&folder, |info| translated = levels::translate_place(info, name));
        }
        if translated {
            return;
        }
        match self.store.rename_folder(&folder, name) {
            Ok(to) => self.follow(&folder, &to),
            Err(problem) => {
                self.tell(problem, true, cx);
                self.refill(cx);
            }
        }
    }

    /// Whatever pointed at a folder points at where it went.
    fn follow(&mut self, from: &str, to: &str) {
        let moved = |own: &str| own.strip_prefix(from).filter(|rest| rest.is_empty() || rest.starts_with('/')).map(|rest| format!("{to}{rest}"));
        if let Some(place) = self.place.as_deref().and_then(moved) {
            self.place = Some(place);
        }
        self.folders_closed = self.folders_closed.iter().map(|own| moved(own).unwrap_or_else(|| own.clone())).collect();
    }

    pub(super) fn move_place(&mut self, folder: &str, to: &str, cx: &mut Context<Self>) {
        self.take_names(cx);
        match self.store.move_folder(folder, to) {
            Ok(()) => { self.follow(folder, to); self.changed(cx); }
            Err(problem) => self.tell(problem, true, cx),
        }
    }

    pub(super) fn dissolve_place(&mut self, folder: &str, cx: &mut Context<Self>) {
        self.take_names(cx);
        match self.store.dissolve_folder(folder) {
            Ok(()) => self.tell(t("Dissolved; the fits are still here. Undo brings it back", "解散了，里面的配置还在；可以撤销"), false, cx),
            Err(problem) => self.tell(problem, true, cx),
        }
        self.changed(cx);
    }

    pub(super) fn remove_place(&mut self, folder: &str, cx: &mut Context<Self>) {
        self.take_names(cx);
        let count = self.store.remove_folder(folder);
        self.tell(tf!("Deleted, with {count} fits. Undo brings it back", "连同 {count} 套配置一起删掉了，可以撤销"), false, cx);
        self.changed(cx);
    }

    pub(super) fn file_fit(&mut self, id: &str, folder: Option<&str>, cx: &mut Context<Self>) {
        self.store.file_fit(id, folder);
        self.changed(cx);
    }

    /// The numbers of every fit on the page.
    pub(super) fn calculate_place(&mut self, cx: &mut Context<Self>) {
        let library = &self.store.library;
        let Some(place) = self.open_place() else { return self.place_calculation = Task::ready(()) };
        let requests: Vec<_> = self.sections(&place).into_iter().flat_map(|section| section.fits).map(|id| { let request = stats::request(library, &id); (id, request) }).collect();
        self.place_calculation = cx.spawn(async move |this, cx| {
            let results = cx.background_executor().spawn(async move {
                requests.into_iter().map(|(id, request)| (id, request.and_then(|request| stats::run(&request)))).collect()
            }).await;
            let _ = this.update(cx, |this, cx| { this.place_results = results; cx.notify(); });
        });
    }

    /// The place itself, and the sets when it is a collection.
    fn sections(&self, place: &Place) -> Vec<Place> {
        list_collections(&self.store.library).collections.into_iter().find(|own| own.place.folder == place.folder)
            .map_or_else(|| vec![place.clone()], |own| std::iter::once(own.place).chain(own.sets).collect())
    }

    pub(super) fn place_view(&self, place: Place, cx: &mut Context<Self>) -> AnyElement {
        let library = &self.store.library;
        let main = cx.entity().downgrade();
        let set = is_set(&place.folder);
        let sections = self.sections(&place);
        let inside: HashSet<&String> = place.fits.iter().collect();
        let mut others: Vec<_> = library.fits.values().filter(|fit| !inside.contains(&fit.id)).map(|fit| (format!("{} · {}", levels::fit_name(fit), catalog::name(fit.fit.ship.type_id)), fit.id.clone())).collect();
        others.sort();
        let folder = place.folder.clone();
        let add = {
            let (main, folder) = (main.clone(), folder.clone());
            Button::new("place-add").xsmall().outline().dropdown_caret(true).label(t("Move a fit here", "移一个配置进来")).disabled(others.is_empty()).dropdown_menu(move |menu, _, _| {
                others.iter().fold(menu.scrollable(true).max_h(px(420.)), |menu, (name, id)| {
                    let (id, folder) = (id.clone(), folder.clone());
                    choice(menu, &main, name.clone(), false, move |this, _, cx| this.file_fit(&id, Some(&folder), cx))
                })
            })
        };
        let above = folder.split_once('/').map(|(collection, _)| collection.to_owned());
        let (own_new, own_fit, own_share, own_out, own_gone) = (folder.clone(), folder.clone(), folder.clone(), folder.clone(), folder.clone());
        let head = h_flex().w_full().flex_none().flex_wrap().gap(px(8.)).px(px(14.)).py(px(8.)).bg(colors::panel()).border_b_1().border_color(colors::line())
            .child(div().text_color(colors::accent()).font_weight(FontWeight::BOLD).child(if set { t("SET", "组") } else { t("COLLECTION", "合集") }))
            .children(above.map(|above| {
                let name = levels::place(library, &above).map_or(above.clone(), |place| levels::place_name(&place).to_owned());
                mini("place-above", format!("{name} /")).on_click(cx.listener(move |this, _, window, cx| this.show_place(above.clone(), window, cx)))
            }))
            .child(div().w(px(280.)).child(Input::new(self.line(What::PlaceName)).small()))
            .child(muted(tf!("{} fits", "{} 套配置", sections.iter().map(|own| own.fits.len()).sum::<usize>()))).child(div().flex_1())
            .when(!set, |view| view.child(mini("place-new-set", t("+ New set", "+ 新组")).on_click(cx.listener(move |this, _, window, cx| this.new_place(Some(&own_new), window, cx)))))
            .child(mini("place-new-fit", t("+ New fit", "+ 新配置")).on_click(cx.listener(move |this, _, window, cx| {
                this.close_place(cx);
                this.new_in = Some(own_fit.clone());
                this.look_for_hull(window, cx);
            })))
            .child(add)
            .child(mini("place-share", t("Share as one file…", "打包分享…")).on_click(cx.listener(move |this, _, window, cx| this.share(PackageRootKind::Folder, &own_share, exfa_format::Characters::None, window, cx))))
            .child(mini("place-dissolve", t("Dissolve", "解散")).on_click(cx.listener(move |this, _, _, cx| this.dissolve_place(&own_out, cx))))
            .child(mini("place-delete", t("Delete all", "全部删除")).on_click(cx.listener(move |this, _, _, cx| this.remove_place(&own_gone, cx))))
            .child(mini("place-close", t("Close ✕", "关闭 ✕")).on_click(cx.listener(|this, _, _, cx| this.close_place(cx))));

        let title = |text: String| div().text_color(colors::accent()).font_weight(FontWeight::SEMIBOLD).text_size(px(13.)).child(text);
        let mut row = 0;
        let body = sections.iter().enumerate().map(|(index, own)| {
            let cards = own.fits.iter().filter_map(|id| { row += 1; Some(self.fit_card(row, library.fits.get(id)?, cx)) }).collect::<Vec<_>>();
            let empty = cards.is_empty();
            let head = (index > 0).then(|| {
                let (folder, name) = (own.folder.clone(), levels::place_name(own).to_owned());
                v_flex().w_full().gap(px(3.)).child(clickable(("place-set", index), name.clone()).child(title(name)).hover(|style| style.text_color(colors::accent2()))
                    .on_click(cx.listener(move |this, _, window, cx| this.show_place(folder.clone(), window, cx)))).children(Some(levels::place_notes(own)).filter(|notes| !notes.is_empty()).map(|notes| muted(notes.to_owned())))
            });
            v_flex().w_full().gap(px(6.)).children(head).children(cards)
                .when(empty && (index > 0 || sections.len() == 1), |view| view.child(muted(t("Nothing in here yet. Drag fits onto it in the library, or use the buttons above.", "里面还没有配置。在左边把配置拖进来，或者用上面的按钮。"))))
        }).collect::<Vec<_>>();
        let ids: Vec<_> = place.fits.iter().take(MOST_COLUMNS).collect();
        let heads: Vec<_> = ids.iter().map(|id| Head::of(library, &Key::main(id.as_str()))).collect();
        let results: Vec<_> = ids.iter().map(|id| self.place_results.get(*id).and_then(|result| result.as_ref().ok())).collect();
        v_flex().flex_1().min_w_0().h_full().child(head)
            .child(div().id("place-page").flex_1().min_h_0().w_full().overflow_y_scrollbar().child(v_flex().w_full().p(px(14.)).gap(px(16.))
                .child(div().w_full().max_w(px(900.)).child(Textarea::new(self.long(What::PlaceNotes)).small().text_xs()))
                .children(body)
                .when(ids.len() > 1, |view| view.child(v_flex().w_full().gap(px(4.)).child(title(t("Side by side", "并排对比").to_owned()))
                    .child(div().id("place-table").w_full().overflow_x_scroll().border_1().border_color(colors::line()).bg(colors::panel())
                        .child(comparison(&heads, &results, &METRICS.iter().collect::<Vec<_>>(), false, cx)))))))
            .into_any_element()
    }

    /// A fit with what is written about it, its variants and its main numbers.
    fn fit_card(&self, index: usize, fit: &FitDocument, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let result = self.place_results.get(&fit.id).and_then(|result| result.as_ref().ok());
        let numbers = ["dps", "ehp", "speed", "price"].map(|key| metric(key).expect("a metric")).map(|metric| {
            v_flex().w(px(96.)).flex_none().items_end().child(div().text_size(px(10.)).text_color(colors::muted()).child(metric.label())).child(changed(metric, result.and_then(|result| metric.value(result, None)), None))
        });
        let (open, name) = (fit.id.clone(), levels::fit_name(fit).to_owned());
        let variants = (!fit.variants.is_empty()).then(|| levels::keys(fit)).into_iter().flatten().enumerate().map(|(at, key)| {
            let name = levels::part_name(fit, key.variant.as_deref()).to_owned();
            mini(("place-variant", index * 100 + at), name).on_click(cx.listener(move |this, _, window, cx| this.open(key.clone(), window, cx)))
        }).collect::<Vec<_>>();
        let text = |text: Text| Some(levels::fit_text(fit, text).to_owned()).filter(|text| !text.is_empty());
        h_flex().w_full().items_start().gap(px(9.)).p(px(8.)).bg(colors::panel()).border_1().border_color(colors::line()).rounded(px(3.))
            .child(picture(fit.fit.ship.type_id, 40., cx))
            .child(v_flex().flex_1().min_w_0().gap(px(3.))
                .child(h_flex().gap(px(6.)).child(clickable(("place-fit", index), name.clone()).min_w_0().truncate().text_size(px(13.)).font_weight(FontWeight::SEMIBOLD).hover(|style| style.text_color(colors::accent2())).child(name)
                    .on_click(cx.listener(move |this, _, window, cx| this.open_fit(open.clone(), window, cx)))).child(muted(catalog::name(fit.fit.ship.type_id)).flex_none()))
                .children(text(Text::Warning).map(|text| div().text_color(colors::bad()).child(format!("⚠ {text}"))))
                .children(text(Text::Notes).map(|text| div().max_h(px(48.)).overflow_hidden().child(muted(text))))
                .when(!variants.is_empty(), |view| view.child(h_flex().flex_wrap().gap(px(4.)).children(variants))))
            .children(numbers)
    }
}
