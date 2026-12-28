//! The window. State changes go through the store; everything on screen is drawn from it.
mod about;
mod alternatives;
pub mod colors;
pub mod copilot;
mod dock;
mod fit;
mod fleet;
mod history;
mod ime;
mod library;
mod market;
mod parts;
mod place;
mod results;
mod show;

use crate::{catalog::{self, MarketRow}, compare::{Graph, Question, Scenario}, fleet::FleetResult, lang::{self, t, Lang}, levels::{self, Key, Text}, model::{self, How, Picked}, settings, stats, store::Store, tf, versions::Version};
use gpui_kit::component::{
    button::{Button, ButtonVariants}, input::{InputEvent, InputState, TextareaState}, menu::{PopupMenu, PopupMenuItem}, resizable::{resizable_panel, v_resizable}, *,
};
use gpui_kit::{prelude::FluentBuilder, *};
use parts::*;
use serde_json::Value;
use std::{borrow::Cow, collections::{HashMap, HashSet}, path::PathBuf, rc::Rc, time::Duration};
use exfa_format::FitDocument;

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
                let text = tf!("The folder {} cannot be opened: {}", "打不开文件夹 {}：{}", path.display(), error.message);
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
    PathPromptOptions { files: false, directories: true, multiple: false, prompt: Some(t("Use this folder", "用这个文件夹").into()) }
}

impl Render for Shell {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if let Some(main) = &self.main {
            return main.clone().into_any_element();
        }
        v_flex().size_full().font(colors::text_font()).items_center().justify_center().gap_4()
            .child(div().text_xl().child(t("Where should your fits be kept?", "配置存在哪个文件夹？")))
            .child(div().text_color(cx.theme().muted_foreground).child(t("Every fit is a file in this folder. Back it up, sync it, or use it in other programs.", "每个配置是里面的一个文件，可以备份、同步，也可以给别的程序用。")))
            .children(self.problem.clone().map(|problem| div().text_color(cx.theme().danger).child(problem)))
            .child(self.suggested.display().to_string())
            .child(h_flex().gap_2()
                .child(Button::new("use-folder").primary().label(t("Use this folder", "用这个文件夹")).on_click(cx.listener(|this, _, window, cx| this.open(this.suggested.clone(), true, window, cx))))
                .child(Button::new("other-folder").label(t("Choose another…", "选别的…")).on_click(cx.listener(|this, _, window, cx| this.choose(window, cx)))))
            .into_any_element()
    }
}

struct ChangeFolder(PathBuf);
impl EventEmitter<ChangeFolder> for Main {}

/// What the empty fields say.
mod texts {
    use super::t;
    pub fn fit_search() -> &'static str { t("Search name, ship or tag", "搜索名字、舰船或标签") }
    pub fn item_search() -> &'static str { t("Search items (English / 中文 / slang)", "搜索物品（中文 / English / 简称）") }
    pub fn note() -> &'static str { t("Note", "备注") }
    pub fn say() -> &'static str { t("Tell the agent something", "跟 agent 说一句") }
}

/// The texts of the user that have a field of their own. They are about what is open: a fit, its main or variant, a fleet, a collection or set.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum What {
    FitName,
    FitNotes,
    FitWarning,
    PartName,
    PartNotes,
    PartWarning,
    FleetName,
    PlaceName,
    PlaceNotes,
}

impl What {
    const ALL: [What; 9] = [What::FitName, What::FitNotes, What::FitWarning, What::PartName, What::PartNotes, What::PartWarning, What::FleetName, What::PlaceName, What::PlaceNotes];

