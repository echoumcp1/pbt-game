# pbt-game

A small terminal game for learning property-based testing. Each level gives
you a function-under-test that secretly contains bugs, a menu of pre-written
properties, and tunable generator bounds. You score by catching every bug
with as few property picks as possible.

## What it teaches

Two skills that matter in real PBT but are hard to practice in isolation:

1. **Choosing the right property.** Some properties of a function are
   load-bearing (they catch real bugs); others always hold (red herrings) or
   never hold (wrong for this function). Picking well requires reading
   the spec and reasoning about which invariants the function should obey.
2. **Tuning the generator.** A property only finds bugs in the input region
   it samples. Default bounds are intentionally narrow so you'll see the
   first bug, miss others, look at the generator sample, realise the range
   is wrong, widen or shift it, and try again.

Counterexamples are shown after every run — reading them and inferring what
class of bug they imply is half the loop.

## How to play

```
cargo run
```

You start on level 1. The top pane shows the spec; the left pane is the
property menu; the right pane is the results panel.

**Browse mode**

| key       | action                       |
| --------- | ---------------------------- |
| `↑` / `↓` | move property selection      |
| `Enter`   | run the selected property    |
| `e`       | edit selected property's bounds |
| `n`       | next level                   |
| `p`       | previous level               |
| `c`       | copy share to clipboard (after the final level) |
| `q`       | quit                         |

**Edit mode**

| key            | action                          |
| -------------- | ------------------------------- |
| `0-9` / `-`    | type into the focused field     |
| `Backspace`    | delete last character           |
| `Tab` / `S-Tab`| switch field                    |
| `Enter`        | commit (validates, applies)     |
| `Esc`          | cancel                          |

When you run a property, the results panel shows the generator's range, a
sample of inputs it actually drew, and one counterexample per bug your run
exposed. A property may also fail on inputs that don't correspond to any
real bug — that's flagged separately as "spurious failures" and is your
signal that the property is the wrong shape for this function.

## Scoring

You start each level at 100 points. The first `min_properties` picks are
free; each pick beyond that costs 15 points. Each re-run of an already-used
property (after tweaking its bounds) costs 5 points. The score floors at 10.

After clearing all three levels, press `c` to copy a Wordle-style summary
of your run to the clipboard. The format looks like:

```
PBT Game · 280/300
L1 (The Doubler): 🐛🐛🐛🐛 🔍🔍 → 100/100
L2 (The Sorter): 🐛🐛🐛 🔍🔍🔍 → 90/100
L3 (The KV Store): 🐛🐛🐛🐛 🔍🔍🔍 🔧 → 90/100
```

- The first line is your total score across all levels.
- One line per level: name, then one emoji per countable thing, then score.
- 🐛 — one per bug you caught on that level.
- 🔍 — one per property you picked (re-runs of an already-picked property
  do not add another magnifying glass).
- 🔧 — one per re-run, where you tweaked a property's bounds and ran it
  again. Zero re-runs means the section is omitted.

Reading the example above: on level 3, the player caught all 4 bugs using
3 distinct properties, with 1 re-run after a bounds tweak.

## Levels

1. **The Doubler** — `fn(i32) -> i32`. Spec: returns 2x. Four bugs across
   the input space.
2. **The Sorter** — `fn(Vec<i32>) -> Vec<i32>`. Spec: returns the input
   sorted ascending. Three bugs around length, content, and sort order.
3. **The KV Store** — `fn(Vec<(i32, i32)>) -> Vec<(i32, i32)>`. Spec:
   insert each pair (later overwrites earlier), return entries sorted by
   key. Four bugs around emptiness, duplicate handling, large key sets,
   and a sort flip.

## How it works

The game is backed by [Hegel](https://hegel.dev), a
property-based testing framework based on Hypothesis. Each property pick spins up a Hegel
run with the player's bounds; failing iterations are bucketed against
hand-authored bug triggers so a single property can be credited with
catching multiple bugs in one run.
