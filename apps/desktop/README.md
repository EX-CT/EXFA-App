# EXFA Desktop

Ship fitting for EVE Online as a native program: Rust, [GPUI](https://crates.io/crates/gpui) with GPUI Kit, and the EXFA engine
compiled in. No browser, no server, no network access.

* The library is a folder of `.exfa.json` files, by the rules in
  [library-folder.md](https://github.com/EX-CT/EXFA-Format/blob/main/docs/library-folder.md). Other programs can read and write it at the
  same time; when both change a fit, both versions stay.
* Shared fits are packages, by the rules in [sharing.md](https://github.com/EX-CT/EXFA-Format/blob/main/docs/sharing.md). EFT, DNA, ESI and
  XML can be imported too.
* Fleets put your ships and an opponent's in one calculation: who attacks, webs, repairs or boosts whom.

The interface is in Chinese; items can be searched by Chinese and English name.

## Build

The game data is compiled into the program. Get the dataset of the engine version in `Cargo.toml` once (its `release.json` names the tag):

```
gh release download sde-3857798-r7 -R EX-CT/EXFA-Data -p "dataset-*.json.gz" -O data/dataset.json.gz
cargo run --release
```

`exfa-desktop <folder>` opens another library folder without remembering it.

## Code

| File | Does |
|---|---|
| `src/catalog.rs` | names, slots, states and charges of items, from the engine's data |
| `src/model.rs` | changes to a fit, text import and export |
| `src/store.rs` | library in memory, undo, saving to the folder |
| `src/stats.rs`, `src/fleet.rs` | engine calls and their results |
| `src/ui/` | the window |

`cargo test` runs everything, the window included, without a screen. It cannot test an input method; check typing Chinese by hand
after an update of GPUI Kit.

When the engine changes, change its tag here and in `engine.lock` together.