    /// What the empty field says.
    fn hint(self) -> &'static str {
        match self {
            What::FitName | What::PlaceName => t("Name", "名字"),
            What::FleetName => t("Fleet name", "舰队名字"),
            What::PartName => t("Name of the main or variant", "主体或变体的名字"),
            What::FitNotes => t("What is this fit for? How is it flown?", "这个配置做什么用？怎么飞？"),
            What::PartNotes => t("What is different about this one, and when to take it?", "这一个有什么不同？什么时候用？"),
            What::FitWarning | What::PartWarning => t("Warning: what must not go wrong", "注意事项：什么一定不能忘"),
            What::PlaceNotes => t("What belongs in here, and what is it used for?", "这里面放什么，用来干什么？"),
        }
    }
    fn is_long(self) -> bool {
        matches!(self, What::FitNotes | What::PartNotes | What::PlaceNotes)
    }
}

enum Field {
    Line(Entity<InputState>),
    Long(Entity<TextareaState>),
}

/// A field, and what it was filled with, to tell the user's typing from a text changed elsewhere.
struct Written {
    what: What,
    field: Field,
    shown: String,
}

impl Written {
    fn typed(&self, cx: &App) -> String {
        match &self.field { Field::Line(line) => line.read(cx).value().trim().to_owned(), Field::Long(long) => long.read(cx).value().trim().to_owned() }
    }
    fn show(&mut self, text: String, window: &mut Window, cx: &mut App) {
        match &self.field {
            Field::Line(line) => line.update(cx, |input, cx| if input.value() != text.as_str() { input.set_value(text.clone(), window, cx) }),
            Field::Long(long) => long.update(cx, |input, cx| if input.value() != text.as_str() { input.set_value(text.clone(), window, cx) }),
        }
        self.shown = text;
    }
    fn say(&self, window: &mut Window, cx: &mut App) {
        match &self.field {
            Field::Line(line) => line.update(cx, |input, cx| input.set_placeholder(self.what.hint(), window, cx)),
            Field::Long(long) => long.update(cx, |input, cx| input.set_placeholder(self.what.hint(), window, cx)),
        }
    }
}

/// The workbench is for the user, with everything on one page; in co-pilot an agent works on a draft of the fit and the user decides;
/// the show is a page an agent puts in front of them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Workbench,
    Copilot,
    Show,
}

/// What the column next to the library lists.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side {
    Market,
    Records,
    /// Notes, variants, alternatives and relations of the open fit.
    About,
}

/// What is below the fit.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Dock {
    Compare,
    Fits,
    Graph,
    Fleet,
    History,
}

/// Width of the library column.
const LIBRARY: f32 = 236.;

type Lines = Vec<Option<Rc<[(f64, f64)]>>>;

pub struct Main {
    pub store: Store,
    pub mode: Mode,
    pub side: Side,
    pub dock: Dock,
    dock_open: bool,
    /// The fit in the middle and the fleet below it, by id.
    pub fit: Option<String>,
    /// The variant on screen; None is the main.
    pub variant: Option<String>,
    pub fleet: Option<String>,
    /// The collection or set whose page is open instead of the fit, by its folder.
    pub place: Option<String>,
    /// Where the next new fit goes.
    new_in: Option<String>,
    /// The chosen row of the fit, and the market item being looked at.
    pub picked: Option<Picked>,
    pub preview: Option<u64>,
    how: How,

    market: market::Market,
    fits: Vec<library::Row>,
    /// Open or closed by the user; otherwise it depends on the window.
    library_open: Option<bool>,
    folders_closed: HashSet<String>,
    /// Fits whose variants are listed below them.
    variants_open: HashSet<String>,
    fit_search: Entity<InputState>,
    item_search: Entity<InputState>,
    written: Vec<Written>,
    /// One field for all notes: it is where the note being written is.
    note: Entity<InputState>,
    noting: Option<about::Noting>,
    place_results: HashMap<String, Result<Value, String>>,
    pub versions: Vec<Version>,
    ticked: Vec<usize>,
    pub pilot: copilot::Pilot,
    say: Entity<InputState>,
    fitted_scroll: ScrollHandle,
    window: AnyWindowHandle,
    /// Distance fields of the open fleet, by relation id.
    distances: HashMap<String, Entity<InputState>>,

