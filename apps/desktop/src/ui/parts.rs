//! Small pieces both modes are made of.
use super::colors;
use crate::{catalog::{self, Kind, Meta}, pictures, stats};
use gpui_kit::{prelude::FluentBuilder, *};
use gpui_kit::base::TestSupportExt;
use std::rc::Rc;

/// A box that can be styled, filled and clicked.
pub trait Clickable: InteractiveElement + StatefulInteractiveElement + ParentElement + Styled + FluentBuilder + IntoElement + 'static {}
impl<T: InteractiveElement + StatefulInteractiveElement + ParentElement + Styled + FluentBuilder + IntoElement + 'static> Clickable for T {}

/// The picture of an item: ships as they look, everything else as its icon. An empty frame until it is there.
pub fn picture(id: u64, size: f32, cx: &App) -> AnyElement {
    let frame = div().flex_none().size(px(size)).rounded(px(if size > 40.0 { 4. } else { 2. })).overflow_hidden().bg(colors::panel2());
    match pictures::path(id, catalog::kind(id) == Kind::Ship, size, cx) {
        Some(path) => frame.child(img(path).size_full()).into_any_element(),
        None => frame.border_1().border_color(colors::line()).into_any_element(),
    }
}

/// A clickable box that says what it is, for screen readers and the tests.
pub fn clickable(id: impl Into<ElementId>, label: impl Into<SharedString>) -> impl Clickable {
    div().id(id).test_support().role(Role::Button).aria_label(label.into()).cursor_pointer()
}

/// The small button of the web app.
pub fn mini(id: impl Into<ElementId>, label: impl Into<SharedString>) -> impl Clickable {
    let label = label.into();
    clickable(id, label.clone()).flex().flex_none().items_center().h(px(18.)).px(px(5.)).rounded(px(3.)).border_1().border_color(colors::line2()).bg(colors::panel2())
        .text_size(px(11.)).whitespace_nowrap().hover(|style| style.border_color(colors::accent())).child(label)
}

/// One of several choices.
pub fn choice_button(id: impl Into<ElementId>, label: impl Into<SharedString>, on: bool) -> impl Clickable {
    mini(id, label).when(on, |view| view.bg(colors::selected()).border_color(colors::accent()).text_color(colors::accent2()))
}

pub fn tab(id: impl Into<ElementId>, label: impl Into<SharedString>, on: bool) -> impl Clickable {
    let label = label.into();
    clickable(id, label.clone()).flex().flex_none().items_center().h(px(24.)).px(px(9.)).border_b_2().whitespace_nowrap()
        .map(|view| if on { view.border_color(colors::accent()).text_color(colors::accent2()) } else { view.border_color(transparent_black()).text_color(colors::muted()) })
        .hover(|style| style.text_color(colors::fg())).child(label)
}

/// Text on one line that shortens itself, in full on hover.
pub fn line(id: impl Into<ElementId>, text: impl Into<SharedString>) -> Stateful<Div> {
    let text = text.into();
    div().id(id).min_w_0().truncate().tooltip({
        let text = text.clone();
        move |window, cx| gpui_kit::component::tooltip::Tooltip::new(text.clone()).build(window, cx)
    }).child(text)
}

pub fn muted(text: impl Into<SharedString>) -> Div {
    div().text_color(colors::muted()).child(text.into())
}

pub fn meta_mark(id: u64) -> Option<Div> {
    let meta = catalog::meta(id)?;
    let color = match meta {
        Meta::Tech2 => colors::accent2(),
        Meta::Faction => colors::ok(),
        Meta::Officer => colors::officer(),
        Meta::Deadspace => colors::info(),
        Meta::Storyline => colors::warn(),
        Meta::Level(_) => colors::dim(),
    };
    Some(div().flex_none().text_size(px(10.)).text_color(color).child(meta.mark()))
}

pub fn section(title: impl Into<SharedString>, right: Option<String>) -> Div {
    div().flex().flex_col().w_full().gap(px(3.)).px(px(6.)).py(px(5.)).border_b_1().border_color(colors::line())
        .child(div().flex().justify_between().text_color(colors::accent()).font_weight(FontWeight::SEMIBOLD).child(title.into())
            .children(right.map(|right| div().text_color(colors::accent2()).child(right))))
}

