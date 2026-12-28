//! The window. State changes go through the store; everything on screen is drawn from it.
pub mod colors;
mod dock;
mod fit;
mod fleet;
mod ime;
mod library;
mod market;
mod parts;
mod results;
mod show;

use crate::{catalog::{self, MarketRow}, compare::{Graph, Question, Scenario}, fleet::FleetResult, model::{self, How, Picked}, settings, stats, store::Store};
use gpui_kit::component::{
    button::{Button, ButtonVariants}, input::{InputEvent, InputState}, menu::{PopupMenu, PopupMenuItem}, resizable::{resizable_panel, v_resizable}, *,
};
use gpui_kit::{prelude::FluentBuilder, *};
use parts::*;
use serde_json::Value;
use std::{collections::{HashMap, HashSet}, path::PathBuf, rc::Rc, time::Duration};

/// First asks where the library is, then shows it.
pub struct Shell {
    main: Option<Entity<Main>>,
    problem: Option<String>,
    suggested: PathBuf,
}

impl Shell {
    pub fn new(path: Option<PathBuf>, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let mut shell = Self { main: None, problem: None, suggested: settings::suggested_path() };
        if let Some(path) = path {
            shell.open(path, false, window, cx);
        }
        let this = cx.entity().downgrade();
        window.on_window_should_close(cx, move |_, cx| {
            this.update(cx, |this, cx| this.main.as_ref().is_none_or(|main| main.update(cx, |main, cx| main.may_close(cx)))).unwrap_or(true)
        });
        shell
    }

    pub fn main(&self) -> Option<&Entity<Main>> {
        self.main.as_ref()
    }

    fn open(&mut self, path: PathBuf, remember: bool, window: &mut Window, cx: &mut Context<Self>) {
        match Store::open(&path) {
            Ok(store) => {
                if remember {
                    settings::remember_library(&path);
                }
                let main = cx.new(|cx| Main::new(store, window, cx));
                cx.subscribe_in(&main, window, |this, _, event: &ChangeFolder, window, cx| this.open(event.0.clone(), true, window, cx)).detach();
                self.main = Some(main);
            }
            Err(error) => {
                let text = format!("打不开文件夹 {}：{}", path.display(), error.message);
                match &self.main {
                    Some(main) => main.update(cx, |main, cx| main.tell(text, true, cx)),
                    None => {
                        self.problem = Some(text);
                        self.suggested = path;
                    }
                }
            }
        }
        cx.notify();
    }

    fn choose(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let answer = cx.prompt_for_paths(folder_prompt());
        cx.spawn_in(window, async move |this, cx| {
            if let Ok(Ok(Some(paths))) = answer.await {
                if let Some(path) = paths.into_iter().next() {
                    let _ = this.update_in(cx, |this, window, cx| this.open(path, true, window, cx));
                }
            }
        }).detach();
    }
}

fn folder_prompt() -> PathPromptOptions {
    PathPromptOptions { files: false, directories: true, multiple: false, prompt: Some("用这个文件夹".into()) }
}

impl Render for Shell {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if let Some(main) = &self.main {
            return main.clone().into_any_element();
        }
        v_flex().size_full().font(colors::text_font()).items_center().justify_center().gap_4()
            .child(div().text_xl().child("配置存在哪个文件夹？"))
            .child(div().text_color(cx.theme().muted_foreground).child("每个配置是里面的一个文件，可以备份、同步，也可以给别的程序用。"))
            .children(self.problem.clone().map(|problem| div().text_color(cx.theme().danger).child(problem)))
            .child(self.suggested.display().to_string())
            .child(h_flex().gap_2()
                .child(Button::new("use-folder").primary().label("用这个文件夹").on_click(cx.listener(|this, _, window, cx| this.open(this.suggested.clone(), true, window, cx))))
                .child(Button::new("other-folder").label("选别的…").on_click(cx.listener(|this, _, window, cx| this.choose(window, cx)))))
            .into_any_element()
    }
}

struct ChangeFolder(PathBuf);
impl EventEmitter<ChangeFolder> for Main {}

/// The workbench is for the user, with everything on one page; the show is what an agent puts in front of them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Workbench,
    Show,
}

