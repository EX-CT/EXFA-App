//! The window. State changes go through the store; everything on screen is drawn from it.
mod fit;
mod fleet;
pub mod icons;
mod ime;
mod library;
mod results;

use crate::{catalog, fleet::FleetResult, model, settings, stats, store::Store};
use gpui_kit::component::{
    button::{Button, ButtonVariants}, input::{InputEvent, InputState}, menu::{PopupMenu, PopupMenuItem}, status_bar::StatusBar, *,
};
use gpui_kit::{assets::IconName, prelude::FluentBuilder, *};
use serde_json::Value;
use std::{collections::HashMap, path::PathBuf, time::Duration};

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
        v_flex().size_full().items_center().justify_center().gap_4()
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

#[derive(Clone, Debug, PartialEq)]
pub enum Open {
    Nothing,
    /// Looking for the hull of a new fit.
    NewFit,
    Fit(String),
    Fleet(String),
}

struct FitRow {
    id: String,
    name: SharedString,
    ship: SharedString,
}

pub struct Main {
    pub store: Store,
    pub open: Open,
    fleets_shown: bool,
    fits: Vec<FitRow>,
    found: Vec<u64>,
    fit_search: Entity<InputState>,
    item_search: Entity<InputState>,
    name: Entity<InputState>,
    /// What the name field was filled with, to tell the user's typing from a name changed elsewhere.
    shown_name: String,
    window: AnyWindowHandle,
    /// Distance fields of the open fleet, by relation id.
    distances: HashMap<String, Entity<InputState>>,
    pub fit_result: Option<Result<Value, String>>,
    pub fleet_result: Option<Result<FleetResult, String>>,
    notice: Option<(String, bool)>,
    save_problem: Option<String>,
    saving: bool,
    save_again: bool,
    close_anyway: bool,
    calculation: Task<()>,
    save_timer: Task<()>,
    _subscriptions: Vec<Subscription>,
}

impl Main {
    pub fn new(store: Store, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let field = |text: &'static str, window: &mut Window, cx: &mut Context<Self>| cx.new(|cx| InputState::new(window, cx).placeholder(text));
        let fit_search = field("搜索名字或舰船", window, cx);
        let item_search = field("搜索装备、弹药、无人机、植入体", window, cx);
        let name = field("名字", window, cx);
        let subscriptions = vec![
            cx.subscribe_in(&fit_search, window, |this, _, event: &InputEvent, window, cx| match event {
                InputEvent::Change => { this.list_fits(cx); cx.notify(); }
                InputEvent::Blur => ime::cancel_composition(window),
                _ => {}
            }),
            cx.subscribe_in(&item_search, window, |this, _, event: &InputEvent, window, cx| match event {
                InputEvent::Change => { this.find_items(cx); cx.notify(); }
                InputEvent::PressEnter { .. } => if let Some(&item) = this.found.first() { this.pick(item, window, cx) },
                InputEvent::Blur => ime::cancel_composition(window),
                _ => {}
            }),
            cx.subscribe_in(&name, window, |this, _, event: &InputEvent, window, cx| if matches!(event, InputEvent::Blur | InputEvent::PressEnter { .. }) {
                ime::cancel_composition(window);
                this.take_name(cx);
            }),
            // Another program may have changed the folder while the user was away.
            cx.observe_window_activation(window, |this, window, cx| if window.is_window_active() { this.save(cx) }),
        ];
        let mut main = Self {
            store, open: Open::Nothing, fleets_shown: false, fits: Vec::new(), found: Vec::new(), fit_search, item_search, name,
            shown_name: String::new(), window: window.window_handle(),
            distances: HashMap::new(), fit_result: None, fleet_result: None, notice: None, save_problem: None, saving: false, save_again: false,
            close_anyway: false, calculation: Task::ready(()), save_timer: Task::ready(()), _subscriptions: subscriptions,
        };
        main.list_fits(cx);
        main
    }

    pub fn tell(&mut self, text: impl Into<String>, bad: bool, cx: &mut Context<Self>) {
        self.notice = Some((text.into(), bad));
        cx.notify();
    }

    pub fn notice(&self) -> Option<&str> {
        self.notice.as_ref().map(|(text, _)| text.as_str())
    }

    fn list_fits(&mut self, cx: &mut Context<Self>) {
        let text = self.fit_search.read(cx).value().trim().to_lowercase();
        let has = |own: &str| own.to_lowercase().contains(&text);
        self.fits = self.store.library.fits.values().filter_map(|fit| {
            let ship = catalog::name(fit.fit.ship.type_id);
            let shown = text.is_empty() || has(&fit.name) || has(&ship) || has(catalog::english_name(fit.fit.ship.type_id))
                || fit.tags.iter().flatten().any(|tag| has(tag));
            shown.then(|| FitRow { id: fit.id.clone(), name: fit.name.clone().into(), ship: ship.into() })
        }).collect();
        self.fits.sort_by(|left, right| (&left.name, &left.id).cmp(&(&right.name, &right.id)));
    }

