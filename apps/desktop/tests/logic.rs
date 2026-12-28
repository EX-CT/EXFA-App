use exfa_desktop::{catalog, catalog::Kind, fleet, model, stats, store::Store};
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
    assert_eq!(catalog::search("Rifter", catalog::SHIPS, 5)[0], RIFTER);
    assert_eq!(catalog::search(&catalog::name(RIFTER), catalog::SHIPS, 5)[0], RIFTER);
    assert_eq!(catalog::name(1 << 40), format!("未知物品 {}", 1u64 << 40));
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
    let sections = stats::sections(&result);
    assert!(sections.iter().flat_map(|section| &section.rows).all(|(_, value)| !value.is_empty()));
    // the fourth and fifth gun do not fit on a Rifter
    store.edit_fit(&id, |document| for _ in 0..2 { model::add_item(&mut document.fit, AUTOCANNON); });
    let result = stats::run(&stats::request(&store.library, &id).unwrap()).unwrap();
    assert!(stats::problems(&result).iter().any(|problem| problem.starts_with("槽位不够")));
}

#[test]
fn numbers_read_well() {
    assert_eq!(stats::text(1234567.8, 1), "1,234,568");
    assert_eq!(stats::text(-12345.0, 0), "-12,345");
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
    for name in ["别处改的", "这里改的（我的改动）", "对手"] {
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
