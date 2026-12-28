//! Drives the real window without a screen.
use exfa_desktop::{copilot, model, show, ui::{copilot::Done, Main, Mode, Shell}};
use exfa_format::GroupSide;
use gpui_kit::test::TestWindowExt;
use gpui_kit::{base::Root, point, px, size, ScrollDelta, AppContext, Context, Entity, TestAppContext, Window, WindowHandle};
use std::{fs, path::PathBuf, time::Duration};

const RIFTER_TEXT: &str = "[Rifter, 测试裂谷]\nDamage Control II\n\n1MN Afterburner II\n\n200mm AutoCannon II, EMP S\n200mm AutoCannon II, EMP S\n";
const VEXOR_TEXT: &str = "[Vexor, 对手狂暴]\nDamage Control II\n\n\n\n\nHammerhead II x5\n";

struct App<'a> {
    window: WindowHandle<Root>,
    main: Entity<Main>,
    cx: &'a mut TestAppContext,
    folder: PathBuf,
}

impl<'a> App<'a> {
    fn start(name: &str, cx: &'a mut TestAppContext) -> Self {
        let folder = std::env::temp_dir().join(format!("exfa-window-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&folder);
        cx.executor().allow_parking();
        cx.update(gpui_kit::init);
        let mut shell = None;
        let path = folder.clone();
        let window = cx.open_window(size(px(1600.), px(950.)), |window, cx| {
            let view = cx.new(|cx| Shell::new(Some(path), window, cx));
            shell = Some(view.clone());
            Root::new(view, window, cx)
        });
        let main = shell.unwrap().read_with(cx, |shell, _| shell.main().unwrap().clone());
        let mut app = Self { window, main, cx, folder };
        app.settle();
        app
    }

    /// Lets calculations and the delayed save finish.
    fn settle(&mut self) {
        self.cx.run_until_parked();
        self.cx.executor().advance_clock(Duration::from_secs(1));
        self.cx.run_until_parked();
    }

    fn act(&mut self, act: impl FnOnce(&mut Window, &mut gpui_kit::App)) {
        self.cx.update_window(self.window.into(), |_, window, cx| {
            window.render_frame(cx);
            act(window, cx);
        }).unwrap();
        self.settle();
    }

    fn with<R>(&mut self, act: impl FnOnce(&mut Main, &mut Window, &mut Context<Main>) -> R) -> R {
        let main = self.main.clone();
        let result = self.cx.update_window(self.window.into(), |_, window, cx| main.update(cx, |main, cx| act(main, window, cx))).unwrap();
        self.settle();
        result
    }

    fn dps(&mut self) -> f64 {
        self.main.read_with(self.cx, |main, _| exfa_desktop::stats::number(main.fit_result.as_ref().unwrap().as_ref().unwrap(), "/offense/total/dps/total"))
    }
}
impl Drop for App<'_> {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.folder);
    }
}

#[gpui_kit::test]
fn a_new_fit_by_hand(cx: &mut TestAppContext) {
    let mut app = App::start("new", cx);
    app.act(|window, cx| window.click("new-fit", cx));
    app.act(|window, cx| window.input("Rifter", cx));
    app.act(|window, cx| window.press("enter", cx));
    app.main.read_with(app.cx, |main, _| {
        assert_eq!(main.store.library.fits[main.fit.as_ref().unwrap()].fit.ship.type_id, 587);
    });
    app.with(|main, window, cx| { main.pick(2889, window, cx); main.pick(21898, window, cx); });
    let one = app.dps();
    assert!(one > 0.0);
    app.act(|window, cx| window.click(("again", 0usize), cx));
    assert!((app.dps() - 2.0 * one).abs() < 0.1, "{one} {}", app.dps());
    app.act(|window, cx| window.click("undo", cx));
    assert!((app.dps() - one).abs() < 0.1);
    app.act(|window, cx| window.click(("module-remove", 0usize), cx));
    assert_eq!(app.dps(), 0.0);
    app.main.read_with(app.cx, |main, _| assert!(main.store.is_saved()));
    assert_eq!(exfa_format::open_directory(&app.folder).unwrap().library.fits.len(), 1);
}

#[gpui_kit::test]
fn import_rename_delete_and_undo(cx: &mut TestAppContext) {
    let mut app = App::start("import", cx);
    app.with(|main, window, cx| main.import(vec![RIFTER_TEXT.to_owned()], window, cx));
    assert!(app.dps() > 20.0);
    app.act(|window, cx| window.click("delete", cx));
    app.main.read_with(app.cx, |main, _| assert!(main.store.library.fits.is_empty() && main.fit.is_none()));
    app.act(|window, cx| window.click("undo", cx));
    app.main.read_with(app.cx, |main, _| assert_eq!(main.store.library.fits.len(), 1));
    app.with(|main, window, cx| main.import(vec!["不是配置".to_owned()], window, cx));
    app.main.read_with(app.cx, |main, _| assert!(main.notice().unwrap().starts_with("Not imported")));
}

