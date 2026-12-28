# Pages an agent shows: `exfa/show@1`

An agent puts a page in front of the user by writing one file into the library folder:

| File | Written by | Holds |
|---|---|---|
| `<library>/.exfa/show.json` | agent | the page, below |
| `<library>/.exfa/shown.json` | EXFA Desktop | `{"format": "exfa/shown@1", "id": …, "problems": […]}` |

Agents with the EXFA MCP server use its tool `show` (set `EXFA_LIBRARY` to the library folder) and need not know this format.

The app looks at the file about once a second. A new page opens by itself, unless the user is working in the window at that moment; then
the button Show gets a dot. Write the file under another name and rename it, so that the app never reads half a page. Take a new `id` for
each page: `shown.json` with that `id` means the page was displayed. `problems` lists, in the language of the program, what could not be shown and what is
wrong with the fits.

**The page holds no numbers.** It names fits, and the app calculates them with its own engine and the user's default character. Looking
at a page does not change the library; the user can take a fit over with "Open in the workbench".

```json
{
  "format": "exfa/show@1",
  "id": "7c0d…",
  "title": "狂怒者换哪种炮更合适？",
  "text": "**近身打用中子疾速炮**，抓不住人就换磁轨炮。",
  "fits": {
    "a": { "name": "近战", "eft": "[Vexor, a]\nLight Neutron Blaster II, Void S\n…" },
    "b": { "id": "a fit of the library" }
  },
  "blocks": [
    { "type": "fit", "fit": "a", "text": "我推荐这一套。" },
    { "type": "compare", "fits": ["a", "b"], "best": "a" },
    { "type": "graph", "graph": "dps", "fits": ["a", "b"] },
    { "type": "fleet",
      "ships": [{ "id": "us", "fit": "a", "count": 3 }, { "id": "them", "fit": "b", "count": 2, "side": "hostile" }],
      "relations": [{ "kind": "attack", "source": "us", "targets": ["them"], "distance_m": 5000 }] }
  ]
}
```

`text` is Markdown everywhere and optional, except in a `text` block.

**Fits.** Each entry of `fits` has exactly one of `eft` (EFT text), `id` (a fit of the library) or `document` (an `exfa/fit` document, which
also keeps module states and mutations), and optionally a `name`. Blocks refer to a fit by its key in `fits`, or by the id or the name of a
fit in the library.

| Block | Fields |
|---|---|
| `text` | `text` |
| `fit` | `fit` |
| `compare` | `fits`; `metrics` (default: the usual ten); `best`, the fit you recommend |
| `graph` | `graph`: `dps` over distance, `capacitor` or `speed` over time, `lock` time over target signature; `fits` |
| `fleet` | `group`, a fleet of the library; or `ships` and `relations` |

Metrics: `dps`, `weapon_dps`, `drone_dps`, `volley`, `dps_vs_target`, `weapon_range`, `tracking`, `module_range`, `ehp`, `tank`,
`tank_sustained`, `cap_delta`, `cap_stable`, `cap_time`, `speed`, `align`, `sig`, `lock_range`, `scan_res`, `cpu_left`, `pg_left`, `price`,
`problems`.

A ship has `id`, `fit`, `label`, `side` (`friendly`, the default, or `hostile`) and `count`. A relation has `kind` (`attack`, `project` or
`command`), `source`, `targets`, `items` (names or type ids of what is used; default: all that can be), `amount` and `distance_m`.

A block that cannot be shown is replaced by the reason; the rest of the page stays. Fields the app does not know are ignored.
