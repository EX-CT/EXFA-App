# EXFA Desktop

Ship fitting for EVE Online as a native program: Rust, [GPUI](https://crates.io/crates/gpui) with GPUI Kit, and the EXFA engine
compiled in. No browser, no server. The only network access: pictures of ships and items come from CCP's image server
(`images.evetech.net`) and are kept in the user's cache folder; without a network the program works without pictures.

It has three modes, switched in the top left corner:

* **Workbench** is laid out like the web app: market and records on the left; the fit in the middle, one line per module with
  its numbers; all statistics on the right; below the fit, comparison of other versions, fits side by side, graphs, fleets and the
  history of the fit.
* **Co-pilot** is the workbench with an agent in the place of the market. What the agent does is played on the fit: a cursor, the old module
  struck through, the new one lit up, every number with its difference. It works on drafts; the user picks a version, keeps the original,
  saves all of them as variants or takes over ([docs/copilot.md](docs/copilot.md)).
* **Show** is for agents: a large, calm page with text, fits, comparisons, graphs and fleet fights that an agent puts there, through
  the tool `show` of the [MCP server](../../packages/mcp) or by writing a file ([docs/show.md](docs/show.md)). The numbers are always
  calculated by the program itself.

At the far left, in the first two modes, is the library, by the levels in
[levels.md](https://github.com/EX-CT/EXFA-Format/blob/main/docs/levels.md): **collections**, **sets** in them, and **fits**. A fit has a main
and **variants**; each has **versions** kept by hand and a history kept by the program. Every level has notes.

* Fits, sets and collections are moved by their menu, or several fits at once. A collection or a set has a page with its description and its
  fits side by side, and is shared as one file.
* Above the fit are its main and variants, its warning and its notes. The tab for notes also holds its relations: what it beats, loses to,
  supports or replaces.
* **Alternatives** belong to one place in the fit: other items that will do there, each with a reason (cheaper, lower skills, better …).
  Click the mark at a module to switch, or switch all of them by reason.
* The library is a folder of `.exfa.json` files, by the rules in
  [library-folder.md](https://github.com/EX-CT/EXFA-Format/blob/main/docs/library-folder.md). Other programs can read and write it at the
  same time; when both change a fit, both versions stay.
* Every change to a fit is kept in its history: when, who, what and the numbers. Tick two versions to compare them, or go back to one.
* Shared fits are packages, by the rules in [sharing.md](https://github.com/EX-CT/EXFA-Format/blob/main/docs/sharing.md). EFT, DNA, ESI and
  XML can be imported too.
* Fleets put your ships and an opponent's in one calculation: who attacks, webs, repairs or boosts whom.

Not here yet, but in the web app: effects projected on a single fit, mutated modules, editing characters, drag and drop.

The interface is in English or Chinese, switched in the top right corner; items can be searched by the names of both languages.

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
| `src/compare.rs` | what-if versions, the metrics compared, graphs |
| `src/diff.rs`, `src/versions.rs` | what differs between two fits; the versions in the history of a fit |
| `src/levels.rs` | collections, sets, main and variants, relations, texts in both languages |
| `src/alternatives.rs` | alternatives at a place of the fit |
| `src/show.rs` | pages of an agent |
| `src/copilot.rs` | steps of an agent, the drafts they make, and the two files |
| `src/lang.rs` | English and Chinese: `t(en, zh)` and `tf!` |
| `src/settings.rs` | what is remembered outside the library |
| `src/pictures.rs` | pictures of items, loaded in the background |
| `build.rs` | Chinese names of market groups, groups and attributes, from the dataset |
| `src/ui/` | the window |

`cargo test` runs everything, the window included, without a screen. It cannot test an input method; check typing Chinese by hand
after an update of GPUI Kit.

When the engine changes, change its tag here and in `engine.lock` together.