#[gpui_kit::test]
fn a_fleet_against_an_opponent(cx: &mut TestAppContext) {
    let mut app = App::start("fleet", cx);
    app.with(|main, window, cx| main.import(vec![RIFTER_TEXT.to_owned(), VEXOR_TEXT.to_owned()], window, cx));
    app.act(|window, cx| window.click("new-fleet", cx));
    // the list begins with two titles
    let order: Vec<u64> = app.main.read_with(app.cx, |main, _| {
        let mut fits: Vec<_> = main.store.library.fits.values().map(|fit| (fit.name.clone(), fit.fit.ship.type_id)).collect();
        fits.sort();
        [0, 0].into_iter().chain(fits.into_iter().map(|(_, ship)| ship)).collect()
    });
    let rifter = order.iter().position(|ship| *ship == 587).unwrap();
    app.act(|window, cx| window.click(("join-friendly", rifter), cx));
    app.act(|window, cx| window.click(("join-hostile", 5 - rifter), cx));
    app.act(|window, cx| window.within(("ship-count", 0usize)).click("more", cx));
    app.act(|window, cx| window.click("attack-each-other", cx));
    app.main.read_with(app.cx, |main, _| {
        let result = main.fleet_result.as_ref().unwrap().as_ref().unwrap();
        assert_eq!((result.summary.sides[0].side, result.summary.sides[0].ships, result.summary.engagements.len()), (GroupSide::Friendly, 2, 2));
        assert!(result.summary.engagements.iter().all(|fight| fight.dps > 0.0));
    });
    app.act(|window, cx| window.click(("relation-remove", 1usize), cx));
    app.main.read_with(app.cx, |main, _| assert_eq!(main.fleet_result.as_ref().unwrap().as_ref().unwrap().summary.engagements.len(), 1));
}

#[gpui_kit::test]
fn changes_of_another_program_appear(cx: &mut TestAppContext) {
    let mut app = App::start("other", cx);
    app.with(|main, window, cx| main.import(vec![RIFTER_TEXT.to_owned()], window, cx));
    let mut other = exfa_desktop::store::Store::open(&app.folder).unwrap();
    other.put_fit(model::new_fit(626, "别处新建"));
    let id = other.library.fits.values().find(|fit| fit.fit.ship.type_id == 587).unwrap().id.clone();
    other.edit_fit(&id, |document| document.name = "别处改名".to_owned());
    let saved = other.save().run().unwrap();
    other.saved(saved);
    app.with(|main, _, cx| main.save(cx));
    app.main.read_with(app.cx, |main, _| assert_eq!((main.store.library.fits.len(), main.store.library.fits[&id].name.as_str()), (2, "别处改名")));
    // leaving the open fit must not write its old name back
    let next = app.main.read_with(app.cx, |main, _| main.store.library.fits.keys().find(|own| **own != id).unwrap().clone());
    app.with(|main, window, cx| main.open_fit(next, window, cx));
    app.main.read_with(app.cx, |main, _| assert_eq!(main.store.library.fits[&id].name, "别处改名"));
}

#[gpui_kit::test]
fn another_version_is_compared_and_applied(cx: &mut TestAppContext) {
    let mut app = App::start("compare", cx);
    app.with(|main, window, cx| main.import(vec![RIFTER_TEXT.to_owned()], window, cx));
    let gun = app.main.read_with(app.cx, |main, _| {
        let fit = &main.store.library.fits[main.fit.as_ref().unwrap()].fit;
        fit.modules.iter().position(|module| module.type_id == 2889).unwrap()
    });
    let before = app.dps();
    app.act(|window, cx| window.click(("versions", gun), cx));
    let count = app.main.read_with(app.cx, |main, _| {
        assert!(main.scenarios.iter().all(|scenario| scenario.stats.as_ref().unwrap().is_ok()));
        main.scenarios.len()
    });
    assert!(count > 3, "{count}");
    app.act(|window, cx| window.click(("apply", 0usize), cx));
    assert!((app.dps() - before).abs() > 0.1);
    app.act(|window, cx| window.click("undo", cx));
    assert!((app.dps() - before).abs() < 0.1);
}