/// A bar with name and numbers inside; red when more is used than there is.
pub fn bar(label: impl Into<SharedString>, used: f64, total: f64) -> Div {
    let share = if total > 0.0 { (used / total).clamp(0.0, 1.0) } else { 1.0 };
    let over = used > total + 1e-9;
    let color = if over { colors::bad() } else { colors::accent() };
    div().relative().w_full().h(px(18.)).rounded(px(2.)).overflow_hidden().bg(colors::panel2()).border_1().border_color(if over { colors::bad() } else { colors::line() })
        .child(div().absolute().top_0().bottom_0().left_0().w(relative(share as f32)).bg(color.opacity(0.42)))
        .child(div().absolute().inset_0().flex().items_center().justify_between().px(px(5.)).child(label.into())
            .child(format!("{} / {}", stats::text(used, 1), stats::text(total, 1))))
}

/// A resistance as a filled cell.
pub fn resist(value: f64, color: Hsla) -> Div {
    div().relative().flex_1().h(px(15.)).rounded(px(2.)).overflow_hidden().bg(colors::panel2())
        .child(div().absolute().top_0().bottom_0().left_0().w(relative(value.clamp(0.0, 1.0) as f32)).bg(color.opacity(0.35)))
        .child(div().absolute().inset_0().flex().items_center().justify_center().child(format!("{:.0}%", value * 100.0)))
}

pub fn number_cell(width: f32, text: impl Into<SharedString>) -> Div {
    div().flex_none().w(px(width)).text_right().whitespace_nowrap().overflow_hidden().child(text.into())
}

pub struct Curve {
    pub name: SharedString,
    pub color: Hsla,
    pub points: Rc<[(f64, f64)]>,
}

/// Round numbers for an axis.
fn ticks(end: f64, wanted: f64) -> Vec<f64> {
    if end <= 0.0 {
        return vec![0.0];
    }
    let rough = end / wanted;
    let size = 10f64.powf(rough.log10().floor());
    let step = [1.0, 2.0, 5.0, 10.0].into_iter().map(|factor| factor * size).find(|step| *step >= rough).unwrap_or(rough);
    (0..).map(|index| index as f64 * step).take_while(|tick| *tick <= end * 1.0001).collect()
}

/// Lines over one axis, with their names on top.
pub fn chart(curves: Vec<Curve>, (x_unit, y_unit): (&'static str, &'static str), cx: &App) -> Div {
    let all = || curves.iter().flat_map(|curve| curve.points.iter());
    let x_end = all().map(|point| point.0).fold(0.0, f64::max);
    let y_end = all().map(|point| point.1).fold(0.0, f64::max) * 1.05;
    let (x_ticks, y_ticks) = (ticks(x_end, 8.0), ticks(y_end, 4.0));
    let across = move |x: f64| relative(if x_end > 0.0 { (x / x_end) as f32 } else { 0.0 });
    let up = move |y: f64| relative(if y_end > 0.0 { 1.0 - (y / y_end) as f32 } else { 1.0 });
    let legend = div().flex().flex_wrap().gap(px(12.)).child(muted(y_unit)).children(curves.iter().map(|curve| {
        div().flex().items_center().gap(px(4.)).child(div().w(px(10.)).h(px(3.)).bg(curve.color)).child(curve.name.clone())
    }));
    let _ = cx;
    div().flex().flex_col().size_full().gap(px(4.)).child(legend).child(
        div().relative().flex_1().min_h_0().ml(px(44.)).mr(px(24.)).mb(px(16.)).border_l_1().border_b_1().border_color(colors::line2())
            .children(y_ticks.iter().skip(1).map(|&y| div().absolute().left_0().right_0().top(up(y)).h(px(1.)).bg(colors::line())
                .child(div().absolute().right(relative(1.0)).mr(px(5.)).top(px(-8.)).text_size(px(10.)).text_color(colors::muted()).whitespace_nowrap().child(stats::text(y, if y_end < 10.0 { 1 } else { 0 })))))
            .children(x_ticks.iter().map(|&x| div().absolute().left(across(x)).bottom(px(-16.)).ml(px(-8.)).text_size(px(10.)).text_color(colors::muted()).whitespace_nowrap()
                .child(if x == 0.0 { "0".to_owned() } else if Some(&x) == x_ticks.last() { format!("{} {x_unit}", stats::text(x, 0)) } else { stats::text(x, 0) })))
            .child(canvas(|_, _, _| {}, move |bounds, _, window, _| {
                for curve in &curves {
                    let mut path = PathBuilder::stroke(px(2.));
                    for (index, (x, y)) in curve.points.iter().enumerate() {
                        let at = point(bounds.left() + bounds.size.width * (x / x_end.max(1e-9)) as f32, bounds.bottom() - bounds.size.height * (y / y_end.max(1e-9)) as f32);
                        if index == 0 { path.move_to(at) } else { path.line_to(at) }
                    }
                    if let Ok(path) = path.build() {
                        window.paint_path(path, curve.color);
                    }
                }
            }).absolute().inset_0()))
}