    pub fit_result: Option<Result<Value, String>>,
    pub fleet_result: Option<Result<FleetResult, String>>,
    question: Question,
    pub scenarios: Vec<Scenario>,
    /// Fits next to the open one in the comparison and the graph.
    compared: Vec<Key>,
    compared_results: HashMap<Key, Result<Value, String>>,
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
    place_calculation: Task<()>,
    copilot_calculation: Task<()>,
    play_timer: Task<()>,
    save_timer: Task<()>,
    _page_watch: Task<()>,
    _subscriptions: Vec<Subscription>,
}

impl Main {
    pub fn new(store: Store, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let field = |text: &'static str, window: &mut Window, cx: &mut Context<Self>| cx.new(|cx| InputState::new(window, cx).placeholder(text));
        let fit_search = field(texts::fit_search(), window, cx);
        let item_search = field(texts::item_search(), window, cx);
        let note = field(texts::note(), window, cx);
        let say = field(texts::say(), window, cx);
        let written: Vec<_> = What::ALL.into_iter().map(|what| Written {
            what, shown: String::new(), field: if what.is_long() {
                Field::Long(cx.new(|cx| TextareaState::new(window, cx).auto_grow(2, 10).placeholder(what.hint())))
            } else { Field::Line(field(what.hint(), window, cx)) },
        }).collect();
        let mut subscriptions: Vec<_> = written.iter().map(|own| match &own.field {
            Field::Line(line) => cx.subscribe_in(line, window, |this, _, event: &InputEvent, window, cx| if matches!(event, InputEvent::Blur | InputEvent::PressEnter { .. }) {
                ime::cancel_composition(window);
                this.take_names(cx);
            }),
            Field::Long(long) => cx.subscribe_in(long, window, |this, _, event: &InputEvent, window, cx| if matches!(event, InputEvent::Blur) {
                ime::cancel_composition(window);
                this.take_names(cx);
            }),
        }).collect();
        subscriptions.extend([
            cx.subscribe_in(&note, window, |this, _, event: &InputEvent, window, cx| if matches!(event, InputEvent::Blur | InputEvent::PressEnter { .. }) {
                ime::cancel_composition(window);
                this.take_note(cx);
            }),
            cx.subscribe_in(&say, window, |this, _, event: &InputEvent, window, cx| match event {
                InputEvent::PressEnter { .. } => this.send_message(window, cx),
                InputEvent::Blur => ime::cancel_composition(window),
                _ => {}
            }),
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
            // Another program may have changed the folder while the user was away.
            cx.observe_window_activation(window, |this, window, cx| if window.is_window_active() { this.save(cx) }),
        ]);
        let watch = cx.spawn(async move |this, cx| loop {
            if this.update(cx, |this: &mut Self, cx| { this.look_for_page(cx); this.look_for_steps(cx) }).is_err() {
                return;
            }
            cx.background_executor().timer(Duration::from_millis(700)).await;
        });
        let mut main = Self {
            store, mode: Mode::Workbench, side: Side::Market, dock: Dock::Compare, dock_open: true, fit: None, variant: None, fleet: None, place: None, new_in: None, picked: None, preview: None, how: How::Smart,
            market: Default::default(), fits: Vec::new(), library_open: None, folders_closed: HashSet::new(), variants_open: HashSet::new(), fit_search, item_search, written,
            note, noting: None, place_results: HashMap::new(),
            versions: Vec::new(), ticked: Vec::new(), pilot: Default::default(), say, fitted_scroll: ScrollHandle::new(), window: window.window_handle(), distances: HashMap::new(),
            fit_result: None, fleet_result: None, question: Question::Variations, scenarios: Vec::new(), compared: Vec::new(), compared_results: HashMap::new(),
            graph: Graph::Damage, lines: Vec::new(), page: None, page_time: None, page_new: false,
            notice: None, save_problem: None, saving: false, save_again: false, close_anyway: false,
            calculation: Task::ready(()), dock_calculation: Task::ready(()), page_calculation: Task::ready(()), place_calculation: Task::ready(()), copilot_calculation: Task::ready(()), play_timer: Task::ready(()), save_timer: Task::ready(()),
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
            let mut document = model::new_fit(item, &catalog::name(item));
            document.folder = self.new_in.take();
            let id = document.id.clone();
            self.store.put_fit(document);
            self.open_fit(id, window, cx);
            return self.changed(cx);
        }
        let Some(key) = self.key() else { return self.tell(t("Open a fit first, or double-click a ship to start one", "先打开一个配置，或者双击一艘船新建一个"), true, cx) };
        let (picked, how, mut result) = (self.picked, self.how, Err(String::new()));
        self.store.edit(&key, |document| result = model::place(&mut document.fit, picked, item, how));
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

    /// What is on screen: a fit, and which variant of it.
    pub fn key(&self) -> Option<Key> {
        Some(Key { fit: self.fit.clone()?, variant: self.variant.clone() })
    }
    /// The open main or variant as a fit of its own.
    fn document(&self) -> Option<Cow<'_, FitDocument>> {
        levels::loadout(&self.store.library, &self.key()?)
    }

