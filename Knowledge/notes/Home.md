---
title: Home
home: true
type: moc
tags: [moc]
summary: "The training and trail knowledge behind AutoGeoTrail: video notes, concepts, workouts and syntheses, all linked."
---

> [!tip] How to use this vault
> - **Search** with `⌘K` or `/`. Start a query with `#` to search by tag.
> - Press **`g`** for the graph. Purple = notes, teal = tags, amber = keywords. Click a node to open it.
> - Hover a link to preview a note. The right panel shows the outline, backlinks and a local graph.
> - Notes are plain Markdown in `Knowledge/notes/`, so this folder also opens as an **Obsidian vault**.

## Map of content

### Start here
- [[Roche Principles Cheat Sheet]]: every rule and number on one page, plus a mountain-ultra week

### Sources: David Roche (YouTube, newest first)
- [[Very High Mileage Isn't The Only Way]]: 50–80 mi/week can be world-class #training/volume
- [[How To Create A Threshold Beast]]: uphill treadmill threshold #workout/threshold
- [[The Best Workout for Speed and Running Economy]]: hill strides #workout/strides
- [[The Workout That Makes Aerobic Monsters]]: uphill treadmill Z2 #workout/z2
- [[Ways That I've Been Wrong]]: the doofus list #coaching/philosophy
- [[How To Get Faster - 9 Lessons from Pro Road Running]]: what the pros do
- [[How To Improve Fatigue Resistance]]: 10 tips for durability #fatigue-resistance
- [[The Comeback (series)]]: surgery to running in 5 episodes #series/the-comeback
- [[A Day in the Life - Pro Runner Workouts, Coaching, and Chaos]]: the system in a day
- [[Increase VO2 Max and Blood Volume - Heat Training]]: passive heat #heat

### Concepts
- [[Aerobic Adaptive Capacity]]: dose vs response, and the adaptation bucket
- [[Cross Training as Aerobic Volume]]: "why does a cell care if it's running?"
- [[Raise the Ceiling]]: speed and downhills as mechanical armour
- [[Fuel the Work]]: adaptation needs substrate (with g/h numbers)
- [[Fatigue Resistance]]: durability levers and a self-test
- [[Lactate Shuttle and Zone Compression]]: lactate is fuel
- [[Heat Training]]: blood volume, safely
- [[Strength for Runners]]: squats, step-ups, isometrics
- [[Supplements Stack]]: ranked, with caveats

### Workouts
- [[Hill Strides]]: 4–6 × 20 s @ 90%, forever
- [[Uphill Treadmill Z2]]: LT1 on the incline
- [[Uphill Treadmill Threshold]]: recipe, grade table and an 8-week ladder

### Syntheses
- [[Roche Principles Cheat Sheet]]
- [[Less Impact, More Adaptation]]: the low-impact system

### People
- [[David Roche]]

## Conventions
| Folder | What goes there | Tag |
|---|---|---|
| `Sources/` | One note per video / article / podcast | `#source/...` |
| `Concepts/` | Reusable ideas, one per note | `#concept` |
| `Workouts/` | Session recipes you can run | `#workout/...` |
| `Synthesis/` | Your own conclusions across sources | `#synthesis` |
| `People/` | Coaches, athletes, authors | `#person` |

Frontmatter: `tags` (nested with `/`), `keywords` (free-form graph nodes), `aliases`, `summary`, `source`. Link with `[[Note]]`, `[[Note#Heading]]` or `[[Note|label]]`. Callouts: `> [!tip]`, `[!insight]`, `[!apply]`, `[!workout]`, `[!critique]`, `[!data]`…

After adding or editing notes, run `python3 _build.py` (it regenerates `vault.js`), or use the folder button to load `notes/` live.
