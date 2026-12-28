use exfa_desktop::{alternatives, catalog::{self, Kind, MarketRow}, compare::{self, Graph, Question}, copilot, diff::{self, Change}, fleet, levels::{self, Key, Text}, model::{self, How, List, Picked}, show::{self, Block}, stats, store::Store, versions::{self, Place}};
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
    let text = model::eft_text(&store.library, &Key::main(&id)).unwrap();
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
    fleet::add_actor(&mut group, &store.library, &Key::main(&friend_id), GroupSide::Friendly);
    fleet::add_actor(&mut group, &store.library, &Key::main(&foe_id), GroupSide::Hostile);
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
    store.take_over(&Key::main(&id), better.clone(), Some("Claude"), "With a drone");
    let list = versions::list(&store.library.fits[&id]);
    assert_eq!(list.iter().map(|version| (version.by.as_deref(), version.note.as_deref())).collect::<Vec<_>>(), [(None, None), (None, None), (Some("Claude"), Some("With a drone"))]);
    assert_eq!((&list[0].fit, &list[2].fit, &list[1].changes[..]), (&first, &better, &[Change::Removed { item: AUTOCANNON, count: 2 }][..]));
    for request in versions::requests(&store.library, &store.library.fits[&id], &list) {
        stats::run(&request.unwrap()).unwrap();
    }
    store.go_back(&Key::main(&id), 0);
    assert_eq!((&store.library.fits[&id].fit, store.library.fits[&id].history.len()), (&first, 3));
    save(&mut store);
    assert_eq!(folder.open().library.fits[&id].history, store.library.fits[&id].history);
    assert!(store.undo() && store.library.fits[&id].fit == better);
}

#[test]
fn main_and_variants_are_edited_apart() {
    let folder = Folder::new("variants");
    let mut store = folder.open();
    let document = rifter("Kite");
    let id = document.id.clone();
    store.put_fit(document);
    let main = Key::main(&id);
    let variant = store.new_variant(&main).unwrap();
    store.edit(&variant, |open| { model::remove_modules(&mut open.fit, 0); open.refs.character_id = "all4".to_owned(); });
    let fit = &store.library.fits[&id];
    // the fit is the variant's own, skills are the same for the whole fit, and each has its history
    assert_eq!((fit.fit.modules.len(), fit.variants[0].fit.modules.len()), (5, 4));
    assert_eq!((fit.refs.character_id.as_str(), fit.history.len(), fit.variants[0].history.len()), ("all4", 0, 1));
    let dps = |store: &Store, key: &Key| stats::number(&stats::run(&stats::request_of(&store.library, key).unwrap()).unwrap(), "/offense/total/dps/total");
    assert!(dps(&store, &variant) < dps(&store, &main));
    // versions belong to one of them
    assert_eq!(store.release(&variant).as_deref(), Some("V1"));
    store.edit(&variant, |open| model::remove_modules(&mut open.fit, 0));
    assert_eq!(store.release(&variant).as_deref(), Some("V2"));
    let first = store.library.fits[&id].variants[0].versions[0].id.clone();
    store.go_back_to(&variant, &first);
    let fit = &store.library.fits[&id];
    assert_eq!((fit.versions.len(), fit.variants[0].versions.len(), fit.variants[0].fit.modules.len()), (0, 2, 4));
    // names and notes, in the language they are read in
    store.edit_fit(&id, |document| {
        levels::set_part_text(document, variant.variant.as_deref(), Text::Name, "Budget");
        levels::set_part_text(document, None, Text::Notes, "The one to fly");
        document.i18n = Some([("en".to_owned(), [("name".to_owned(), "Kiter".into())].into())].into());
        levels::set_fit_text(document, Text::Name, "Kiting Rifter");
    });
    let fit = &store.library.fits[&id];
    assert_eq!((fit.name.as_str(), levels::fit_name(fit), levels::part_name(fit, None)), ("Kite", "Kiting Rifter", "Main"));
    assert_eq!(levels::title(&store.library, &variant).as_deref(), Some("Kiting Rifter · Budget"));
    // a copy of a variant is a fit of its own; deleting can be undone
    let copy = store.copy_fit(&variant).unwrap();
    assert_eq!((store.library.fits[&copy].variants.len(), store.library.fits[&copy].fit.modules.len()), (0, 4));
    store.remove_variant(&variant);
    assert!(store.library.fits[&id].variants.is_empty() && levels::loadout(&store.library, &variant).is_none());
    assert!(store.undo() && store.library.fits[&id].variants.len() == 1);
    save(&mut store);
    assert_eq!(folder.open().library.fits, store.library.fits);
}

