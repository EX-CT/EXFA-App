//! Below the fit: every version it had, the ones the user kept by name, who made them, and two of them side by side.
use super::{about::Noting, dock::{changed, comparison, Head}, *};
use crate::{compare::{metric, METRICS}, diff, versions::{self, Place}};
use gpui_kit::component::scroll::ScrollableElement;

const MOST_TICKED: usize = 4;
const COMPARISON: f32 = 404.;

impl Main {
    pub(super) fn calculate_versions(&mut self, cx: &mut Context<Self>) {
        let library = &self.store.library;
        let Some(document) = self.document() else { return self.versions.clear() };
        let mut list = versions::list(&document);
        let requests = versions::requests(library, &document, &list);
        self.dock_calculation = cx.spawn(async move |this, cx| {
            let list = cx.background_executor().spawn(async move {
                for (version, request) in list.iter_mut().zip(requests) {
                    version.stats = Some(request.and_then(|request| stats::run(&request)));
                }
                list
            }).await;
            let _ = this.update(cx, |this, cx| {
                this.ticked.retain(|index| *index < list.len());
                this.versions = list;
                cx.notify();
            });
        });
    }

    fn go_back(&mut self, index: usize, cx: &mut Context<Self>) {
        let (Some(key), Some(version)) = (self.key(), self.versions.get(index)) else { return };
        let (place, kept) = (version.place.clone(), version.kept.as_ref().map(|kept| kept.id.clone()));
        self.take_names(cx);
        // A kept version knows its alternatives too.
        match (kept, place) {
            (Some(kept), _) => self.store.go_back_to(&key, &kept),
            (None, Place::History(index)) => self.store.go_back(&key, index),
            (None, _) => return,
        }
        self.ticked.clear();
        self.tell(t("Went back. The version before is in the history too", "已经退回；刚才那一版也留在历史里"), false, cx);
        self.changed(cx);
    }