#[gpui_kit::test]
fn an_agent_puts_a_page_on_the_screen(cx: &mut TestAppContext) {
    let mut app = App::start("show", cx);
    app.main.read_with(app.cx, |main, _| assert_eq!(main.mode, Mode::Workbench));
    let page = serde_json::json!({"format": "exfa/show@1", "id": "one", "title": "两艘船", "text": "先看 **裂谷**。",
        "fits": {"a": {"eft": RIFTER_TEXT}, "b": {"eft": VEXOR_TEXT}},
        "blocks": [{"type": "fit", "fit": "a", "text": "快"}, {"type": "compare", "fits": ["a", "b"], "best": "b"}, {"type": "graph", "graph": "speed", "fits": ["a", "b"]},
            {"type": "fleet", "ships": [{"id": "x", "fit": "a", "count": 3}, {"id": "y", "fit": "b", "side": "hostile"}], "relations": [{"kind": "attack", "source": "x", "targets": ["y"]}]}]});
    fs::create_dir_all(show::file(&app.folder).parent().unwrap()).unwrap();
    fs::write(show::file(&app.folder), page.to_string()).unwrap();
    app.settle();
    app.with(|main, _, cx| main.switch(Mode::Show, cx));
    app.act(|_, _| {});
    app.main.read_with(app.cx, |main, _| {
        let results = main.page.as_ref().unwrap().results.as_ref().unwrap();
        assert!(results.fits.values().all(Result::is_ok) && results.fleets.values().all(Result::is_ok));
        // looking at a page does not fill the library
        assert!(main.store.library.fits.is_empty());
    });
    let answer = fs::read_to_string(app.folder.join(".exfa/shown.json")).unwrap();
    let answer: serde_json::Value = serde_json::from_str(&answer).unwrap();
    assert_eq!((answer["id"].as_str(), answer["problems"].as_array().map(Vec::len)), (Some("one"), Some(0)), "{answer}");
    // the page is longer than the window and scrolls
    app.act(|window, cx| {
        let top = |window: &Window| window.find(("open-shown", 0usize)).bounds().origin.y;
        let before = top(window);
        let wheel = |by: f32| ScrollDelta::Pixels(point(px(0.), px(by)));
        window.scroll(("open-shown", 0usize), wheel(-120.), cx);
        window.render_frame(cx);
        assert!(top(window) < before - px(60.), "{before:?} {:?}", top(window));
        window.scroll(("open-shown", 0usize), wheel(120.), cx);
    });
    app.act(|window, cx| window.click(("open-shown", 0usize), cx));
    app.main.read_with(app.cx, |main, _| assert_eq!((main.mode, main.store.library.fits.len()), (Mode::Workbench, 1)));
    assert!(app.dps() > 20.0);
}

#[gpui_kit::test]
fn history_compares_and_goes_back(cx: &mut TestAppContext) {
    let mut app = App::start("history", cx);
    app.with(|main, window, cx| main.import(vec![RIFTER_TEXT.to_owned()], window, cx));
    let before = app.dps();
    app.act(|window, cx| window.click(("module-remove", 0usize), cx));
    assert!(app.dps() < before);
    app.act(|window, cx| window.click("dock-history", cx));
    app.main.read_with(app.cx, |main, _| assert_eq!(main.versions.iter().filter(|version| version.stats.as_ref().unwrap().is_ok()).count(), 2));
    app.act(|window, cx| window.click(("tick", 0usize), cx));
    app.act(|window, cx| window.click(("tick", 1usize), cx));
    app.act(|window, cx| window.click(("go-back", 0usize), cx));
    assert!((app.dps() - before).abs() < 0.1);
    app.main.read_with(app.cx, |main, _| assert_eq!(main.versions.len(), 3));
}

#[gpui_kit::test]
fn a_series_has_a_page(cx: &mut TestAppContext) {
    let mut app = App::start("series", cx);
    app.with(|main, window, cx| main.import(vec![RIFTER_TEXT.to_owned()], window, cx));
    let id = app.main.read_with(app.cx, |main, _| main.fit.clone().unwrap());
    app.with(|main, _, cx| { main.store.new_version(&id).unwrap(); main.switch(Mode::Workbench, cx); main.save(cx); });
    app.act(|window, cx| window.click("new-series", cx));
    app.act(|window, cx| window.input("Bait", cx));
    app.act(|window, cx| window.press("enter", cx));
    let named = |app: &mut App, name: &str| app.main.read_with(app.cx, |main, _| main.store.library.series.values().find(|own| own.name == name).map(|own| own.id.clone()));
    assert!(named(&mut app, "New seriesBait").or(named(&mut app, "Bait")).is_some());
    let (own, second) = app.main.read_with(app.cx, |main, _| {
        let own = main.store.library.series.values().find(|own| own.members.len() == 2).unwrap();
        (own.id.clone(), own.members[1].fit_id.clone())
    });
    app.with(|main, window, cx| main.open_series(own.clone(), window, cx));
    // a note is written in its place
    app.act(|window, cx| window.click(("member-note", 1usize), cx));
    app.act(|window, cx| window.input("more tank", cx));
    app.act(|window, cx| window.press("enter", cx));
    app.main.read_with(app.cx, |main, _| assert_eq!(main.store.library.series[&own].members[1].note.as_deref(), Some("more tank")));
    // a member opens in the workbench
    app.act(|window, cx| window.click(("member", 1usize), cx));
    app.main.read_with(app.cx, |main, _| assert_eq!((&main.fit, &main.series), (&Some(second.clone()), &None)));
    app.with(|main, window, cx| main.open_series(own.clone(), window, cx));
    app.act(|window, cx| window.click("series-delete", cx));
    app.main.read_with(app.cx, |main, _| assert_eq!((main.store.library.series.len(), main.store.library.fits.len()), (1, 2)));
}

