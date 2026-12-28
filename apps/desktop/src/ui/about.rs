//! The notes of the open fit: what it and its variants are for, what may stand in for what, and what it has to do with others.
use super::*;
use exfa_format::FitDocument;
use gpui_kit::component::{input::{Input, Textarea}, menu::DropdownMenu, scroll::ScrollableElement};

/// The short note that is being written.
#[derive(Clone, Debug, PartialEq)]
pub enum Noting {
    /// An alternative and the option in it.
    Option(String, usize),
    /// A relation of the fit.
    Relation(String),
    /// A kept version.
    Version(String),
}

impl Main {
    pub(super) fn show_about(&mut self, cx: &mut Context<Self>) {
        self.side = Side::About;
        cx.notify();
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
        let (Some(noting), Some(key)) = (self.noting.take(), self.key()) else { return };
        let text = self.note.read(cx).value().trim().to_owned();
        match &noting {
            Noting::Option(id, index) => self.store.edit(&key, |document| {
                if let Some(option) = document.alternatives.iter_mut().find(|own| own.id == *id).and_then(|own| own.options.get_mut(*index)) { levels::set_note(&mut option.note, &mut option.i18n, &text) }
            }),
            Noting::Relation(id) => self.store.edit_fit(&key.fit, |document| {
                document.relations.iter_mut().filter(|relation| relation.id == *id).for_each(|relation| relation.note = Some(text.clone()).filter(|text| !text.is_empty()));
            }),
            Noting::Version(id) => self.store.describe_version(&key, id, None, Some(&text)),
        }
        self.changed(cx);
    }

    /// A note, or the place to write one.
    pub(super) fn note_line(&self, noting: Noting, index: usize, note: &str, cx: &mut Context<Self>) -> AnyElement {
        if self.noting.as_ref() == Some(&noting) {
            return div().w_full().max_w(px(520.)).child(Input::new(&self.note).xsmall()).into_any_element();
        }
        let (key, text) = (match noting { Noting::Option(..) => "option-note", Noting::Relation(_) => "relation-note", Noting::Version(_) => "version-note" }, note.to_owned());
        let shown = if text.is_empty() { t("+ note", "+ 备注").to_owned() } else { text.clone() };
        clickable((key, index), shown.clone()).min_w_0().text_color(if text.is_empty() { colors::dim() } else { colors::muted() }).hover(|style| style.text_color(colors::accent2())).child(shown)
            .on_click(cx.listener(move |this, _, window, cx| this.note_on(noting.clone(), text.clone(), window, cx))).into_any_element()
    }

    pub(super) fn about_view(&self, cx: &mut Context<Self>) -> AnyElement {
        let Some(open) = self.document() else { return div().p(px(8.)).child(muted(t("Open a fit to write about it", "先打开一个配置"))).into_any_element() };
        let document: &FitDocument = &open;
        let several = !document.variants.is_empty();
        let title = |text: String| div().text_color(colors::accent()).font_weight(FontWeight::SEMIBOLD).child(text);
        let block = || v_flex().w_full().gap(px(5.)).p(px(7.)).border_b_1().border_color(colors::line());
        let field = |what: What| Input::new(self.line(what)).xsmall();
        let long = |what: What| Textarea::new(self.long(what)).xsmall().text_xs();
        div().id("about").size_full().overflow_y_scrollbar().child(v_flex().w_full()
            .child(block().child(title(if several { t("The whole fit", "整个配置").to_owned() } else { t("Notes", "备注").to_owned() })).child(long(What::FitNotes)).child(field(What::FitWarning)))
            .child(block().child(title(tf!("Only {}", "只关于 {}", levels::part_name(document, self.variant.as_deref()))))
                .child(field(What::PartName)).child(long(What::PartNotes)).child(field(What::PartWarning)))
            .child(block().child(title(t("Alternatives", "可替代").to_owned()))
                .when(document.alternatives.is_empty(), |view| view.child(muted(t("Right-click an item of the fit, “Can be replaced by”: a cheaper one, or one for lower skills.", "在装备上点右键，“可替代为”：写上便宜的，或者技能不够时用的。"))))
                .children(self.alternatives_list(document, cx)))
            .child(block().child(h_flex().w_full().justify_between().child(title(t("Relations", "关系").to_owned())).child(self.relate_button(&document.id, cx))).child(self.relatives(&document.id, cx)))).into_any_element()
    }

    fn relate_button(&self, id: &str, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let library = &self.store.library;
        let sort = |mut list: Vec<(&'static str, String, String)>| { list.sort_by(|left, right| left.2.cmp(&right.2)); list };
        let mut targets = sort(library.fits.values().filter(|own| own.id != id).map(|own| ("fit", own.id.clone(), levels::fit_name(own).to_owned())).collect());
        targets.extend(sort(library.groups.values().map(|own| ("group", own.id.clone(), tf!("Fleet: {}", "舰队：{}", own.name))).collect()));
        let (targets, main, id) = (Rc::new(targets), cx.entity().downgrade(), id.to_owned());
        Button::new("relate").xsmall().outline().dropdown_caret(true).label(t("Add", "添加")).disabled(targets.is_empty()).dropdown_menu(move |menu, window, cx| {
            levels::KINDS.into_iter().fold(menu, |menu, kind| {
                let (targets, main, id) = (targets.clone(), main.clone(), id.clone());
                menu.submenu(levels::kind_name(kind, false), window, cx, move |menu, _, _| targets.iter().fold(menu.scrollable(true).max_h(px(420.)), |menu, (target_kind, target, name)| {
                    let (target_kind, target, id) = (*target_kind, target.clone(), id.clone());
                    choice(menu, &main, name.clone(), false, move |this, _, cx| {
                        this.store.edit_fit(&id, |document| levels::relate(document, kind, target_kind, &target));
                        this.changed(cx);
                    })
                }))
            })
        })
    }

    fn relatives(&self, id: &str, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let list = levels::relatives(&self.store.library, id);
        v_flex().w_full().gap(px(5.))
            .when(list.is_empty(), |view| view.child(muted(t("What does this fit beat, support or replace?", "它克制谁、支援谁、替代谁？"))))
            .children(list.into_iter().enumerate().map(|(index, relative)| {
                let (target, id) = (relative.target.clone(), id.to_owned());
                v_flex().w_full().gap(px(2.)).p(px(6.)).bg(colors::panel2()).border_1().border_color(colors::line()).rounded(px(3.))
                    .child(h_flex().w_full().gap(px(6.)).child(div().flex_none().text_color(colors::info()).child(relative.kind.clone()))
                        .child(clickable(("relative", index), relative.name.clone()).flex_1().min_w_0().truncate().hover(|style| style.text_color(colors::accent2())).child(relative.name.clone())
                            .on_click(cx.listener(move |this, _, window, cx| if target.kind == "group" { this.open_fleet(target.id.clone(), window, cx) } else {
                                this.open(Key { fit: target.id.clone(), variant: target.variant_id.clone() }, window, cx)
                            })))
                        .children(relative.own.clone().map(|own| mini(("relation-out", index), "✕").on_click(cx.listener(move |this, _, _, cx| {
                            this.store.edit_fit(&id, |document| document.relations.retain(|relation| relation.id != own));
                            this.changed(cx);
                        })))))
                    .child(match &relative.own {
                        Some(own) => self.note_line(Noting::Relation(own.clone()), index, relative.note.as_deref().unwrap_or_default(), cx),
                        None => muted(relative.note.clone().unwrap_or_default()).into_any_element(),
                    })
            }))
    }
}