/// What the left column lists.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side {
    Market,
    Fits,
    Records,
}

/// What is below the fit.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Dock {
    Compare,
    Fits,
    Graph,
    Fleet,
}

type Lines = Vec<Option<Rc<[(f64, f64)]>>>;

pub struct Main {
    pub store: Store,
    pub mode: Mode,
    pub side: Side,
    pub dock: Dock,
    dock_open: bool,
    /// The fit in the middle and the fleet below it, by id.
    pub fit: Option<String>,
    pub fleet: Option<String>,
    /// The chosen row of the fit, and the market item being looked at.
    pub picked: Option<Picked>,
    pub preview: Option<u64>,
    how: How,

    market: market::Market,
    fits: Vec<library::Row>,
    folders_closed: HashSet<String>,
    fit_search: Entity<InputState>,
    item_search: Entity<InputState>,
    name: Entity<InputState>,
    fleet_name: Entity<InputState>,
    /// What the name fields were filled with, to tell the user's typing from a name changed elsewhere.
    shown_name: String,
    shown_fleet_name: String,
    window: AnyWindowHandle,
    /// Distance fields of the open fleet, by relation id.
    distances: HashMap<String, Entity<InputState>>,

    pub fit_result: Option<Result<Value, String>>,
    pub fleet_result: Option<Result<FleetResult, String>>,
    question: Question,
    pub scenarios: Vec<Scenario>,
    /// Fits next to the open one in the comparison and the graph.
    compared: Vec<String>,
    compared_results: HashMap<String, Result<Value, String>>,
    graph: Graph,
    lines: Lines,
    pub page: Option<show::Shown>,
    page_time: Option<std::time::SystemTime>,
    /// A page the user has not looked at yet.
    page_new: bool,

    notice: Option<(String, bool)>,
    save_problem: Option<String>,
    saving: bool,
    save_again: bool,
    close_anyway: bool,
    calculation: Task<()>,
    dock_calculation: Task<()>,
    page_calculation: Task<()>,
    save_timer: Task<()>,
    _page_watch: Task<()>,
    _subscriptions: Vec<Subscription>,
}

impl Main {
    pub fn new(store: Store, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let field = |text: &'static str, window: &mut Window, cx: &mut Context<Self>| cx.new(|cx| InputState::new(window, cx).placeholder(text));
        let fit_search = field("搜索名字、舰船或标签", window, cx);
        let item_search = field("搜索物品（中文 / English / 简称）", window, cx);
        let name = field("名字", window, cx);
        let fleet_name = field("舰队名字", window, cx);
        let subscriptions = vec![
            cx.subscribe_in(&fit_search, window, |this, _, event: &InputEvent, window, cx| match event {
                InputEvent::Change => { this.list_fits(cx); cx.notify(); }
                InputEvent::Blur => ime::cancel_composition(window),
                _ => {}
            }),
            cx.subscribe_in(&item_search, window, |this, _, event: &InputEvent, window, cx| match event {
                InputEvent::Change => { this.list_market(cx); cx.notify(); }
                InputEvent::PressEnter { .. } => if let Some(item) = this.first_found(cx) { this.pick(item, window, cx) },
                InputEvent::Blur => ime::cancel_composition(window),
                _ => {}
            }),
            cx.subscribe_in(&name, window, |this, _, event: &InputEvent, window, cx| if matches!(event, InputEvent::Blur | InputEvent::PressEnter { .. }) {
                ime::cancel_composition(window);
                this.take_names(cx);
            }),
            cx.subscribe_in(&fleet_name, window, |this, _, event: &InputEvent, window, cx| if matches!(event, InputEvent::Blur | InputEvent::PressEnter { .. }) {
                ime::cancel_composition(window);
                this.take_names(cx);
            }),
            // Another program may have changed the folder while the user was away.
            cx.observe_window_activation(window, |this, window, cx| if window.is_window_active() { this.save(cx) }),
        ];
        let watch = cx.spawn(async move |this, cx| loop {
            if this.update(cx, |this: &mut Self, cx| this.look_for_page(cx)).is_err() {
                return;
            }
            cx.background_executor().timer(Duration::from_millis(700)).await;
        });
        let side = if store.library.fits.is_empty() { Side::Market } else { Side::Fits };
        let mut main = Self {
            store, mode: Mode::Workbench, side, dock: Dock::Compare, dock_open: true, fit: None, fleet: None, picked: None, preview: None, how: How::Smart,
            market: Default::default(), fits: Vec::new(), folders_closed: HashSet::new(), fit_search, item_search, name, fleet_name,
            shown_name: String::new(), shown_fleet_name: String::new(), window: window.window_handle(), distances: HashMap::new(),
            fit_result: None, fleet_result: None, question: Question::Variations, scenarios: Vec::new(), compared: Vec::new(), compared_results: HashMap::new(),
            graph: Graph::Damage, lines: Vec::new(), page: None, page_time: None, page_new: false,
            notice: None, save_problem: None, saving: false, save_again: false, close_anyway: false,
            calculation: Task::ready(()), dock_calculation: Task::ready(()), page_calculation: Task::ready(()), save_timer: Task::ready(()),
            _page_watch: watch, _subscriptions: subscriptions,
        };
        main.list_fits(cx);
        main.list_market(cx);
        // Something to look at from the start: what the user changed last.
        let last = main.store.library.fits.values().max_by_key(|fit| fit.modified.clone()).map(|fit| fit.id.clone());
        if let Some(id) = last {
            main.open_fit(id, window, cx);
        }
        main
    }

