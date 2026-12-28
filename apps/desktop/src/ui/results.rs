//! Right side: what the engine says.
use super::*;
use gpui_kit::component::{progress::Progress, scroll::ScrollableElement};

pub(super) fn row(title: impl Into<SharedString>, value: impl Into<SharedString>, cx: &App) -> Div {
    h_flex().w_full().justify_between().gap_2().child(div().flex_none().text_color(cx.theme().muted_foreground).child(title.into())).child(div().text_right().child(value.into()))
}

impl Main {
    pub(super) fn stats_view(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let body = match &self.fit_result {
            None => hint("正在计算…", cx),
            Some(Err(problem)) => div().text_color(cx.theme().danger).child(format!("算不了：{problem}")),
            Some(Ok(result)) => {
                let problems = stats::problems(result);
                let bars = [("CPU", "cpu"), ("能量栅格", "power"), ("校准值", "calibration"), ("无人机仓", "drone_bay"), ("无人机带宽", "drone_bandwidth"),
                    ("炮台", "hardpoints/turret"), ("发射器", "hardpoints/launcher"), ("货柜舱", "cargo")];
                v_flex().w_full().gap_4()
                    .when(!problems.is_empty(), |view| view.child(v_flex().id("problems").gap_1().p_2().rounded(px(4.)).border_1().border_color(cx.theme().danger)
                        .children(problems.into_iter().map(|problem| div().text_color(cx.theme().danger).child(problem)))))
                    .child(v_flex().w_full().gap_2().child(heading("资源")).children(bars.into_iter().filter_map(|(title, name)| {
                        let (used, total) = stats::resource(result, name);
                        if used == 0.0 && total == 0.0 {
                            return None;
                        }
                        let share = if total > 0.0 { used / total * 100.0 } else { 100.0 };
                        let color = if used > total { cx.theme().danger } else { cx.theme().progress_bar };
                        Some(v_flex().w_full().gap_1().child(row(title, format!("{} / {}", stats::text(used, 1), stats::text(total, 1)), cx))
                            .child(Progress::new(name).value(share.min(100.0) as f32).color(color)))
                    })))
                    .children(stats::sections(result).into_iter().map(|section| {
                        v_flex().w_full().gap_1().child(heading(section.title)).children(section.rows.into_iter().map(|(title, value)| row(title, value, cx)))
                    }))
            }
        };
        div().id("stats").size_full().overflow_y_scrollbar().child(div().p_3().pr_4().child(body))
    }
}
