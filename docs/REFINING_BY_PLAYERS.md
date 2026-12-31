# Players find and mend what is odd

**The wish is the user's (2026-12-31). How it is done is proposed here, and nothing of it is built.**

## What the user wants

An object may behave oddly at first, above all where it meets others, as the lamp and the bench did in the hand test. Things of
the catalogue and [things of one's own](EVOLVING_PROPERTIES.md#own-things-and-the-catalogue) should both offer refining and debugging **by the
players**, much like the test rounds. Who does not program, does not own the thing and does not develop the game can find what is wrong,
refine it, and redefine how it behaves.

## The loop

The hand test worked like this: the user said what looked wrong, and a recording showed what had happened. The same, in the game:

1. **Say it.** One points at the thing and says what is odd, in one's own words: "it rolls away when I put it down". Or what it
   should do instead: "it should open when I knock".
2. **The moment is kept.** The last half minute, what was near, and a picture. Nobody has to be able to do it again.
3. **See it again.** On a copy of the place, slowly, with what cannot be seen otherwise: where it touches, where its weight lies, what it was told
   and what it answered, in words and not in numbers.
4. **Why.** The AI looks at the moment and says in plain words whose it is: this thing, the other one, how the two meet, or the game.
5. **A mend is shown in the same moment**, before and after, side by side. One takes it, says what is still wrong, or leaves it.
6. **The moment becomes a test of the thing.** Each later version has to pass it, so the same fault does not come back.

Nothing in the world changes before step 5 is taken, and it can be undone.

## Whose word counts

| | Who may say what is odd | Who may mend it |
|---|---|---|
| One's own thing | Anyone | Its maker |
| Thing of the catalogue | Anyone | Anyone may put forward a mended version. It has to pass all the thing's tests and the catalogue's contract |
| The game itself | Anyone | Its developers: the kept moment goes to them, if the player agrees |

- **Nothing that stands is changed by it.** A mended version is offered; each owner takes it for theirs or not (decided 2026-12-29).
- **The third row matters.** Of what was odd on 2026-12-31, the torch that rolled away was the torch's fault. The pail that tipped and the car that crept backwards
  were the engine's. Had someone mended the pail, every other small thing would have gone on tipping. So the AI has to
  say "this is not your pail", and a fault seen in several things is looked for in the game first.
- **Both sides of a meeting.** Where two things of different makers do not get along, the moment becomes a test of both.

## What there is already

| Needed | Today |
|---|---|
| The moment kept and played again | Every action is logged and replays to the bit. Missing: keeping the last half minute at a keypress |
| Trying a mend on a copy of the world | Yes, with `L`: what a version changes, its tests, what comes of it |
| Making a version from words | Yes, but on the command line only (`plateau make-element --from`) |
| Tests that go along with a thing | Yes, each entry can carry them. Missing: making one from a moment |
| Saying it in the game, seeing why, being told whose fault it is | No |

## Limits to keep

- Each mend asks a model, which costs. How many a player may ask for is a setting of the world.
- What is kept of a moment may hold what other players did and said. Only what is needed goes out of the world, and what they said does not.
- What a player says is a wish and no permission: a mend keeps the same contract and the same limits as anything new.

## To try it first

One thing with a fault that is known, the torch as it was before 2026-12-31. The user says in the game what is odd and nothing else.
It is done when the torch lies still, the user understood why it rolled, and neither code nor a command line was seen. Then the pail as it was,
with the old engine: right is the answer "this is not the pail".