    pub fn tell(&mut self, text: impl Into<String>, bad: bool, cx: &mut Context<Self>) {
        self.notice = Some((text.into(), bad));
        cx.notify();
    }

    pub fn notice(&self) -> Option<&str> {
        self.notice.as_ref().map(|(text, _)| text.as_str())
    }

    /// A market item was taken: a hull starts a new fit, anything else goes into the open one.
    pub fn pick(&mut self, item: u64, window: &mut Window, cx: &mut Context<Self>) {
        self.preview = None;
        if catalog::kind(item) == catalog::Kind::Ship {
            let document = model::new_fit(item, &catalog::name(item));
            let id = document.id.clone();
            self.store.put_fit(document);
            self.open_fit(id, window, cx);
            return self.changed(cx);
        }
        let Some(id) = self.fit.clone() else { return self.tell("先打开一个配置，或者双击一艘船新建一个", true, cx) };
        let (picked, how, mut result) = (self.picked, self.how, Err(String::new()));
        self.store.edit_fit(&id, |document| result = model::place(&mut document.fit, picked, item, how));
        match result {
            Ok(text) => self.tell(text, false, cx),
            Err(text) => self.tell(text, true, cx),
        }
        self.changed(cx);
    }

    /// One click on a market item: shows it and what it would change.
    fn look_at(&mut self, item: u64, cx: &mut Context<Self>) {
        self.preview = Some(item);
        self.calculate_dock(cx);
        cx.notify();
    }

    pub fn choose(&mut self, picked: Option<Picked>, cx: &mut Context<Self>) {
        self.picked = picked;
        self.preview = None;
        self.calculate_dock(cx);
        cx.notify();
    }

    pub fn open_fit(&mut self, id: String, window: &mut Window, cx: &mut Context<Self>) {
        self.take_names(cx);
        self.fit_result = None;
        self.picked = None;
        self.preview = None;
        self.scenarios.clear();
        self.fit = Some(id);
        self.show_names(window, cx);
        self.calculate(cx);
        cx.notify();
    }

    pub fn open_fleet(&mut self, id: String, window: &mut Window, cx: &mut Context<Self>) {
        self.take_names(cx);
        self.fleet_result = None;
        self.fleet = Some(id);
        self.dock = Dock::Fleet;
        self.dock_open = true;
        self.show_names(window, cx);
        self.distances.clear();
        self.list_distances(window, cx);
        self.calculate_dock(cx);
        cx.notify();
    }

    fn fit_name(&self) -> Option<String> {
        self.store.library.fits.get(self.fit.as_ref()?).map(|fit| fit.name.clone())
    }
    fn group_name(&self) -> Option<String> {
        self.store.library.groups.get(self.fleet.as_ref()?).map(|group| group.name.clone())
    }