#[gpui_kit::test]
fn an_agent_changes_a_fit_and_the_user_decides(cx: &mut TestAppContext) {
    let mut app = App::start("copilot", cx);
    app.with(|main, window, cx| main.import(vec![RIFTER_TEXT.to_owned()], window, cx));
    let id = app.main.read_with(app.cx, |main, _| main.fit.clone().unwrap());
    let before = app.dps();
    let folder = app.folder.clone();
    let write = |call: &str, session: &str, ask: bool| {
        let text = serde_json::json!({ "format": "exfa/copilot@1", "id": call, "session": session, "fit": id, "goal": "More damage",
            "options": [{ "key": "A", "name": "One more gun" }, { "key": "B", "name": "No tank" }],
            "steps": [{ "option": "A", "text": "A third gun", "changes": [{ "op": "add", "item": 2889, "charge": 21898 }] },
                { "option": "B", "text": "Without the damage control", "changes": [{ "op": "remove", "item": 2048 }] }],
            "ask": if ask { serde_json::json!({ "text": "Which one?", "best": "A" }) } else { serde_json::Value::Null } });
        copilot::write(&copilot::file(&folder), &text.to_string()).unwrap();
    };
    write("1", "s", true);
    app.with(|main, _, cx| main.switch(Mode::Copilot, cx));
    app.act(|_, _| {}); // the first step is drawn while it is played
    for _ in 0..5 { app.settle(); }
    app.act(|_, _| {});
    let state = |app: &App| serde_json::from_str::<serde_json::Value>(&fs::read_to_string(copilot::state_file(&app.folder)).unwrap()).unwrap();
    app.settle();
    let now = state(&app);
    assert_eq!((now["copilot"]["call"].as_str(), now["copilot"]["playing"].as_bool(), now["copilot"]["showing"].as_str(), now["mode"].as_str()), (Some("1"), Some(false), Some("A"), Some("copilot")), "{now}");
    assert!(now["copilot"]["options"][0]["numbers"]["dps"].as_f64().unwrap() > before && now["fit"]["eft"].as_str().unwrap().contains("[Rifter"), "{now}");
    // nothing is changed until the user says so
    assert!((app.dps() - before).abs() < 0.1);
    app.act(|window, cx| window.click(("version-tab", 2usize), cx));
    app.main.read_with(app.cx, |main, _| assert_eq!(main.pilot.showing, "B"));
    app.act(|window, cx| window.click(("version-card", 1usize), cx));
    app.act(|window, cx| window.click("keep", cx));
    assert!(app.dps() > before + 1.0);
    app.main.read_with(app.cx, |main, _| {
        assert_eq!(main.pilot.done, Some(Done::Kept("A".to_owned())));
        assert_eq!(main.store.library.fits[&id].history.last().unwrap().by.as_deref(), Some("Claude"));
    });
    assert_eq!(state(&app)["copilot"]["done"]["option"], "A");
    assert!(!copilot::file(&app.folder).exists());
    // the next time everything goes into the series
    write("2", "t", false);
    for _ in 0..6 { app.settle(); }
    app.act(|window, cx| window.click("save-versions", cx));
    app.main.read_with(app.cx, |main, _| {
        let own = main.store.library.series.values().next().unwrap();
        assert_eq!((own.members.len(), main.store.library.fits.len(), own.members[2].from.as_deref()), (3, 3, Some(id.as_str())));
    });
    app.act(|window, cx| window.click("undo", cx));
    app.main.read_with(app.cx, |main, _| assert_eq!((main.store.library.series.len(), main.store.library.fits.len()), (0, 1)));
}