    pub(super) fn history_view(&self, window: &Window, cx: &mut Context<Self>) -> impl IntoElement {
        let list = &self.versions;
        let last = list.len().saturating_sub(1);
        // The numbers of two ticked versions are in the comparison, so the list can do without them when there is little room.
        let comparing = self.ticked.len() > 1;
        let room = self.middle_width(window) - if comparing { COMPARISON } else { 0. };
        let (with_dps, with_ehp) = (room >= 580., room >= 720.);
        // Too narrow for a line of text beside the rest: what changed goes below.
        let two_lines = room < 460.;
        let dps = metric("dps").expect("a metric");
        let ehp = metric("ehp").expect("a metric");
        let value = |index: usize, metric: &'static crate::compare::Metric| list.get(index).and_then(|version| metric.value(version.stats.as_ref()?.as_ref().ok()?, None));
        let rows = (0..list.len()).rev().map(|index| {
            let version = &list[index];
            let on = self.ticked.contains(&index);
            let agent = version.by.is_some();
            let kept = version.kept.clone();
            let name = kept.as_ref().map(|kept| div().flex_none().px(px(4.)).rounded(px(3.)).bg(colors::accent()).text_color(colors::bg()).font_weight(FontWeight::BOLD).child(kept.name.clone()));
            let note = kept.as_ref().map(|kept| h_flex().w_full().pl(px(27.)).pr(px(6.)).pb(px(4.)).gap(px(8.)).child(self.note_line(Noting::Version(kept.id.clone()), index, kept.notes.as_deref().unwrap_or_default(), cx)).child({
                let id = kept.id.clone();
                mini(("version-out", index), t("Forget the name", "不留这一版")).on_click(cx.listener(move |this, _, _, cx| if let Some(key) = this.key() {
                    this.store.remove_version(&key, &id);
                    this.tell(t("No longer kept. Undo brings it back", "不再保留这一版，可以撤销"), false, cx);
                    this.changed(cx);
                }))
            }));
            let what = if index == 0 { t("As it began", "最开始的样子").to_owned() } else { diff::summary(&version.changes, 6) };
            let what = version.note.as_ref().map_or(what.clone(), |note| format!("{note}: {what}"));
            let what = line(("version-what", index), what);
            let (beside, below) = if two_lines { (div(), Some(what.w_full().pl(px(27.)).pr(px(6.)).pb(px(4.)))) } else { (div().min_w_0().child(what), None) };
            v_flex().id(("version", index)).w_full().hover(|row| row.bg(colors::hover())).when(on, |row| row.bg(colors::selected())).child(h_flex().w_full().h(px(24.)).px(px(6.)).gap(px(7.))
                .child(clickable(("tick", index), t("Compare this version", "对比这一版")).size(px(14.)).flex_none().flex().items_center().justify_center().rounded(px(2.)).border_1()
                    .border_color(if on { colors::accent() } else { colors::line2() }).text_size(px(10.)).text_color(colors::accent2()).when(on, |view| view.child("✓"))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if let Some(at) = this.ticked.iter().position(|own| *own == index) { this.ticked.remove(at); } else {
                            this.ticked.truncate(MOST_TICKED - 1);
                            this.ticked.push(index);
                        }
                        cx.notify();
                    })))
                .child(div().w(px(92.)).flex_none().text_color(colors::muted()).whitespace_nowrap().child(version.at.as_deref().map(versions::clock).unwrap_or_default()))
                .child(div().w(px(52.)).flex_none().truncate().text_color(if agent { colors::info() } else { colors::accent2() }).child(versions::author(version.by.as_ref())))
                .children(name).child(beside.flex_1())
                .when(with_dps, |row| row.child(div().w(px(104.)).flex_none().overflow_hidden().child(changed(dps, value(index, dps), index.checked_sub(1).and_then(|before| value(before, dps))))))
                .when(with_ehp, |row| row.child(div().w(px(112.)).flex_none().overflow_hidden().child(changed(ehp, value(index, ehp), index.checked_sub(1).and_then(|before| value(before, ehp))))))
                .child(div().w(px(104.)).flex_none().flex().justify_end().child(if index == last { muted(t("Now", "现在")).into_any_element() } else {
                    mini(("go-back", index), t("Go back to this", "退回这一版")).on_click(cx.listener(move |this, _, _, cx| this.go_back(index, cx))).into_any_element()
                })))
                .children(below).children(note)
        }).collect::<Vec<_>>();
        let few = list.len() < 2;
        h_flex().size_full().items_start()
            .child(v_flex().flex_1().min_w_0().h_full()
                .child(h_flex().w_full().h(px(22.)).flex_none().px(px(6.)).gap(px(7.)).border_b_1().border_color(colors::line()).text_color(colors::muted())
                    .child(div().w(px(14.)).flex_none()).child(div().w(px(92.)).flex_none().child(t("Since", "时间"))).child(div().w(px(52.)).flex_none().child(t("By", "谁改的")))
                    .child(div().flex_1().when(!two_lines, |view| view.child(t("Version and what changed", "版本和改动")))).when(with_dps, |row| row.child(number_cell(104., "DPS"))).when(with_ehp, |row| row.child(number_cell(112., t("EHP", "有效血量")))).child(div().w(px(104.)).flex_none()))
                .child(div().id("versions").flex_1().min_h_0().w_full().overflow_y_scrollbar().child(v_flex().w_full().children(rows)
                    .child(muted(if few { t("Changes show up here as you and your agent work on this fit. “Keep as V1” above gives one a name.", "你和 agent 的改动都会记在这里；上面的“存成 V1”可以给当前这版留个名字。") } else if comparing { "" } else { t("Tick two versions to see them side by side.", "勾两个版本，并排对比。") }).p(px(6.))))))
            .when(comparing, |view| view.child(v_flex().w(px(COMPARISON)).flex_none().h_full().border_l_1().border_color(colors::line()).child(self.ticked_view(cx))))
    }

    /// The ticked versions, older ones first.
    fn ticked_view(&self, cx: &mut Context<Self>) -> AnyElement {
        let mut ticked: Vec<_> = self.ticked.iter().copied().filter(|index| *index < self.versions.len()).collect();
        ticked.sort();
        if ticked.len() < 2 {
            return div().into_any_element();
        }
        let heads: Vec<_> = ticked.iter().map(|index| {
            let version = &self.versions[*index];
            let at = version.at.as_deref().map(versions::clock).unwrap_or_default();
            Head { name: version.kept.as_ref().map_or(at, |kept| kept.name.clone()), ship: version.fit.ship.type_id, recommended: false }
        }).collect();
        let results: Vec<_> = ticked.iter().map(|index| self.versions[*index].stats.as_ref().and_then(|result| result.as_ref().ok())).collect();
        let (first, second) = (&self.versions[ticked[0]], &self.versions[ticked[ticked.len() - 1]]);
        let changes = diff::changes(&first.fit, &second.fit);
        div().id("ticked").size_full().overflow_scrollbar().child(v_flex().min_w_full().child(comparison(&heads, &results, &METRICS.iter().collect::<Vec<_>>(), false, cx))
            .child(change_lines(&changes, cx).px(px(6.)).pb(px(8.)))).into_any_element()
    }
}

/// Changes as a list, each with the picture of the item.
pub(super) fn change_lines(changes: &[diff::Change], cx: &App) -> Div {
    v_flex().w_full().gap(px(2.)).children(changes.iter().map(|change| {
        let color = match change { diff::Change::Added { .. } => colors::ok(), diff::Change::Removed { .. } => colors::bad(), _ => colors::fg() };
        h_flex().w_full().items_start().gap(px(5.)).child(picture(change.item(), 16., cx)).child(div().flex_1().min_w_0().text_color(color).child(change.text()))
    }))
}
