//! Alternatives in the fit itself: which item stands in for which, switched right at the row.
use super::*;
use crate::{alternatives::{self, option_line, reason_name, REASONS}, model::List};
use exfa_format::Picks;
use gpui_kit::component::menu::DropdownMenu;

impl Main {
    pub(super) fn could_be_option(&self, picked: Picked, item: u64) -> bool {
        self.document().is_some_and(|open| alternatives::could_be(&open.fit, picked, item))
    }

    /// Writes down that an item may be there instead. What is fitted stays.
    pub(super) fn add_option(&mut self, picked: Picked, item: u64, cx: &mut Context<Self>) {
        let Some(key) = self.key() else { return };
        self.store.edit(&key, |document| alternatives::add(document, picked, item));
        self.tell(tf!("{} may be used here instead", "这里也可以用 {}", catalog::name(item)), false, cx);
        self.changed(cx);
    }

    pub(super) fn choose_options(&mut self, picks: Picks, cx: &mut Context<Self>) {
        let Some(key) = self.key() else { return };
        self.store.edit(&key, |document| alternatives::choose(document, &picks));
        self.changed(cx);
    }

    pub(super) fn edit_alternative(&mut self, cx: &mut Context<Self>, change: impl FnOnce(&mut FitDocument)) {
        let Some(key) = self.key() else { return };
        self.store.edit(&key, change);
        self.changed(cx);
    }

    /// At a row with alternatives: which one is fitted, and a menu to take another.
    pub(super) fn alternative_button(&self, document: &FitDocument, at: Picked, cx: &mut Context<Self>) -> Option<AnyElement> {
        let own = alternatives::of(document, at)?;
        let now = alternatives::current(document, &own.id);
        let label = now.map_or_else(|| format!("⇆ –/{}", own.options.len()), |now| format!("⇆ {}/{}", now + 1, own.options.len()));
        let (id, options) = (own.id.clone(), own.options.iter().map(option_line).collect::<Vec<_>>());
        let main = cx.entity().downgrade();
        let button = Button::new((SharedString::from(format!("alternative-{}", at.list.name())), at.index)).xsmall().outline().text_color(colors::accent2()).label(label)
            .tooltip(t("Alternatives for this place", "这个位置可以换的装备")).dropdown_menu(move |menu, _, _| {
                let menu = options.iter().enumerate().fold(menu, |menu, (index, name)| {
                    let id = id.clone();
                    choice(menu, &main, name.clone(), now == Some(index), move |this, _, cx| this.choose_options([(id.clone(), index)].into(), cx))
                }).separator();
                let menu = choice(menu, &main, t("Compare them", "对比它们的数值"), false, move |this, _, cx| this.ask(Question::Alternatives, at, cx));
                choice(menu, &main, t("Reasons and notes…", "原因和备注…"), false, |this, _, cx| this.show_about(cx))
            });
        // The row behind it would be chosen as well.
        Some(div().id((SharedString::from(format!("alternative-box-{}", at.list.name())), at.index)).flex_none().on_click(|_, _, cx| cx.stop_propagation()).child(button).into_any_element())
    }

    /// Part of the menu of a row: other versions of the item as alternatives.
    pub(super) fn alternative_menu(menu: PopupMenu, main: &WeakEntity<Main>, at: Picked, item: u64, held: Vec<u64>, window: &mut Window, cx: &mut Context<PopupMenu>) -> PopupMenu {
        let others: Vec<_> = catalog::variations(item).into_iter().filter(|other| *other != item && !held.contains(other)).collect();
        if others.is_empty() {
            return menu;
        }
        let main = main.clone();
        menu.submenu(t("Can be replaced by", "可替代为"), window, cx, move |menu, _, _| others.iter().fold(menu.scrollable(true).max_h(px(420.)), |menu, &other| {
            choice(menu, &main, catalog::name(other), false, move |this, _, cx| this.add_option(at, other, cx))
        }))
    }

    /// The items a row already has as options.
    pub(super) fn held_options(document: &FitDocument, at: Picked) -> Vec<u64> {
        alternatives::of(document, at).map(|own| own.options.iter().map(|option| option.type_id).collect()).unwrap_or_default()
    }