    fn show_names(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (fit, fleet) = (self.fit_name().unwrap_or_default(), self.group_name().unwrap_or_default());
        for (field, text, shown) in [(&self.name, fit, &mut self.shown_name), (&self.fleet_name, fleet, &mut self.shown_fleet_name)] {
            if field.read(cx).value() != text.as_str() {
                field.update(cx, |input, cx| input.set_value(text.clone(), window, cx));
            }
            *shown = text;
        }
    }

    /// The name fields are taken over when the user is done with them, so undo goes back one name and not one letter.
    fn take_names(&mut self, cx: &mut Context<Self>) {
        let typed = |field: &Entity<InputState>, shown: &str| Some(field.read(cx).value().trim().to_owned()).filter(|text| !text.is_empty() && text != shown);
        let (fit, fleet) = (typed(&self.name, &self.shown_name), typed(&self.fleet_name, &self.shown_fleet_name));
        let mut changed = false;
        if let (Some(text), Some(id), Some(_)) = (fit, self.fit.clone(), self.fit_name()) {
            self.shown_name = text.clone();
            self.store.edit_fit(&id, |document| document.name = text);
            changed = true;
        }
        if let (Some(text), Some(id), Some(_)) = (fleet, self.fleet.clone(), self.group_name()) {
            self.shown_fleet_name = text.clone();
            self.store.edit_group(&id, |group| group.name = text);
            changed = true;
        }
        if changed {
            self.changed(cx);
        }
    }

    /// After every change of the library.
    pub(crate) fn changed(&mut self, cx: &mut Context<Self>) {
        self.close_anyway = false;
        self.redraw(cx);
        self.save_timer = cx.spawn(async move |this, cx| {
            cx.background_executor().timer(Duration::from_millis(600)).await;
            let _ = this.update(cx, |this, cx| this.save(cx));
        });
    }

    fn redraw(&mut self, cx: &mut Context<Self>) {
        let library = &self.store.library;
        self.fit.take_if(|id| !library.fits.contains_key(id));
        self.fleet.take_if(|id| !library.groups.contains_key(id));
        self.compared.retain(|id| library.fits.contains_key(id));
        let fit = self.fit.as_ref().map(|id| &library.fits[id].fit);
        self.picked = self.picked.filter(|picked| fit.is_some_and(|fit| model::item_at(fit, *picked).is_some()));
        self.list_fits(cx);
        self.calculate(cx);
        cx.notify();
    }

    /// Prepares here, calculates in the background. A newer calculation replaces one that is still running.
    fn calculate(&mut self, cx: &mut Context<Self>) {
        self.calculation = match &self.fit {
            Some(id) => {
                let request = stats::request(&self.store.library, id);
                cx.spawn(async move |this, cx| {
                    let result = cx.background_executor().spawn(async move { request.and_then(|request| stats::run(&request)) }).await;
                    let _ = this.update(cx, |this, cx| { this.fit_result = Some(result); cx.notify(); });
                })
            }
            None => Task::ready(()),
        };
        self.calculate_dock(cx);
    }

    /// Brings folder and memory together, away from the screen.
    pub fn save(&mut self, cx: &mut Context<Self>) {
        if self.saving {
            self.save_again = true;
            return;
        }
        self.saving = true;
        let save = self.store.save();
        cx.spawn(async move |this, cx| {
            let result = cx.background_executor().spawn(async move { save.run() }).await;
            let _ = this.update(cx, |this, cx| {
                this.saving = false;
                this.after_save(result, cx);
                if std::mem::take(&mut this.save_again) {
                    this.save(cx);
                }
            });
        }).detach();
    }

    fn after_save(&mut self, result: Result<crate::store::Saved, exfa_format::FormatError>, cx: &mut Context<Self>) {
        match result {
            Ok(saved) => {
                self.save_problem = None;
                let before = self.store.library.clone();
                let copies = self.store.saved(saved);
                if !copies.is_empty() {
                    self.tell(format!("别的程序也改了 {}，你的版本另存了一份", copies.join("、")), true, cx);
                    self.changed(cx);
                }
                if before != self.store.library {
                    self.redraw(cx);
                    self.refill(cx);
                }
            }
            Err(error) => self.save_problem = Some(error.message),
        }
        cx.notify();
    }

