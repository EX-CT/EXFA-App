//! Drives the real window without a screen.
use exfa_desktop::{model, ui::{Main, Open, Shell}};
use exfa_format::GroupSide;
use gpui_kit::test::TestWindowExt;
use gpui_kit::{base::Root, px, size, AppContext, Context, Entity, TestAppContext, Window, WindowHandle};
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
        let window = cx.open_window(size(px(1280.), px(820.)), |window, cx| {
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
        let Open::Fit(id) = &main.open else { panic!("{:?}", main.open) };
        assert_eq!(main.store.library.fits[id].fit.ship.type_id, 587);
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
    app.main.read_with(app.cx, |main, _| assert!(main.store.library.fits.is_empty() && main.open == Open::Nothing));
    app.act(|window, cx| window.click("undo", cx));
    app.main.read_with(app.cx, |main, _| assert_eq!(main.store.library.fits.len(), 1));
    app.with(|main, window, cx| main.import(vec!["不是配置".to_owned()], window, cx));
    app.main.read_with(app.cx, |main, _| assert!(main.notice().unwrap().starts_with("没有导入")));
}

#[gpui_kit::test]
fn a_fleet_against_an_opponent(cx: &mut TestAppContext) {
    let mut app = App::start("fleet", cx);
    app.with(|main, window, cx| main.import(vec![RIFTER_TEXT.to_owned(), VEXOR_TEXT.to_owned()], window, cx));
    app.act(|window, cx| window.click("new-fleet", cx));
    let order: Vec<u64> = app.main.read_with(app.cx, |main, _| {
        let mut fits: Vec<_> = main.store.library.fits.values().map(|fit| (fit.name.clone(), fit.fit.ship.type_id)).collect();
        fits.sort();
        fits.into_iter().map(|(_, ship)| ship).collect()
    });
    let rifter = order.iter().position(|ship| *ship == 587).unwrap();
    app.act(|window, cx| window.click(("join-friendly", rifter), cx));
    app.act(|window, cx| window.click(("join-hostile", 1 - rifter), cx));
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
    app.with(|main, window, cx| main.show(Open::Nothing, window, cx));
    app.main.read_with(app.cx, |main, _| assert_eq!(main.store.library.fits[&id].name, "别处改名"));
}