    pub fn open_fit(&mut self, id: String, window: &mut Window, cx: &mut Context<Self>) {
        self.open(Key::main(id), window, cx);
    }

    pub fn open(&mut self, key: Key, window: &mut Window, cx: &mut Context<Self>) {
        self.take_names(cx);
        self.take_note(cx);
        self.place = None;
        self.new_in = None;
        if self.key().as_ref() != Some(&key) {
            self.versions.clear();
            self.ticked.clear();
        }
        let same = self.fit.as_ref() == Some(&key.fit);
        self.fit_result = None;
        self.picked = None;
        self.preview = None;
        self.scenarios.clear();
        self.fit = Some(key.fit);
        self.variant = key.variant;
        self.show_names(window, cx);
        if !same || self.variant.is_some() {
            self.list_fits(cx);
        }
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

    /// The name of what is open, for a sentence or a file.
    fn fit_name(&self) -> Option<String> {
        levels::title(&self.store.library, &self.key()?)
    }
    fn group_name(&self) -> Option<String> {
        self.store.library.groups.get(self.fleet.as_ref()?).map(|group| group.name.clone())
    }

    fn line(&self, what: What) -> &Entity<InputState> {
        match &self.field(what).field { Field::Line(line) => line, Field::Long(_) => unreachable!("{what:?} has several lines") }
    }
    fn long(&self, what: What) -> &Entity<TextareaState> {
        match &self.field(what).field { Field::Long(long) => long, Field::Line(_) => unreachable!("{what:?} is one line") }
    }
    fn field(&self, what: What) -> &Written {
        self.written.iter().find(|own| own.what == what).expect("every text has a field")
    }

    /// What the library has for a field; None when nothing is open that has it.
    fn text_of(&self, what: What) -> Option<String> {
        let fit = || self.store.library.fits.get(self.fit.as_ref()?);
        let part = |text: Text| fit().map(|fit| levels::part_text(fit, self.variant.as_deref(), text).to_owned());
        match what {
            What::FitName => fit().map(|fit| levels::fit_name(fit).to_owned()),
            What::FitNotes => fit().map(|fit| levels::fit_text(fit, Text::Notes).to_owned()),
            What::FitWarning => fit().map(|fit| levels::fit_text(fit, Text::Warning).to_owned()),
            What::PartName => part(Text::Name),
            What::PartNotes => part(Text::Notes),
            What::PartWarning => part(Text::Warning),
            What::FleetName => self.group_name(),
            What::PlaceName => self.open_place().map(|place| levels::place_name(&place).to_owned()),
            What::PlaceNotes => self.open_place().map(|place| levels::place_notes(&place).to_owned()),
        }
    }

    fn write(&mut self, what: What, text: &str, cx: &mut Context<Self>) {
        let (fit, variant) = (self.fit.clone().unwrap_or_default(), self.variant.clone());
        let part = |text: Text, value: &str, store: &mut Store| store.edit_fit(&fit, |document| levels::set_part_text(document, variant.as_deref(), text, value));
        match what {
            What::FitName => self.store.edit_fit(&fit, |document| levels::set_fit_text(document, Text::Name, text)),
            What::FitNotes => self.store.edit_fit(&fit, |document| levels::set_fit_text(document, Text::Notes, text)),
            What::FitWarning => self.store.edit_fit(&fit, |document| levels::set_fit_text(document, Text::Warning, text)),
            What::PartName => part(Text::Name, text, &mut self.store),
            What::PartNotes => part(Text::Notes, text, &mut self.store),
            What::PartWarning => part(Text::Warning, text, &mut self.store),
            What::FleetName => if let Some(id) = self.fleet.clone() { self.store.edit_group(&id, |group| group.name = text.to_owned()) },
            What::PlaceName => self.rename_place(text, cx),
            What::PlaceNotes => if let Some(folder) = self.place.clone() { self.store.describe_folder(&folder, |info| levels::set_place_notes(info, text)) },
        }
    }

    fn show_names(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        for index in 0..self.written.len() {
            let text = self.text_of(self.written[index].what).unwrap_or_default();
            self.written[index].show(text, window, cx);
        }
    }

    /// The fields are taken over when the user is done with them, so undo goes back one name and not one letter.
    fn take_names(&mut self, cx: &mut Context<Self>) {
        let mut changed = false;
        for index in 0..self.written.len() {
            let (what, text) = (self.written[index].what, self.written[index].typed(cx));
            // A main may do without a name of its own.
            let may_be_empty = !matches!(what, What::FitName | What::FleetName | What::PlaceName) && !(what == What::PartName && self.variant.is_some());
            if text == self.written[index].shown.trim() || text.is_empty() && !may_be_empty || self.text_of(what).is_none() {
                continue;
            }
            self.written[index].shown = text.clone();
            self.write(what, &text, cx);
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
        self.compared.retain(|key| levels::loadout(library, key).is_some());
        if self.key().is_some_and(|key| levels::loadout(&self.store.library, &key).is_none()) || self.fit.is_none() {
            self.variant = None;
        }
        if self.place.is_some() && self.open_place().is_none() {
            self.place = None;
        }
        let picked = self.picked.filter(|picked| self.document().is_some_and(|open| model::item_at(&open.fit, *picked).is_some()));
        self.picked = picked;
        self.list_fits(cx);
        self.calculate(cx);
        self.calculate_place(cx);
        cx.notify();
    }

    /// Prepares here, calculates in the background. A newer calculation replaces one that is still running.
    fn calculate(&mut self, cx: &mut Context<Self>) {
        self.calculation = match self.key() {
            Some(key) => {
                let request = stats::request_of(&self.store.library, &key);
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
                    self.tell(tf!("Another program changed {} too; your version was kept as a copy", "别的程序也改了 {}，你的版本另存了一份", copies.join(t(", ", "、"))), true, cx);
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
                let typing = this.written.iter().any(|own| own.typed(cx) != own.shown.trim());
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
            // Agents see by this file that the program is there.
            let _ = std::fs::remove_file(crate::copilot::state_file(self.store.path()));
            return true;
        }
        let result = self.store.save().run();
        let done = result.is_ok();
        self.after_save(result, cx);
        self.close_anyway = !done;
        if done {
            let _ = std::fs::remove_file(crate::copilot::state_file(self.store.path()));
        }
        done
    }

    pub fn undo(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.take_names(cx);
        self.take_note(cx);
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
            .child(h_flex().gap(px(2.)).child(mode("mode-workbench", t("Workbench", "工作台"), Mode::Workbench, cx))
                .child(mode("mode-copilot", if self.pilot.new { t("Co-pilot ●", "协作 ●") } else { t("Co-pilot", "协作") }, Mode::Copilot, cx))
                .child(mode("mode-show", if self.page_new { t("Show ●", "展示 ●") } else { t("Show", "展示") }, Mode::Show, cx)))
            .child(div().text_color(colors::dim()).text_size(px(11.)).whitespace_nowrap().overflow_hidden().child(facts))
            .child(div().flex_1())
            .when(self.mode == Mode::Workbench, |view| view
                .child(h_flex().gap(px(2.)).child(how("how-smart", t("Smart", "智能"), How::Smart, cx)).child(how("how-replace", t("Replace", "替换"), How::Replace, cx)).child(how("how-add", t("Add", "添加"), How::Add, cx)))
                .child(mini("new-fit", t("New fit", "新配置")).on_click(cx.listener(|this, _, window, cx| this.look_for_hull(window, cx))))
                .child(mini("new-fleet", t("New fleet", "新舰队")).on_click(cx.listener(|this, _, window, cx| this.new_fleet(window, cx))))
                .child(self.import_button(cx)))
            .when(self.mode != Mode::Show, |view| view
                .child(mini("undo", t("Undo", "撤销")).when(!self.store.can_undo(), |view| view.opacity(0.5)).on_click(cx.listener(|this, _, window, cx| this.undo(window, cx)))))
            .child(h_flex().gap(px(2.)).children(Lang::ALL.map(|lang| choice_button(lang.code(), lang.title(), lang::now() == lang)
                .on_click(cx.listener(move |this, _, window, cx| { settings::remember_lang(lang); this.speak(lang, window, cx); })))))
            .child(mini("folder", self.store.path().display().to_string()).max_w(px(260.)).overflow_hidden().on_click(cx.listener(|this, _, window, cx| this.change_folder(window, cx))))
    }

    /// Changes the language of the interface. Texts of the library stay as they were written, unless they come in both.
    pub fn speak(&mut self, lang: Lang, window: &mut Window, cx: &mut Context<Self>) {
        self.take_names(cx);
        self.take_note(cx);
        lang::set(lang);
        self.notice = None;
        self.store.name_builtins();
        for (field, text) in [(&self.fit_search, texts::fit_search()), (&self.item_search, texts::item_search()), (&self.note, texts::note()), (&self.say, texts::say())] {
            field.update(cx, |input, cx| input.set_placeholder(text, window, cx));
        }
        self.written.iter().for_each(|own| own.say(window, cx));
        self.show_names(window, cx);
        self.distances.clear();
        self.list_distances(window, cx);
        self.list_market(cx);
        self.redraw(cx);
        // Problems on the page are in words too.
        if self.page.is_some() {
            self.load_page(cx);
        }
    }

    pub fn switch(&mut self, mode: Mode, cx: &mut Context<Self>) {
        self.take_names(cx);
        self.mode = mode;
        if mode == Mode::Show {
            self.page_new = false;
        }
        if mode == Mode::Copilot {
            self.pilot.new = false;
            if self.pilot.open().is_some() {
                self.open_session_fit(cx);
            }
        }
        cx.notify();
    }

    fn footer(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let (text, bad) = match (&self.save_problem, &self.notice) {
            (Some(problem), _) => (tf!("Not saved: {problem}", "没有存上：{problem}"), true),
            (None, Some((text, bad))) => (text.clone(), *bad),
            (None, None) => {
                let unreadable = self.store.unreadable();
                if unreadable.is_empty() { (if self.mode == Mode::Workbench { t("Click to preview, double-click to fit, right-click for more", "单击看效果，双击装上；右键有更多") } else { "" }.to_owned(), false) } else { (tf!("Cannot be read and left as they are: {}", "读不了，原样留着：{}", unreadable.join(t(", ", "、"))), true) }
            }
        };
        h_flex().w_full().h(px(20.)).flex_none().px(px(8.)).gap(px(8.)).bg(colors::panel()).border_t_1().border_color(colors::line()).text_size(px(11.)).text_color(colors::muted())
            .child(div().flex_1().min_w_0().truncate().when(bad, |view| view.text_color(colors::bad())).child(text))
            .when(self.save_problem.is_some(), |view| view.child(mini("retry", t("Try again", "再试一次")).on_click(cx.listener(|this, _, _, cx| this.save(cx)))))
            .child(if self.store.is_saved() { t("Saved", "已保存") } else { t("Saving", "正在保存") })
    }

    /// The library is open when there is room, unless the user said otherwise.
    fn library_is_open(&self, window: &Window) -> bool {
        self.library_open.unwrap_or(window.viewport_size().width >= px(1280.))
    }
    /// Widths of the second column and the statistics.
    fn sides(&self, window: &Window) -> (f32, f32) {
        let wide = window.viewport_size().width >= px(1800.);
        (if self.mode == Mode::Copilot { 330. } else if wide { 300. } else { 264. }, if wide { 340. } else { 300. })
    }
    /// What is left for the fit.
    fn middle_width(&self, window: &Window) -> f32 {
        let (left, right) = self.sides(window);
        window.viewport_size().width.as_f32() - left - right - if self.library_is_open(window) { LIBRARY } else { 24. }
    }

    /// The workbench and co-pilot: they differ in the second column, and in whose version is in the middle.
    fn workbench(&self, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let library = self.library_column(self.library_is_open(window), cx);
        if let Some(place) = self.open_place() {
            return h_flex().flex_1().min_h_0().w_full().items_start().child(library).child(self.place_view(place, cx)).into_any_element();
        }
        let (left, right) = self.sides(window);
        let column = |width: f32| div().w(px(width)).h_full().flex_none().bg(colors::panel()).border_color(colors::line());
        let copilot = self.mode == Mode::Copilot;
        let draft = self.pilot.open().filter(|_| copilot).cloned();
        let middle = match &draft { Some(session) => self.draft_view(session, window, cx), None => self.fit_view(window, cx).into_any_element() };
        let middle = if self.dock_open {
            v_resizable("middle").child(resizable_panel().child(middle))
                .child(resizable_panel().size(px(290.)).size_range(px(110.)..px(900.)).child(self.dock_view(window, cx))).into_any_element()
        } else {
            v_flex().size_full().child(div().flex_1().min_h_0().child(middle)).child(self.dock_view(window, cx)).into_any_element()
        };
        h_flex().flex_1().min_h_0().w_full().items_start().child(library)
            .child(column(left).border_r_1().child(if copilot { self.agent_column(cx) } else { self.left_view(cx).into_any_element() }))
            .child(div().flex_1().min_w_0().h_full().child(middle))
            .child(column(right).border_l_1().child(self.stats_view(cx))).into_any_element()
    }

    fn left_view(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let side = |id: &'static str, label: String, side: Side, cx: &mut Context<Self>| tab(id, label, self.side == side)
            .on_click(cx.listener(move |this, _, _, cx| { this.side = side; cx.notify(); }));
        v_flex().size_full()
            .child(h_flex().w_full().flex_none().border_b_1().border_color(colors::line())
                .child(side("side-market", t("Market", "市场").to_owned(), Side::Market, cx))
                .child(side("side-records", t("Profiles", "档案").to_owned(), Side::Records, cx))
                .child(side("side-about", t("Notes", "说明").to_owned(), Side::About, cx)))
            .child(div().flex_1().min_h_0().w_full().child(match self.side {
                Side::Market => self.market_view(cx).into_any_element(),
                Side::Records => self.records_view(cx).into_any_element(),
                Side::About => self.about_view(cx),
            }))
    }
}

impl Render for Main {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let body = match self.mode {
            Mode::Workbench | Mode::Copilot => self.workbench(window, cx),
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
