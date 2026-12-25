# Willows from words

The I4 authoring trial: three trees asked for in words, written by a model, then checked, mended and kept
by the Workshop. Nobody edited their Rust, and nothing in the engine knows what a willow is.

![A grove of them: one grew with its foot in water, one waited in dry ground until it was given the changed rule, one was planted with that rule, and the large one never grows](willow-grove.png)

[The willow](../made/elements/willow/element.rs) ·
[The old willow](../made/elements/old-willow/element.rs) ·
[The wayside willow](../made/elements/wayside-willow/element.rs) ·
[The grove, replayed](../make/tests/willows.rs) ·
[What the writer is told](../make/ELEMENT_GUIDE.md)

## See them

No step of this asks a model or needs a network. From the repository root:

```bash
plateau() { cargo run --release -q -p plateau-make --bin plateau -- "$@"; }
for tree in willow old-willow wayside-willow; do plateau gallery publish made/elements/$tree; done
plateau make-element "a weeping willow that loves water"   # offers the first, and makes nothing
plateau gallery preview willow                             # as it is planted, and as it comes to be
plateau gallery leave willow --minutes 60                  # what an hour alone in a puddle makes of it
plateau gallery review wayside-willow                      # what the changed rule changes
cargo run --release -p plateau-play -- --trial made/elements/willow
```

The last sets three cuttings out in a world of their own: in dry ground, in a puddle and under a stone.
`.` hurries the clock. The one in the puddle is a young willow after two seconds and weeps after four, the
dry one waits, and the one under the stone stops and says why. In a world of your own, `P` and then
`/willow` finds them.

## What was asked, and what came

| | Asked for in these words |
|---|---|
| **Willow** | *A weeping willow that loves water. It is planted as a cutting and grows, first into a slender young tree and then into a full willow with long branches hanging almost to the ground, but only while its foot stands in water. In dry ground it waits. If it is sawn down low, its stump sprouts again while it is wet, and what was cut off is only wood. A tiny can climb its trunk.* |
| **Old willow**, on its own, without a word of the first | *An old weeping willow in full leaf, as a still, finished tree: it never grows, changes or needs water. A person can stand under its hanging branches, and its trunk and boughs are solid wood that can be sawn and carried.* |
| **Wayside willow**, `--from willow` | *It grows in dry ground as well as in wet: it no longer waits for water. All else stays as it is, how fast it grows and what becomes of it when it is sawn.* |

The words were written for this trial and are kept with leave, as is every
[question and answer](../made/elements/willow/rounds/) after them.

| | Rounds | Repairs | The writer's time | Worth | Tests | Module |
|---|---:|---:|---:|---:|---:|---|
| [Willow](../made/elements/willow/log.md) | 5 | 2 | 627 s | $2.69 | [6 kept](../made/elements/willow/report.md) | `8b14cd94e933`, 86 kB |
| [Old willow](../made/elements/old-willow/log.md) | 4 | 2 | 228 s | $1.41 | [4 kept](../made/elements/old-willow/report.md) | `b797d6d671bf`, 72 kB |
| [Wayside willow](../made/elements/wayside-willow/log.md) | 2 | 0 | 78 s | $1.07 | [7 kept](../made/elements/wayside-willow/report.md) | `5ddf49670fe0`, 86 kB |

*Worth* is what the calls come to at the API's prices, $5.17 in all. The calls used a subscription.
The logs do not establish the actual charge. A round is one question, so the brief counts, and so does the willow's first one, which
was refused for being too long. The sources are the model's last answers byte for byte, and the test builds
them again to the same modules.

I5 changed the contract, so all three were built again from the same sources on 2026-12-23, and keep all their
tests. The hashes above are of these.

The wayside willow is the willow but for its rule: the probe at its foot is gone and every step is a
growing one. Of its parent's six tests it keeps three and names the other three, all about waiting in dry
ground, each with its reason. Its [lineage](../made/elements/wayside-willow/lineage.json) names the
willow's module by hash.

## What had to be mended

| | What a test showed | What the writer did |
|---|---|---|
| Willow | Sawn down, the young tree came apart in seven pieces: each side branch came off by itself, and those not taken away kept the stump from sprouting. | Made the young tree's side branches thin twigs that one walks through. |
| Willow | The stump put up shoots and was no taller for it. | First moved them, which was a wrong guess. Then put them after everything the stump already had in its shape: a cut is kept against places in that list, and the shoots had taken the place of the leaves that were cut off. |
| Old willow | Sawn through at the trunk, it was split down its middle. | First cut its wood into separate parts, which changed nothing. Then drew it taller than it is wide: the saw goes across the longest way of a thing. |

Neither rule about cuts was in the guide. Both are now.

## What it changed for the next one

- **Growing on a slope.** There the first willow would not grow. New wood was tried against the ground as
  one box about trunk and crown, and the box met the slope though the tree did not. Each piece that hangs
  together now has its own box ([growth.rs](../engine/src/live/growth.rs)).
- **Left alone as it is planted.** What lives is left alone for ten minutes at its own size, four copies of
  four seeds, before it is kept.
- **Found by its own words.** The Gallery described an entry by its source's first comment, so asking again
  in the very words it was made from did not find it. It now uses the brief's description. Of two that
  match alike, the plainer name comes first.
- **Seen with its leaves.** Previews drew what is solid: a willow in full leaf was a bare trunk, with its
  top cut off by the frame. Leaves are drawn now and cast shade, all of the thing is in the picture, and
  what grows is pictured grown as well.
- **Why not.** An upgrade tried on a copy says what stopped a step (`growth meets terrain`), not only that
  one failed.

## The exit tests of I4

| | Shown by |
|---|---|
| A matching request reuses an entry without a model call. | [willows.rs](../make/tests/willows.rs) asks for the willow and the old willow in the words each was made from and in others, and is offered the right one. From the command line the same is offered without a network. |
| A changed rule produces a traceable remix. | The wayside willow, by the model. [workshop.rs](../make/tests/workshop.rs) does it with a script. |
| A broken draft is corrected, and one that never comes right stops at the limit. | Four real repairs, above. `workshop.rs` has both on purpose, with a bad brief, one that grows in the dry, one that does not build, and one that fails until it is left private and cannot be placed or published. |
| Folders renamed and the index cleared, a saved grove opens offline. | `willows.rs`: the same world by its hash. It passes with the network taken away (`unshare -rn`). |
| A new revision leaves placed trees on their old hash. | `willows.rs`: once the wayside willow is published, the willows that stand are what they were and the dry one still waits. Given the new rule, that one alone grows. |
| No Rust edited by hand, no willow in the engine. | `willows.rs` compares each source with the model's answer and looks for the word in the engine, the SDK, the window and the server. |

## Limits

- **One run of each.** This shows that the loop closes, not how often. Asked again, the same words give
  another tree.
- **Height.** What grows can be 4 m from end to end at most, so the willow stops at a little over 3 m. The
  old one does not grow and is over 7 m.
- **Water is what is at its foot.** It cannot reach for a pond nearby or drink it lower, and its brief says
  so (`cannot`). A foot set a centimetre into the ground is dry in a puddle.
- **A tree wider than it is tall** is still sawn down its middle. The guide warns of it now, but the saw
  has not changed.
- **No one judges how it looks.** The writer of a free-standing element is told what broke in words and
  sees no picture. These were looked at in screenshots of the window by the coding agent that ran the
  trial. No player's verdict is in here.