    /// Above the fit: all alternatives at once, by the reason to take them.
    pub(super) fn all_alternatives(&self, document: &FitDocument, cx: &mut Context<Self>) -> Option<impl IntoElement + use<>> {
        if document.alternatives.is_empty() {
            return None;
        }
        let now = exfa_format::current_picks(document);
        let first: Picks = document.alternatives.iter().map(|own| (own.id.clone(), 0)).collect();
        let mut sets = vec![(t("As written", "默认的这套").to_owned(), first.clone())];
        sets.extend(REASONS.into_iter().filter_map(|reason| {
            let picks = exfa_format::picks_for(document, reason);
            (!picks.is_empty()).then(|| (tf!("{} wherever there is one", "能换的都换成“{}”的", reason_name(reason)), first.keys().map(|id| (id.clone(), picks.get(id).copied().unwrap_or(0))).collect()))
        }));
        sets.extend(document.branches.iter().map(|branch| (branch.name.clone(), branch.picks.clone())));
        let changed = now.values().filter(|pick| **pick > 0).count();
        let label = if changed == 0 { tf!("Alternatives ({})", "可替代 ({})", document.alternatives.len()) } else { tf!("Alternatives ({changed} of {} taken)", "可替代 (换了 {changed}/{})", document.alternatives.len()) };
        let main = cx.entity().downgrade();
        Some(Button::new("alternatives").xsmall().outline().dropdown_caret(true).label(label).dropdown_menu(move |menu, _, _| {
            let menu = sets.iter().fold(menu, |menu, (name, picks)| {
                let on = picks.iter().all(|(id, pick)| now.get(id) == Some(pick));
                let picks = picks.clone();
                choice(menu, &main, name.clone(), on, move |this, _, cx| this.choose_options(picks.clone(), cx))
            }).separator();
            choice(menu, &main, t("Reasons and notes…", "原因和备注…"), false, |this, _, cx| this.show_about(cx))
        }))
    }

    /// The list of all alternatives, with reasons and notes to write.
    pub(super) fn alternatives_list(&self, document: &FitDocument, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let now = exfa_format::current_picks(document);
        let mut row = 0;
        document.alternatives.iter().enumerate().map(|(place, own)| {
            let id = own.id.clone();
            let count = alternatives::rows(document, &id).iter().filter(|at| at.list == List::Module).count();
            let options = own.options.iter().enumerate().map(|(index, option)| {
                row += 1;
                let on = now.get(&id) == Some(&index);
                let (taken, removed, set, main) = (id.clone(), id.clone(), id.clone(), cx.entity().downgrade());
                let reason = option.reason.clone();
                let reasons = Button::new(("reason", row)).xsmall().ghost().dropdown_caret(true).label(reason.as_deref().map_or(t("Why?", "为什么？"), reason_name).to_owned()).dropdown_menu(move |menu, _, _| {
                    REASONS.into_iter().map(Some).chain([None]).fold(menu, |menu, value| {
                        let id = set.clone();
                        choice(menu, &main, value.map_or(t("No reason", "不写"), reason_name).to_owned(), reason.as_deref() == value, move |this, _, cx| this.edit_alternative(cx, |document| {
                            if let Some(option) = document.alternatives.iter_mut().find(|own| own.id == id).and_then(|own| own.options.get_mut(index)) { option.reason = value.map(str::to_owned); }
                        }))
                    })
                });
                v_flex().w_full().child(h_flex().w_full().gap(px(5.))
                    .child(clickable(("option", row), option_line(option)).flex().flex_1().min_w_0().items_center().gap(px(5.)).hover(|style| style.text_color(colors::accent2()))
                        .child(div().w(px(10.)).flex_none().text_color(colors::accent2()).child(if on { "●" } else { "○" })).child(picture(option.type_id, 18., cx))
                        .child(line(("option-name", row), alternatives::option_name(option)))
                        .on_click(cx.listener(move |this, _, _, cx| this.choose_options([(taken.clone(), index)].into(), cx))))
                    // The first one is what the fit is about; the others are taken for a reason.
                    .when(index > 0, |view| view.child(reasons))
                    .child(mini(("option-out", row), "✕").on_click(cx.listener(move |this, _, _, cx| this.edit_alternative(cx, |document| *document = exfa_format::remove_option(document, &removed, index))))))
                    .child(div().pl(px(33.)).child(self.note_line(about::Noting::Option(id.clone(), index), row, alternatives::option_note(option), cx)))
            }).collect::<Vec<_>>();
            v_flex().w_full().gap(px(2.)).p(px(6.)).bg(colors::panel2()).border_1().border_color(colors::line()).rounded(px(3.))
                .when(count > 1, |view| view.child(muted(tf!("{count} modules together", "{count} 件一起换"))))
                .when(alternatives::rows(document, &own.id).is_empty(), |view| view.child(muted(t("No longer in the fit", "配置里已经没有这个位置了"))
                    .child(mini(("alternative-out", place), t("Remove", "删掉")).on_click({
                        let id = own.id.clone();
                        cx.listener(move |this, _, _, cx| this.edit_alternative(cx, |document| *document = exfa_format::remove_alternative(document, &id)))
                    }))))
                .children(options).into_any_element()
        }).collect()
    }
}