    /// Fills the fields again after the open record changed under them.
    fn refill(&mut self, cx: &mut Context<Self>) {
        let (window, this) = (self.window, cx.entity());
        cx.defer(move |cx| {
            let _ = window.update(cx, |_, window, cx| this.update(cx, |this, cx| {
                let typing = this.name.read(cx).value().trim() != this.shown_name.trim() || this.fleet_name.read(cx).value().trim() != this.shown_fleet_name.trim();
                if !typing {
                    this.show_names(window, cx);
                }
                this.distances.clear();
                this.list_distances(window, cx);
                cx.notify();
            }));
        });
    }

    /// Saves what is left. When that fails the window stays open once, so the user can read why.
    fn may_close(&mut self, cx: &mut Context<Self>) -> bool {
        self.take_names(cx);
        if self.store.is_saved() || self.close_anyway {
            return true;
        }
        let result = self.store.save().run();
        let done = result.is_ok();
        self.after_save(result, cx);
        self.close_anyway = !done;
        done
    }

    fn undo(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.take_names(cx);
        if self.store.undo() {
            self.changed(cx);
            self.show_names(window, cx);
            self.distances.clear();
            self.list_distances(window, cx);
        }
    }

    fn change_folder(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.may_close(cx) {
            return;
        }
        let answer = cx.prompt_for_paths(folder_prompt());
        cx.spawn_in(window, async move |this, cx| {
            if let Ok(Ok(Some(paths))) = answer.await {
                if let Some(path) = paths.into_iter().next() {
                    let _ = this.update(cx, |_, cx| cx.emit(ChangeFolder(path)));
                }
            }
        }).detach();
    }

    fn header(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let meta = exfa_core::meta();
        let facts = format!("SDE {} · {}", meta["sde_build"], meta["engine"].as_str().unwrap_or_default());
        let mode = |id: &'static str, label: &'static str, mode: Mode, cx: &mut Context<Self>| choice_button(id, label, self.mode == mode)
            .on_click(cx.listener(move |this, _, _, cx| this.switch(mode, cx)));
        let how = |id: &'static str, label: &'static str, how: How, cx: &mut Context<Self>| choice_button(id, label, self.how == how)
            .on_click(cx.listener(move |this, _, _, cx| { this.how = how; this.calculate_dock(cx); cx.notify(); }));
        h_flex().w_full().h(px(30.)).flex_none().px(px(8.)).gap(px(8.)).bg(colors::panel()).border_b_1().border_color(colors::line())
            .child(div().text_size(px(13.)).font_weight(FontWeight::BOLD).text_color(colors::accent()).child("EXFA"))
            .child(h_flex().gap(px(2.)).child(mode("mode-workbench", "工作台", Mode::Workbench, cx))
                .child(mode("mode-show", if self.page_new { "展示 ●" } else { "展示" }, Mode::Show, cx)))
            .child(div().text_color(colors::dim()).text_size(px(11.)).whitespace_nowrap().overflow_hidden().child(facts))
            .child(div().flex_1())
            .when(self.mode == Mode::Workbench, |view| view
                .child(h_flex().gap(px(2.)).child(how("how-smart", "智能", How::Smart, cx)).child(how("how-replace", "替换", How::Replace, cx)).child(how("how-add", "添加", How::Add, cx)))
                .child(mini("new-fit", "新配置").on_click(cx.listener(|this, _, window, cx| this.look_for_hull(window, cx))))
                .child(mini("new-fleet", "新舰队").on_click(cx.listener(|this, _, window, cx| this.new_fleet(window, cx))))
                .child(self.import_button(cx))
                .child(mini("undo", "撤销").when(!self.store.can_undo(), |view| view.opacity(0.5)).on_click(cx.listener(|this, _, window, cx| this.undo(window, cx)))))
            .child(mini("folder", self.store.path().display().to_string()).max_w(px(260.)).overflow_hidden().on_click(cx.listener(|this, _, window, cx| this.change_folder(window, cx))))
    }

