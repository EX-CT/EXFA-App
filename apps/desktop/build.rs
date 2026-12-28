//! Names the engine does not carry, in English and Chinese: market groups, item groups, attributes with their units.
//! Written as one line per name: kind, id, parent (market groups), English, Chinese.
use serde_json::Value;
use std::{env, fmt::Write, fs, io::Read, path::Path};

fn main() {
    println!("cargo:rerun-if-env-changed=EXFA_DATASET");
    println!("cargo:rerun-if-changed=build.rs");
    let path = env::var("EXFA_DATASET").expect("EXFA_DATASET has to name the dataset file, see README.md");
    println!("cargo:rerun-if-changed={path}");
    let file = fs::File::open(&path).unwrap_or_else(|error| panic!("{path}: {error}"));
    let mut text = String::new();
    if path.ends_with(".gz") { flate2::read::GzDecoder::new(file).read_to_string(&mut text) } else { { file }.read_to_string(&mut text) }.expect("dataset is not text");
    let data: Value = serde_json::from_str(&text).expect("dataset is not JSON");
    let chinese = &data["names_i18n"]["zh"];
    let name = |table: &str, id: &str, own: &Value| {
        let english = own["display"].as_str().or(own["name"].as_str()).unwrap_or_default();
        [english, chinese[table][id].as_str().unwrap_or(english)].map(|text| text.replace(['\t', '\n', '\r'], " ")).join("\t")
    };
    let records = |table: &str| data[table].as_object().cloned().unwrap_or_default();
    let mut out = String::new();
    for (id, group) in records("market_groups") {
        writeln!(out, "m\t{id}\t{}\t{}", group["parent"].as_u64().unwrap_or(0), name("market_groups", &id, &group)).unwrap();
    }
    for (id, group) in records("groups") {
        writeln!(out, "g\t{id}\t\t{}", name("groups", &id, &group)).unwrap();
    }
    for (id, attribute) in records("attributes") {
        if attribute["published"] == true {
            let unit = attribute["unit"].as_u64().map(|unit| unit.to_string()).unwrap_or_default();
            writeln!(out, "a\t{id}\t\t{}", name("attributes", &id, &attribute)).unwrap();
            writeln!(out, "u\t{id}\t\t{}", name("units", &unit, &data["units"][&unit])).unwrap();
        }
    }
    fs::write(Path::new(&env::var("OUT_DIR").unwrap()).join("names.tsv"), out).unwrap();
}