#[test]
fn kept_versions_are_part_of_the_history() {
    let at = |minute: u32| format!("2026-12-28T10:{minute:02}:00.000Z");
    let mut document = rifter("x");
    let full = document.fit.clone();
    let less = |count: usize| { let mut fit = full.clone(); (0..count).for_each(|_| model::remove_modules(&mut fit, 0)); fit };
    document.created = Some(at(0));
    document.history = vec![exfa_format::HistoryEntry { at: at(20), fit: full.clone(), ..Default::default() }, exfa_format::HistoryEntry { at: at(40), fit: less(1), ..Default::default() }];
    document.fit = less(3);
    let kept = |name: &str, minute: u32, fit: &exfa_format::Fit| exfa_format::Version { id: name.to_owned(), name: name.to_owned(), at: at(minute), fit: fit.clone(), ..Default::default() };
    // V2 was one of the quick steps the history leaves out
    document.versions = vec![kept("V1", 10, &full), kept("V2", 45, &less(2)), kept("V3", 50, &less(3))];
    let list = versions::list(&document);
    let shown: Vec<_> = list.iter().map(|version| (version.place.clone(), version.kept.as_ref().map(|kept| kept.name.as_str()), version.changes.len())).collect();
    assert_eq!(shown, [(Place::History(0), Some("V1"), 0), (Place::History(1), None, 1), (Place::Kept, Some("V2"), 1), (Place::Now, Some("V3"), 1)]);
}

#[test]
fn alternatives_switch_in_place() {
    let folder = Folder::new("alternatives");
    let mut store = folder.open();
    let document = rifter("x");
    let id = document.id.clone();
    store.put_fit(document);
    let key = Key::main(&id);
    let guns = Picked { list: List::Module, index: 0 };
    let other = catalog::variations(AUTOCANNON).into_iter().find(|id| *id != AUTOCANNON && !catalog::charges(*id).is_empty()).unwrap();
    let store_now = |store: &Store| store.library.fits[&id].clone();
    assert!(alternatives::could_be(&store_now(&store).fit, guns, other) && !alternatives::could_be(&store_now(&store).fit, guns, WEB));
    store.edit(&key, |open| alternatives::add(open, guns, other));
    // a damage control instead of an active module is on, not active
    let place = store_now(&store).fit.modules.iter().position(|module| module.type_id == DAMAGE_CONTROL).unwrap();
    store.edit(&key, |open| alternatives::add(open, Picked { list: List::Module, index: place }, 1541));
    store.edit(&key, |open| open.fit.implants.push(10228));
    store.edit(&key, |open| alternatives::add(open, Picked { list: List::Implant, index: 0 }, 13166));
    let now = store_now(&store);
    assert_eq!((now.alternatives.len(), now.alternatives[0].options.len(), now.history.len()), (3, 2, 1));
    let gun = alternatives::of(&now, guns).unwrap().id.clone();
    let implant = alternatives::of(&now, Picked { list: List::Implant, index: 0 }).unwrap().id.clone();
    assert_eq!((alternatives::current(&now, &gun), alternatives::rows(&now, &gun)[0]), (Some(0), guns));
    store.edit(&key, |open| alternatives::choose(open, &[(gun.clone(), 1), (implant.clone(), 1)].into()));
    let now = store_now(&store);
    // choosing is not changing: the history stays as it is
    assert_eq!((now.fit.modules[0].type_id, now.fit.implants[0], now.history.len()), (other, 13166, 1));
    let scenarios = compare::scenarios(&store.library, &now, Some(guns), None, How::Smart, Question::Alternatives);
    assert_eq!(scenarios.iter().map(|scenario| scenario.item).collect::<Vec<_>>(), [AUTOCANNON]);
    store.edit(&key, |open| *open = exfa_format::remove_option(open, &gun, 1));
    let now = store_now(&store);
    assert_eq!((now.fit.modules[0].type_id, alternatives::of(&now, guns)), (AUTOCANNON, None));
}

