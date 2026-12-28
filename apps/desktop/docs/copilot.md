# Working on a fit together: `exfa/copilot@1`

In the mode **Co-pilot** an agent changes a fit while the user watches: a cursor goes to the module, the change and its effect on the
numbers appear, and at the end the user picks a version. Two files in the library folder carry the conversation:

| File | Written by | Holds |
|---|---|---|
| `<library>/.exfa/copilot.json` | agent | goal, versions and steps, below |
| `<library>/.exfa/desktop.json` | EXFA Desktop | what the user has open, and what became of the steps |

Agents with the EXFA MCP server use its tools `desktop_state`, `copilot_step` and `copilot_ask` (set `EXFA_LIBRARY` to the library folder)
and need not know these files.

**The agent never changes the fit.** Its steps run on drafts inside the program. Only the user's choice writes to the library, and the
version before stays in the history of the fit.

**The file holds no numbers.** The program calculates every version, with the character, damage and target the user chose for the fit, and
reports the numbers in `desktop.json`.

## What the agent writes

Always the whole file, under another name first and then renamed. `id` is new with every write; `session` stays the same until the user has
decided. To go on, append to `steps` and leave the earlier ones as they are.

```json
{
  "format": "exfa/copilot@1",
  "id": "41f0…",
  "session": "9b2e…",
  "agent": "Claude",
  "fit": "id of a fit in the library",
  "variant": "id of one of its variants",
  "goal": "Make the Vexor tougher without losing much damage",
  "options": [
    { "key": "A", "name": "Bigger buffer", "text": "Most hit points, less damage" },
    { "key": "B", "name": "Active repair", "from": "A" }
  ],
  "steps": [
    { "option": "A", "text": "A second energized membrane.", "changes": [{ "op": "swap", "out": 4405, "into": 11269, "count": 1 }] }
  ],
  "ask": { "text": "Which one?", "best": "A" }
}
```

Without `variant` it is about the main of the fit. `ship`, the type id of a hull, stands instead of `fit` for a fit from nothing. An option goes on from the original, or from the option named
in `from`. `ask` ends the work and lets the user choose; leave it out while there is more to come. Names and texts are for the user, in
their language (`language` in `desktop.json`).

| `op` | Fields | Does |
|---|---|---|
| `swap` | `out`, `into`, `count` | replaces an item by another one of the same slot; ammo stays if it still fits |
| `add` | `item`, `count` (1), `charge`, `state` | puts it into free slots, the drone bay, the cargo hold … |
| `remove` | `item`, `count` | |
| `load` | `item`, `charge` | ammo for every module of this type; `null` unloads |
| `state` | `item`, `state`, `count` | `offline`, `online`, `active` or `overheated` |
| `quantity` | `item`, `count`, `active` | how many drones, fighters or cargo items; `active`: drones in space |
| `mode` | `item` | tactical mode |
| `fit` | `eft` | the whole fit at once, as EFT text |

Items are type ids. Without `count` a change applies to all of them.

## What the program writes

`desktop.json` exists while the program runs; `pid` is its process. It is written again whenever something in it changes.

| Field | Holds |
|---|---|
| `language`, `mode` | `en` or `zh`; `workbench`, `copilot` or `show` |
| `fit` | the open fit: `id`, `name`, `ship`, `folder`, `notes`, `warning`; `variant` (`null`: the main), `variant_name`, `variant_notes`, `variants[]` (`id`, `name`); `eft` of what is open, `selected` (the module the user clicked) |
| `folder_open` | the collection or set whose page is open |
| `collections[]` | `folder`, `name`, `notes` and `sets[]` with the same fields |
| `fits[]` | `id`, `name`, `ship`, `folder`, `variants[]`; at most 300 |
| `copilot` | the running session, below; `null` without one |
| `problem` | `{"call", "text"}`: the write with this `id` could not be used |

| Field of `copilot` | Holds |
|---|---|
| `session`, `call` | of the last `copilot.json` it has taken over |
| `original`, `options[]` | `numbers` and `problems` of each version, for options also `changes` against the original |
| `failed[]` | steps that did not work: `step`, counted from 1, and `problems`. The other changes of the step apply |
| `showing`, `playing` | the version on the screen; whether steps are still being played |
| `messages[]` | what the user wrote to the agent, all of the session |
| `done` | `null`, or what the user decided: `what` is `kept` (with `option`), `original`, `saved` (all versions became variants of the fit) or `taken` (the user goes on alone, from `option`) |

When the user has decided, the program removes `copilot.json`. Start another session for more.