    fn find_items(&mut self, cx: &mut Context<Self>) {
        let text = self.item_search.read(cx).value();
        let kinds = if self.open == Open::NewFit { catalog::SHIPS } else { catalog::FITTABLE };
        self.found = if text.trim().is_empty() { Vec::new() } else { catalog::search(text.trim(), kinds, 60) };
    }

    /// An item of the search list: a hull starts a new fit, anything else goes into the open one.
    pub fn pick(&mut self, item: u64, window: &mut Window, cx: &mut Context<Self>) {
        match self.open.clone() {
            Open::NewFit => {
                let document = model::new_fit(item, &catalog::name(item));
                let id = document.id.clone();
                self.store.put_fit(document);
                self.show(Open::Fit(id), window, cx);
                self.changed(cx);
            }
            Open::Fit(id) => {
                let mut fits = true;
                self.store.edit_fit(&id, |document| fits = model::add_item(&mut document.fit, item));
                if !fits {
                    self.tell(format!("{} 不能装在这里", catalog::name(item)), true, cx);
                }
                self.changed(cx);
            }
            Open::Nothing | Open::Fleet(_) => {}
        }
    }

    pub fn show(&mut self, open: Open, window: &mut Window, cx: &mut Context<Self>) {
        self.take_name(cx);
        self.fit_result = None;
        self.fleet_result = None;
        self.open = open;
        let new_fit = self.open == Open::NewFit;
        self.item_search.update(cx, |input, cx| {
            input.set_value("", window, cx);
            input.set_placeholder(if new_fit { "船名，中文、英文都行" } else { "搜索装备、弹药、无人机、植入体" }, window, cx);
        });
        self.found.clear();
        self.show_name(window, cx);
        self.distances.clear();
        self.list_distances(window, cx);
        self.calculate(cx);
        cx.notify();
    }

    fn open_name(&self) -> Option<String> {
        match &self.open {
            Open::Fit(id) => self.store.library.fits.get(id).map(|fit| fit.name.clone()),
            Open::Fleet(id) => self.store.library.groups.get(id).map(|group| group.name.clone()),
            _ => None,
        }
    }

    fn show_name(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let text = self.open_name().unwrap_or_default();
        self.shown_name = text.clone();
        if self.name.read(cx).value() != text.as_str() {
            self.name.update(cx, |input, cx| input.set_value(text, window, cx));
        }
    }

    /// The name field is taken over when the user is done with it, so undo goes back one name and not one letter.
    fn take_name(&mut self, cx: &mut Context<Self>) {
        let text = self.name.read(cx).value().trim().to_owned();
        if text.is_empty() || text == self.shown_name || self.open_name().is_none() {
            return;
        }
        self.shown_name = text.clone();
        match self.open.clone() {
            Open::Fit(id) => self.store.edit_fit(&id, |document| document.name = text),
            Open::Fleet(id) => self.store.edit_group(&id, |group| group.name = text),
            _ => {}
        }
        self.changed(cx);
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
        let gone = match &self.open {
            Open::Fit(id) => !self.store.library.fits.contains_key(id),
            Open::Fleet(id) => !self.store.library.groups.contains_key(id),
            _ => false,
        };
        if gone {
            self.open = Open::Nothing;
        }
        self.list_fits(cx);
        self.calculate(cx);
        cx.notify();
    }