#[test]
fn collections_hold_sets_and_sets_hold_fits() {
    let folder = Folder::new("places");
    let mut store = folder.open();
    let (one, two) = (rifter("One"), rifter("Two"));
    let (first, second) = (one.id.clone(), two.id.clone());
    store.put_fit(one);
    store.put_fit(two);
    let collection = store.new_folder(None);
    let set = store.new_folder(Some(&collection));
    assert_eq!((collection.as_str(), set.as_str()), ("New collection", "New collection/New set"));
    store.file_fit(&first, Some(&set));
    store.file_fit(&second, Some(&collection));
    // a new name takes everything along; signs a directory cannot have are kept in the description
    let collection = store.rename_folder(&collection, "Vanguard: small").unwrap();
    let info = levels::place(&store.library, &collection).unwrap();
    assert_eq!(levels::place_name(&info), "Vanguard: small");
    store.describe_folder(&collection, |info| levels::set_place_notes(info, "Ten pilots"));
    let set = store.rename_folder(&format!("{collection}/New set"), "DPS").unwrap();
    assert_eq!(store.library.fits[&first].folder.as_deref(), Some(set.as_str()));
    // a name that is taken, and a set in a set
    let other = store.new_folder(None);
    assert!(store.rename_folder(&other, &collection).is_err() && store.move_folder(&collection, &format!("{other}/Vanguard")).is_err());
    store.move_folder(&set, &format!("{other}/DPS")).unwrap();
    assert_eq!(store.library.fits[&first].folder, Some(format!("{other}/DPS")));
    // deleting takes the fits, dissolving leaves them; undo brings back both
    assert_eq!(store.remove_folder(&other), 1);
    assert!(store.library.fits.len() == 1 && store.undo() && store.library.fits.len() == 2);
    store.dissolve_folder(&collection).unwrap();
    assert_eq!((store.library.fits[&second].folder.clone(), levels::place(&store.library, &collection)), (None, None));
    assert!(store.undo());
    save(&mut store);
    let read = folder.open();
    assert_eq!(levels::place_notes(&levels::place(&read.library, &collection).unwrap()), "Ten pilots");
    // the whole collection in one file, into another library, and undone as one step
    let package = exfa_format::share_package(&store.library, exfa_format::PackageRootKind::Folder, &collection, exfa_format::Characters::None).unwrap();
    let other = Folder::new("places-other");
    let mut other = other.open();
    other.install(&package).unwrap();
    assert_eq!((other.library.fits.len(), levels::place_notes(&levels::place(&other.library, &collection).unwrap())), (1, "Ten pilots"));
    assert!(other.undo() && other.library.fits.is_empty() && other.library.folder_info.is_empty());
}

#[test]
fn both_sides_know_of_a_relation() {
    let folder = Folder::new("relations");
    let mut store = folder.open();
    let (kite, mut brawl) = (rifter("Kite"), rifter("Brawl"));
    levels::relate(&mut brawl, "counters", "fit", &kite.id);
    levels::relate(&mut brawl, "counters", "fit", &kite.id);
    levels::relate(&mut brawl, "related", "fit", "gone");
    let (first, second) = (kite.id.clone(), brawl.id.clone());
    store.put_fit(kite);
    store.put_fit(brawl);
    let seen = |id: &str| levels::relatives(&store.library, id).into_iter().map(|relative| (relative.kind, relative.name, relative.own.is_some())).collect::<Vec<_>>();
    assert_eq!(seen(&second), [("Beats".to_owned(), "Kite".to_owned(), true)]);
    assert_eq!(seen(&first), [("Loses to".to_owned(), "Brawl".to_owned(), false)]);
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
