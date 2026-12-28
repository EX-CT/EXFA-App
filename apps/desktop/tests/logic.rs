use exfa_desktop::{catalog::{self, Kind, MarketRow}, compare::{self, Graph, Question}, copilot, diff::{self, Change}, fleet, model::{self, How, List, Picked}, series, show::{self, Block}, stats, store::Store, versions};
use exfa_format::{Characters, GroupRelationKind, GroupSide, ModState, PackageRootKind, Presence, Slot};
use std::{fs, path::PathBuf};

const RIFTER: u64 = 587;
const VEXOR: u64 = 626;
const AUTOCANNON: u64 = 2889;
const EMP_S: u64 = 21898;
const DAMAGE_CONTROL: u64 = 2048;
const HAMMERHEAD: u64 = 2185;
const WEB: u64 = 527;

struct Folder(PathBuf);
impl Folder {
    fn new(name: &str) -> Self {
        let path = std::env::temp_dir().join(format!("exfa-desktop-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&path);
        Self(path)
    }
    fn open(&self) -> Store {
        Store::open(&self.0).unwrap()
    }
}
impl Drop for Folder {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn save(store: &mut Store) -> Vec<String> {
    let result = store.save().run().unwrap();
    store.saved(result)
}

fn rifter(name: &str) -> exfa_format::FitDocument {
    let mut document = model::new_fit(RIFTER, name);
    for item in [AUTOCANNON, AUTOCANNON, AUTOCANNON, EMP_S, DAMAGE_CONTROL, WEB] {
        assert!(model::add_item(&mut document.fit, item));
    }
    document
}

fn vexor() -> exfa_format::FitDocument {
    let mut document = model::new_fit(VEXOR, "对手");
    for _ in 0..5 {
        model::add_item(&mut document.fit, HAMMERHEAD);
    }
    document
}

#[test]
fn items_know_their_place() {
    assert_eq!(catalog::kind(RIFTER), Kind::Ship);
    assert_eq!(catalog::kind(HAMMERHEAD), Kind::Drone);
    assert_eq!((catalog::kind(EMP_S), catalog::kind(AUTOCANNON)), (Kind::Charge, Kind::Module));
    assert_eq!((catalog::slot(AUTOCANNON), catalog::slot(DAMAGE_CONTROL), catalog::slot(WEB)), (Some(Slot::High), Some(Slot::Low), Some(Slot::Mid)));
    assert!(catalog::states(AUTOCANNON).contains(&ModState::Overheated));
    assert!(catalog::charges(AUTOCANNON).contains(&EMP_S));
    assert!(catalog::charges(DAMAGE_CONTROL).is_empty());
    assert_eq!(catalog::search("Rifter", &[Kind::Ship], 5)[0], RIFTER);
    assert_eq!(catalog::search(&catalog::name(RIFTER), &[Kind::Ship], 5)[0], RIFTER);
    assert_eq!(catalog::name(1 << 40), format!("Unknown item {}", 1u64 << 40));
}

#[test]
fn a_fit_has_numbers() {
    let folder = Folder::new("numbers");
    let mut store = folder.open();
    let document = rifter("测试");
    assert!(document.fit.modules.iter().filter(|module| module.type_id == AUTOCANNON).all(|module| module.charge_type_id == Presence::Value(EMP_S)));
    let id = document.id.clone();
    store.put_fit(document);
    let result = stats::run(&stats::request(&store.library, &id).unwrap()).unwrap();
    assert!(stats::number(&result, "/offense/total/dps/total") > 50.0);
    assert!(stats::problems(&result).is_empty(), "{:?}", stats::problems(&result));
    // the fourth and fifth gun do not fit on a Rifter
    store.edit_fit(&id, |document| for _ in 0..2 { model::add_item(&mut document.fit, AUTOCANNON); });
    let result = stats::run(&stats::request(&store.library, &id).unwrap()).unwrap();
    // in the user's words, without the engine's names for things
    let problems = stats::problems(&result);
    assert!(problems.iter().any(|problem| problem == "Not enough slots: High 5 used, 3 available"), "{problems:?}");
    assert!(problems.iter().all(|problem| !problem.contains(" > ")), "{problems:?}");
}

#[test]
fn numbers_read_well() {
    assert_eq!(stats::text(1234567.8, 1), "1,234,568");
    assert_eq!(stats::text(-12345.0, 0), "−12,345");
    assert_eq!(stats::text(999.96, 1), "1,000.0");
    assert_eq!((stats::text(12.34, 1), stats::text(-0.0, 1)), ("12.3".to_owned(), "0.0".to_owned()));
}

#[test]
fn a_library_survives_and_keeps_presets_out_of_the_folder() {
    let folder = Folder::new("save");
    let mut store = folder.open();
    let document = rifter("保存我");
    let id = document.id.clone();
    store.put_fit(document);
    assert!(!store.is_saved());
    assert!(save(&mut store).is_empty());
    assert!(store.is_saved());
    let again = folder.open();
    assert_eq!(again.library.fits[&id], store.library.fits[&id]);
    assert_eq!(again.library.characters.len(), 3);
    let index = fs::read_to_string(folder.0.join("library.exfa.json")).unwrap();
    assert!(!index.contains("all5\": {"), "{index}");
}

#[test]
fn undo_goes_back_and_is_saved_too() {
    let folder = Folder::new("undo");
    let mut store = folder.open();
    let document = rifter("一");
    let id = document.id.clone();
    store.put_fit(document);
    store.edit_fit(&id, |document| document.name = "二".to_owned());
    store.edit_fit(&id, |_| {});
    save(&mut store);
    assert!(store.undo());
    assert_eq!(store.library.fits[&id].name, "一");
    save(&mut store);
    assert_eq!(folder.open().library.fits[&id].name, "一");
    store.remove_fit(&id);
    assert!(store.undo() && store.library.fits.contains_key(&id));
    assert!(store.undo() && !store.library.fits.contains_key(&id));
    assert!(!store.undo());
}

#[test]
fn work_done_during_a_save_is_kept() {
    let folder = Folder::new("during");
    let mut store = folder.open();
    let first = rifter("第一");
    let id = first.id.clone();
    store.put_fit(first);
    let running = store.save();
    store.edit_fit(&id, |document| document.name = "改过".to_owned());
    store.put_fit(vexor());
    let saved = running.run().unwrap();
    store.saved(saved);
    assert_eq!((store.library.fits.len(), store.library.fits[&id].name.as_str(), store.is_saved()), (2, "改过", false));
    save(&mut store);
    let again = folder.open();
    assert_eq!((again.library.fits.len(), again.library.fits[&id].name.as_str()), (2, "改过"));
}

#[test]
fn two_programs_share_a_folder_and_nothing_is_lost() {
    let folder = Folder::new("both");
    let mut mine = folder.open();
    let document = rifter("共用");
    let id = document.id.clone();
    mine.put_fit(document);
    save(&mut mine);
    let mut other = folder.open();
    other.edit_fit(&id, |document| document.name = "别处改的".to_owned());
    other.put_fit(vexor());
    save(&mut other);
    mine.edit_fit(&id, |document| document.name = "这里改的".to_owned());
    assert_eq!(save(&mut mine), ["这里改的"]);
    let names: Vec<_> = mine.library.fits.values().map(|fit| fit.name.clone()).collect();
    assert_eq!(mine.library.fits.len(), 3);
    for name in ["别处改的", "这里改的 (my changes)", "对手"] {
        assert!(names.iter().any(|other| other == name), "{names:?}");
    }
    save(&mut mine);
    assert_eq!(folder.open().library.fits.len(), 3);
}

#[test]
fn eft_goes_out_and_in() {
    let folder = Folder::new("eft");
    let mut store = folder.open();
    let document = rifter("往返");
    let id = document.id.clone();
    store.put_fit(document);
    let text = model::eft_text(&store.library, &id).unwrap();
    assert!(text.starts_with("[Rifter, 往返]"), "{text}");
    let back = model::import_text(&text).unwrap().remove(0);
    let items = |document: &exfa_format::FitDocument| {
        let mut items: Vec<_> = document.fit.modules.iter().map(|module| (module.type_id, module.charge_type_id.as_ref().copied())).collect();
        items.sort();
        items
    };
    assert_eq!(items(&back), items(&store.library.fits[&id]));
    assert_eq!((back.name.as_str(), back.fit.ship.type_id), ("往返", RIFTER));
    assert!(model::import_text("今天天气不错").is_err());
}

#[test]
fn a_fleet_fights_an_opponent() {
    let folder = Folder::new("fleet");
    let mut store = folder.open();
    let (friend, foe) = (rifter("我方"), vexor());
    let (friend_id, foe_id) = (friend.id.clone(), foe.id.clone());
    store.put_fit(friend);
    store.put_fit(foe);
    let mut group = exfa_format::new_group(Some("练习"), None);
    fleet::add_actor(&mut group, &store.library, &friend_id, GroupSide::Friendly);
    fleet::add_actor(&mut group, &store.library, &foe_id, GroupSide::Hostile);
    group.actors[0].count = Some(5.0);
    fleet::attack_each_other(&mut group);
    assert_eq!(group.relations.len(), 2);
    let run = |group: &exfa_format::Group| fleet::prepare(&store.library, group).unwrap().run().unwrap();
    let before = run(&group);
    assert!(before.notes.is_empty(), "{:?}", before.notes);
    assert_eq!((before.summary.sides.len(), before.summary.sides[0].ships, before.summary.engagements.len()), (2, 5, 2));
    let (rifter, vexor) = (group.actors[0].id.clone(), group.actors[1].id.clone());
    fleet::add_relation(&mut group, GroupRelationKind::Project, &rifter, vec![vexor.clone()]);
    let after = run(&group);
    assert!(after.notes.is_empty() && after.summary.sides.iter().all(|side| side.complete), "{:?}", after.notes);
    let speed = |result: &fleet::FleetResult| stats::number(&result.ships.iter().find(|(id, _)| *id == vexor).unwrap().1, "/navigation/max_velocity");
    assert!(speed(&after) < speed(&before) * 0.5, "the webs slow the opponent down: {} {}", speed(&before), speed(&after));
    fleet::remove_actor(&mut group, &vexor);
    assert_eq!((group.actors.len(), group.relations.len()), (1, 0));

    // a shared fleet arrives complete, and twice is once
    store.put_group(group.clone());
    let package = exfa_format::share_package(&store.library, PackageRootKind::Group, &group.id, Characters::None).unwrap();
    let other = Folder::new("fleet-other");
    let mut other_store = other.open();
    other_store.install(&package).unwrap();
    assert_eq!((other_store.library.groups.len(), other_store.library.fits.len()), (1, 1));
    other_store.install(&package).unwrap();
    assert_eq!((other_store.library.groups.len(), other_store.library.fits.len()), (1, 1));
    assert!(other_store.undo());
    assert_eq!((other_store.library.groups.len(), other_store.library.fits.len()), (0, 0));
}

#[test]
fn the_market_opens_down_to_an_item() {
    let closed = catalog::market_rows(&Default::default(), &[]);
    assert!(closed.len() > 3 && closed.iter().all(|row| matches!(row, MarketRow::Group { depth: 0, .. })));
    let open = catalog::market_path(AUTOCANNON).into_iter().collect();
    let has = |kinds: &[Kind]| catalog::market_rows(&open, kinds).iter().any(|row| matches!(row, MarketRow::Item { id, .. } if *id == AUTOCANNON));
    assert!(has(&[]) && has(&[Kind::Module]) && !has(&[Kind::Ship]));
    let versions = catalog::variations(AUTOCANNON);
    assert!(versions.contains(&AUTOCANNON) && versions.len() > 3);
}

#[test]
fn an_item_goes_where_it_belongs() {
    let mut fit = model::new_fit(RIFTER, "").fit;
    let gun = |index| Some(Picked { list: List::Module, index });
    for _ in 0..2 {
        model::place(&mut fit, None, AUTOCANNON, How::Smart).unwrap();
    }
    assert_eq!(fit.modules.len(), 2);
    // a charge goes into the chosen gun
    model::place(&mut fit, gun(1), EMP_S, How::Smart).unwrap();
    assert_eq!(fit.modules[1].charge_type_id, Presence::Value(EMP_S));
    // another version of the same thing replaces the chosen one, a different slot does not
    let other = catalog::variations(AUTOCANNON).into_iter().find(|id| *id != AUTOCANNON).unwrap();
    model::place(&mut fit, gun(0), other, How::Replace).unwrap();
    assert_eq!((fit.modules.len(), fit.modules[0].type_id), (2, other));
    model::place(&mut fit, gun(0), DAMAGE_CONTROL, How::Smart).unwrap();
    assert_eq!(fit.modules.len(), 3);
    model::place(&mut fit, gun(0), other, How::Add).unwrap();
    assert_eq!(fit.modules.len(), 4);
}

#[test]
fn versions_and_graphs_have_numbers() {
    let folder = Folder::new("compare");
    let mut store = folder.open();
    let document = model::import_text("[Rifter, x]\n200mm AutoCannon II, EMP S\n").unwrap().remove(0);
    let id = document.id.clone();
    store.put_fit(document);
    let library = &store.library;
    let picked = Some(Picked { list: List::Module, index: 0 });
    for question in [Question::Variations, Question::Charges, Question::Offline, Question::Characters] {
        let scenarios = compare::scenarios(library, &library.fits[&id], picked, None, How::Smart, question);
        assert!(!scenarios.is_empty());
        for request in compare::requests(library, &scenarios) {
            stats::run(&request.unwrap()).unwrap();
        }
    }
    for graph in Graph::ALL {
        let lines = graph.lines(&[stats::request(library, &id)]);
        let line = lines[0].as_ref().unwrap();
        assert!(line.len() > 10 && line.iter().all(|(x, y)| x.is_finite() && y.is_finite()), "{}", graph.title());
    }
}

#[test]
fn a_page_says_what_it_cannot_show() {
    let library = Folder::new("page").open().library;
    let page = show::read(r#"{"format":"exfa/show@1","title":"t","fits":{"a":{"eft":"[Rifter, x]"},"b":{"eft":"???"}},
        "blocks":[{"type":"fit","fit":"a"},{"type":"fit","fit":"nobody"},{"type":"compare","fits":["a"],"metrics":["nothing"]}]}"#, &library).unwrap();
    assert!(page.blocks.iter().any(|block| matches!(block, Block::Fit { .. })));
    let problems = page.problems(&page.calculate());
    assert_eq!(problems.len(), 3, "{problems:?}");
    assert!(show::read("{}", &library).is_err() && show::read(r#"{"format":"exfa/show@9"}"#, &library).is_err());
}

#[test]
fn differences_read_like_a_change_list() {
    let before = rifter("x").fit;
    let mut after = before.clone();
    let other = catalog::variations(DAMAGE_CONTROL).into_iter().find(|id| *id != DAMAGE_CONTROL).unwrap();
    model::place(&mut after, Some(Picked { list: List::Module, index: 3 }), other, How::Replace).unwrap();
    model::remove_modules(&mut after, 0);
    after.modules.last_mut().unwrap().state = Some(ModState::Overheated);
    model::add_item(&mut after, HAMMERHEAD);
    assert_eq!(diff::changes(&before, &after), [Change::Removed { item: AUTOCANNON, count: 1 }, Change::Swap { out: DAMAGE_CONTROL, into: other, count: 1 },
        Change::State { item: WEB, state: ModState::Overheated, count: 1 }, Change::Added { item: HAMMERHEAD, count: 1 }]);
    assert!(diff::changes(&before, &before).is_empty());
    let mut unloaded = before.clone();
    unloaded.modules[0].charge_type_id = Presence::Null;
    assert_eq!(diff::changes(&before, &unloaded), [Change::Charge { out: Some(EMP_S), into: None, count: 1 }]);
}

#[test]
fn a_fit_remembers_its_versions() {
    let folder = Folder::new("history");
    let mut store = folder.open();
    let document = rifter("x");
    let (id, first) = (document.id.clone(), document.fit.clone());
    store.put_fit(document);
    // the user's changes within ten minutes are one version, an agent's change is its own, a new name is none
    store.edit_fit(&id, |document| model::remove_modules(&mut document.fit, 0));
    store.edit_fit(&id, |document| model::remove_modules(&mut document.fit, 0));
    store.edit_fit(&id, |document| document.name = "y".to_owned());
    let mut better = store.library.fits[&id].fit.clone();
    model::add_item(&mut better, HAMMERHEAD);
    store.take_over(&id, better.clone(), Some("Claude"), "With a drone");
    let list = versions::list(&store.library.fits[&id]);
    assert_eq!(list.iter().map(|version| (version.by.as_deref(), version.note.as_deref())).collect::<Vec<_>>(), [(None, None), (None, None), (Some("Claude"), Some("With a drone"))]);
    assert_eq!((&list[0].fit, &list[2].fit, &list[1].changes[..]), (&first, &better, &[Change::Removed { item: AUTOCANNON, count: 2 }][..]));
    for request in versions::requests(&store.library, &store.library.fits[&id], &list) {
        stats::run(&request.unwrap()).unwrap();
    }
    store.go_back(&id, 0);
    assert_eq!((&store.library.fits[&id].fit, store.library.fits[&id].history.len()), (&first, 3));
    save(&mut store);
    assert_eq!(folder.open().library.fits[&id].history, store.library.fits[&id].history);
    assert!(store.undo() && store.library.fits[&id].fit == better);
}

#[test]
fn a_series_keeps_versions_together() {
    let folder = Folder::new("series");
    let mut store = folder.open();
    let document = rifter("Kite");
    let id = document.id.clone();
    store.put_fit(document);
    let second = store.new_version(&id).unwrap();
    let third = store.new_version(&second).unwrap();
    assert_eq!((store.library.series.len(), store.library.fits.len()), (1, 3));
    assert_eq!((store.library.fits[&second].name.as_str(), store.library.fits[&third].name.as_str()), ("Kite 2", "Kite 2 2"));
    let own = store.library.series.keys().next().unwrap().clone();
    let shape = |store: &Store| series::tree(&store.library, &store.library.series[&own]).into_iter().map(|node| (node.fit, node.depth)).collect::<Vec<_>>();
    assert_eq!(shape(&store), [(id.clone(), 0), (second.clone(), 1), (third.clone(), 2)]);
    // deleting the middle one leaves the rest connected, and one undo brings it back into its place
    store.remove_fit(&second);
    assert_eq!(shape(&store), [(id.clone(), 0), (third.clone(), 1)]);
    assert!(store.undo());
    assert_eq!(shape(&store).len(), 3);
    // a circle and a missing fit do not break it
    store.edit_series(&own, |series| { series.members[0].from = Some(third.clone()); series::add(series, "gone", None); });
    assert_eq!(shape(&store).len(), 3);
    // both sides know of a relation
    let mut other = exfa_format::new_series(Some("Brawl"), None);
    series::relate(&mut other, "counters", "series", &own);
    series::relate(&mut other, "counters", "series", &own);
    let other_id = other.id.clone();
    store.put_series(other);
    let seen = |id: &str| series::relatives(&store.library, id).into_iter().map(|relative| (relative.kind, relative.name, relative.own.is_some())).collect::<Vec<_>>();
    assert_eq!(seen(&other_id), [("Beats".to_owned(), "Kite".to_owned(), true)]);
    assert_eq!(seen(&own), [("Loses to".to_owned(), "Brawl".to_owned(), false)]);
    save(&mut store);
    assert_eq!(folder.open().library.series, store.library.series);
}

#[test]
fn an_agent_works_on_drafts() {
    let folder = Folder::new("copilot");
    let mut store = folder.open();
    let document = rifter("x");
    let id = document.id.clone();
    store.put_fit(document);
    let other = catalog::variations(AUTOCANNON).into_iter().find(|id| *id != AUTOCANNON).unwrap();
    let text = serde_json::json!({ "format": "exfa/copilot@1", "id": "1", "session": "s", "fit": id, "goal": "g",
        "options": [{ "key": "A", "name": "Guns" }, { "key": "B", "name": "Both", "from": "A" }],
        "steps": [
            { "option": "A", "text": "guns", "changes": [{ "op": "swap", "out": AUTOCANNON, "into": other }, { "op": "load", "item": other, "charge": EMP_S }] },
            { "option": "B", "text": "web away", "changes": [{ "op": "remove", "item": WEB }, { "op": "remove", "item": HAMMERHEAD }, { "op": "dance" }] },
            { "option": "B", "text": "drone", "changes": [{ "op": "add", "item": HAMMERHEAD, "count": 2 }, { "op": "quantity", "item": HAMMERHEAD, "count": 3, "active": 1 }, { "op": "state", "item": DAMAGE_CONTROL, "state": "offline" }] },
        ] }).to_string();
    let session = copilot::read(&text, &store.library, None).unwrap();
    assert_eq!(session.fit("A", 0).modules[0].type_id, AUTOCANNON);
    assert!(session.fit("A", 1).modules[..3].iter().all(|module| module.type_id == other && module.charge_type_id == Presence::Value(EMP_S)));
    assert_eq!((session.steps[0].touched.len(), session.steps[1].problems.len(), session.steps[1].touched.len()), (3, 2, 1));
    let last = session.fit("B", 3);
    assert_eq!((last.modules.len(), last.modules[0].type_id, last.drones[0].quantity, last.drones[0].active), (4, other, 3, 1));
    assert_eq!(last.modules[3].state, Some(ModState::Offline));
    let results: copilot::Results = session.requests(&store.library).into_iter().map(|request| request.and_then(|request| stats::run(&request))).collect();
    assert!(std::ptr::eq(session.result(&results, "B", 1).unwrap(), &results[1]), "B starts where A ends");
    let answer = session.answer(&results);
    assert!(answer["original"]["numbers"]["dps"].as_f64().unwrap() > 50.0 && answer["options"][1]["numbers"]["ehp"].as_f64() < answer["original"]["numbers"]["ehp"].as_f64(), "{answer}");
    assert_eq!((answer["options"][0]["name"].as_str(), answer["failed"][0]["step"].as_u64(), answer["options"][1]["changes"].as_array().unwrap().len()), (Some("Guns"), Some(2), 4), "{answer}");
    // the library is as it was, and the session stays with the fit it began with
    store.edit_fit(&id, |document| model::remove_modules(&mut document.fit, 0));
    assert_eq!(copilot::read(&text, &store.library, Some(&session)).unwrap().base, session.base);
    assert!(copilot::read(r#"{"format":"exfa/copilot@1","session":"t","fit":"nobody"}"#, &store.library, None).is_err());
    let bare = copilot::read(r#"{"format":"exfa/copilot@1","session":"t","ship":587,"steps":[{"changes":[{"op":"fit","eft":"[Rifter, x]\nDamage Control II"}]}]}"#, &store.library, None).unwrap();
    assert_eq!(bare.fit("", 1).modules.len(), 1);
}
