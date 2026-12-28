//! The language is one switch for the whole program, so these tests are a program of their own.
use exfa_desktop::{catalog, compare, diff, lang::{self, Lang}, model, stats, store::Store};

#[test]
fn everything_speaks_both_languages() {
    let path = std::env::temp_dir().join(format!("exfa-desktop-language-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&path);
    let mut store = Store::open(&path).unwrap();
    assert_eq!((lang::now(), catalog::name(587), store.library.characters["all5"].name.as_str()), (Lang::English, "Rifter".to_owned(), "All skills V"));
    let mut document = model::new_fit(587, "x");
    for _ in 0..5 {
        model::add_item(&mut document.fit, 2889);
    }
    let (id, empty) = (document.id.clone(), model::new_fit(587, "").fit);
    let after = document.fit.clone();
    store.put_fit(document);
    let result = stats::run(&stats::request(&store.library, &id).unwrap()).unwrap();
    let words = |store: &Store| (stats::problems(&result), diff::summary(&diff::changes(&empty, &after), 3), compare::metric("ehp").unwrap().label(), store.library.damage_patterns["em"].name.clone(), stats::isk(2_500_000_000.0));
    let chinese = |text: &str| text.chars().any(|c| ('\u{4e00}'..='\u{9fff}').contains(&c));
    let english = words(&store);
    assert!(!english.0.is_empty() && !english.0.iter().chain([&english.1, &english.3, &english.4]).any(|text| chinese(text)) && !chinese(english.2), "{english:?}");
    lang::set(Lang::Chinese);
    store.name_builtins();
    let now = words(&store);
    assert!(now.0.iter().chain([&now.1, &now.3, &now.4]).all(|text| chinese(text)) && chinese(now.2) && chinese(&catalog::name(587)), "{now:?}");
    // names are found in both languages, whichever is on
    assert_eq!((catalog::search("Rifter", &[], 1), catalog::search(&catalog::name(587), &[], 1)), (vec![587], vec![587]));
    let _ = std::fs::remove_dir_all(&path);
}