    /// Prepares here, calculates in the background. A newer calculation replaces one that is still running.
    fn calculate(&mut self, cx: &mut Context<Self>) {
        self.calculation = match &self.open {
            Open::Fit(id) => {
                let request = stats::request(&self.store.library, id);
                cx.spawn(async move |this, cx| {
                    let result = cx.background_executor().spawn(async move { request.and_then(|request| stats::run(&request)) }).await;
                    let _ = this.update(cx, |this, cx| { this.fit_result = Some(result); cx.notify(); });
                })
            }
            Open::Fleet(id) => {
                let prepared = crate::fleet::prepare(&self.store.library, &self.store.library.groups[id]);
                cx.spawn(async move |this, cx| {
                    let result = cx.background_executor().spawn(async move { prepared.and_then(|prepared| prepared.run()) }).await;
                    let _ = this.update(cx, |this, cx| { this.fleet_result = Some(result); cx.notify(); });
                })
            }
            _ => Task::ready(()),
        };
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
                let typing = this.name.read(cx).value().trim() != this.shown_name.trim();
                if !typing {
                    this.show_name(window, cx);
                }
                this.distances.clear();
                this.list_distances(window, cx);
                cx.notify();
            }));
        });
    }

    /// Saves what is left. When that fails the window stays open once, so the user can read why.
    fn may_close(&mut self, cx: &mut Context<Self>) -> bool {
        self.take_name(cx);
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
        self.take_name(cx);
        if self.store.undo() {
            self.changed(cx);
            self.show_name(window, cx);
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

    fn toolbar(&self, cx: &mut Context<Self>) -> impl IntoElement {
        h_flex().w_full().px_3().py_2().gap_2().border_b_1().border_color(cx.theme().border)
            .child(Button::new("new-fit").primary().small().icon(IconName::Plus).label("新配置").on_click(cx.listener(|this, _, window, cx| {
                this.show(Open::NewFit, window, cx);
                this.item_search.focus_handle(cx).focus(window, cx);
            })))
            .child(Button::new("new-fleet").small().icon(IconName::Plus).label("新舰队").on_click(cx.listener(|this, _, window, cx| this.new_fleet(window, cx))))
            .child(self.import_button(cx))
            .child(Button::new("undo").small().icon(IconName::Undo2).label("撤销").disabled(!self.store.can_undo())
                .on_click(cx.listener(|this, _, window, cx| this.undo(window, cx))))
            .child(div().flex_1())
            .child(Button::new("folder").small().ghost().icon(IconName::Folder).label(self.store.path().display().to_string()).tooltip("换一个配置文件夹")
                .on_click(cx.listener(|this, _, window, cx| this.change_folder(window, cx))))
    }

    fn status(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let (text, bad) = match (&self.save_problem, &self.notice) {
            (Some(problem), _) => (format!("没有存上：{problem}"), true),
            (None, Some((text, bad))) => (text.clone(), *bad),
            (None, None) => {
                let unreadable = self.store.unreadable();
                if unreadable.is_empty() { (String::new(), false) } else { (format!("读不了，原样留着：{}", unreadable.join("、")), true) }
            }
        };
        let color = if bad { cx.theme().danger } else { cx.theme().muted_foreground };
        StatusBar::new()
            .left(div().text_color(color).child(text))
            .when(self.save_problem.is_some(), |bar| bar.left(Button::new("retry").xsmall().label("再试一次").on_click(cx.listener(|this, _, _, cx| this.save(cx)))))
            .right(div().text_color(cx.theme().muted_foreground).child(if self.store.is_saved() { "已保存" } else { "正在保存" }))
    }
}

impl Render for Main {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (middle, right) = match self.open.clone() {
            Open::Fit(id) => (self.fit_view(&id, cx).into_any_element(), Some(self.stats_view(cx).into_any_element())),
            Open::Fleet(id) => (self.fleet_view(&id, cx).into_any_element(), Some(self.fleet_results(&id, cx).into_any_element())),
            Open::NewFit => (self.hull_view(cx).into_any_element(), None),
            Open::Nothing => (hint(if self.store.library.fits.is_empty() { "还没有配置。点左上角“新配置”，或者导入一份。" } else { "左边选一个配置，或者新建一个。" }, cx)
                .size_full().p_6().into_any_element(), None),
        };
        v_flex().size_full().text_sm()
            .child(self.toolbar(cx))
            .child(h_flex().flex_1().min_h_0().w_full().items_start()
                .child(div().w(px(270.)).h_full().flex_none().border_r_1().border_color(cx.theme().border).child(self.library_view(cx)))
                .child(div().flex_1().min_w_0().h_full().child(middle))
                .children(right.map(|right| div().w(px(330.)).h_full().flex_none().border_l_1().border_color(cx.theme().border).child(right))))
            .child(self.status(cx))
    }
}

fn hint(text: impl Into<SharedString>, cx: &App) -> Div {
    div().text_color(cx.theme().muted_foreground).child(text.into())
}

fn heading(text: impl Into<SharedString>) -> Div {
    div().font_weight(FontWeight::SEMIBOLD).child(text.into())
}

/// A menu line that changes the window's state.
fn choice(menu: PopupMenu, main: &WeakEntity<Main>, label: impl Into<SharedString>, checked: bool, run: impl Fn(&mut Main, &mut Window, &mut Context<Main>) + 'static) -> PopupMenu {
    let main = main.clone();
    menu.item(PopupMenuItem::new(label).checked(checked).on_click(move |_, window, cx| {
        let _ = main.update(cx, |main, cx| run(main, window, cx));
    }))
}