    pub fn switch(&mut self, mode: Mode, cx: &mut Context<Self>) {
        self.take_names(cx);
        self.mode = mode;
        if mode == Mode::Show {
            self.page_new = false;
        }
        cx.notify();
    }

    fn footer(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let (text, bad) = match (&self.save_problem, &self.notice) {
            (Some(problem), _) => (format!("没有存上：{problem}"), true),
            (None, Some((text, bad))) => (text.clone(), *bad),
            (None, None) => {
                let unreadable = self.store.unreadable();
                if unreadable.is_empty() { (if self.mode == Mode::Workbench { "单击看效果，双击装上；右键有更多" } else { "" }.to_owned(), false) } else { (format!("读不了，原样留着：{}", unreadable.join("、")), true) }
            }
        };
        h_flex().w_full().h(px(20.)).flex_none().px(px(8.)).gap(px(8.)).bg(colors::panel()).border_t_1().border_color(colors::line()).text_size(px(11.)).text_color(colors::muted())
            .child(div().flex_1().min_w_0().truncate().when(bad, |view| view.text_color(colors::bad())).child(text))
            .when(self.save_problem.is_some(), |view| view.child(mini("retry", "再试一次").on_click(cx.listener(|this, _, _, cx| this.save(cx)))))
            .child(if self.store.is_saved() { "已保存" } else { "正在保存" })
    }

    fn workbench(&self, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let wide = window.viewport_size().width >= px(1800.);
        let column = |width: f32| div().w(px(width)).h_full().flex_none().bg(colors::panel()).border_color(colors::line());
        let middle = self.fit_view(window, cx).into_any_element();
        let middle = if self.dock_open {
            v_resizable("middle").child(resizable_panel().child(middle))
                .child(resizable_panel().size(px(290.)).size_range(px(110.)..px(900.)).child(self.dock_view(cx))).into_any_element()
        } else {
            v_flex().size_full().child(div().flex_1().min_h_0().child(middle)).child(self.dock_view(cx)).into_any_element()
        };
        h_flex().flex_1().min_h_0().w_full().items_start()
            .child(column(if wide { 300. } else { 270. }).border_r_1().child(self.left_view(cx)))
            .child(div().flex_1().min_w_0().h_full().child(middle))
            .child(column(if wide { 340. } else { 300. }).border_l_1().child(self.stats_view(cx))).into_any_element()
    }

    fn left_view(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let side = |id: &'static str, label: String, side: Side, cx: &mut Context<Self>| tab(id, label, self.side == side)
            .on_click(cx.listener(move |this, _, _, cx| { this.side = side; cx.notify(); }));
        v_flex().size_full()
            .child(h_flex().w_full().flex_none().border_b_1().border_color(colors::line())
                .child(side("side-market", "市场".to_owned(), Side::Market, cx))
                .child(side("side-fits", format!("配置 ({})", self.store.library.fits.len()), Side::Fits, cx))
                .child(side("side-records", "档案".to_owned(), Side::Records, cx)))
            .child(div().flex_1().min_h_0().w_full().child(match self.side {
                Side::Market => self.market_view(cx).into_any_element(),
                Side::Fits => self.library_view(cx).into_any_element(),
                Side::Records => self.records_view(cx).into_any_element(),
            }))
    }
}

impl Render for Main {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let body = match self.mode {
            Mode::Workbench => self.workbench(window, cx),
            Mode::Show => self.show_view(window, cx),
        };
        v_flex().size_full().font(colors::text_font()).text_xs().line_height(px(16.)).bg(colors::bg()).text_color(colors::fg())
            .child(self.header(cx)).child(body).child(self.footer(cx))
    }
}

/// A menu line that changes the window's state.
fn choice(menu: PopupMenu, main: &WeakEntity<Main>, label: impl Into<SharedString>, checked: bool, run: impl Fn(&mut Main, &mut Window, &mut Context<Main>) + 'static) -> PopupMenu {
    let main = main.clone();
    menu.item(PopupMenuItem::new(label).checked(checked).on_click(move |_, window, cx| {
        let _ = main.update(cx, |main, cx| run(main, window, cx));
    }))
}
