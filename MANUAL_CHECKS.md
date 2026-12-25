# Checks by hand

What tests and tours cannot settle: what a person at the keys has to try, see or feel. Each item
says where in `WORLD_PLAN.md` it comes from. Tick it when it is seen; write what was seen beside it
when it was not as said, and take it into the plan.

Written 2026-12-14. How to play together: `README.md`, "Playing together at home".

## R5. Over a network

*Done when* (R): two windows on two machines build in one world, drive past each other, and a third
joins late and sees the same. Tried so far by tests over real connections and by two windows on
**one** machine.

- [ ] **Two machines**, each with a window (the old PC and the laptop); the server on either or a
      third. Both at the same commit (a server and a window that differ say so).
- [ ] **Both build** in one world. The server started with `--public <name>`, or no one may dig
      (land no one owns is wilderness while two play).
- [ ] **Drive past each other**: both in vehicles, close. Neither goes through the other; each sees
      the other's car move evenly, not in jumps.
- [ ] **A third joins late**, after building has happened (a `plateau-bot` counts). They see what was
      dug, placed and fell before they came.
- [ ] **No copy came apart**: no window ended with *"this copy of the world came apart from the
      server's"*. That message is the hash check failing; silence means every copy stayed the same
      to the bit.
- [ ] **The delay, felt** (R3 and R5 left it to be judged by hand): `F` and driving answer after a
      round trip (the network's, and up to 50 ms until the next line). Write down whether steering
      felt late. If it does, R3's "Steering with a round trip's delay" (the control's script run
      ahead on the client) is the fix; it is not built.
- [ ] **The server stopped and started again** (Ctrl+C) across the two machines: everyone comes back
      and goes on where they were.
- [ ] **Stops for everyone**: the checkpoint for who comes late (about 0.2 s) and the save every
      minute halt the server while they are made. Were they noticed?
- [ ] *Optional*: a `--password` set on the server; a window without it, or with the wrong one, is
      kept out.

## R6. Building side by side

*Done when* (R): two players each building a hut a few metres apart cannot spoil each other's
without leave, and see each other work. Tried so far by tests and by bots; **not yet** by two people
at two machines.

Plots (`4`):

- [ ] Each holds a plot with `4`. The other tries, inside it, each of: **dig, place, fell, flood,
      take away**. All five are refused, not only digging.
- [ ] The **land's owner** (the `--public` name) is refused too in another's plot, and may end it.
- [ ] `4` again inside one's own plot makes it larger; `Shift+4` lets it go.
- [ ] `5`, looking at the other, lets them build in one's plot; `5` again no longer.
- [ ] A tree felled **towards** another's plot is kept out of it.
- [ ] A plot **lapses ten minutes** after its holder (or whoever was let in) last built there.
- [ ] One plot each: a second is not given, nor one over another's plot or about another's things.

Seen at work:

- [ ] The other's brush, what they are about to place, what they carry and where it would go, each
      in their shirt's colour.
- [ ] Over their head, what they are at.

Heard:

- [ ] `Enter` talks: heard within 30 m, over the head and in the corner; **not** heard beyond 30 m.
- [ ] What a script says to one player (a door, a lantern) is heard by others within 8 m of them.

Known and left (R6, "Left"); not failures if met:

- Something that falls into a plot because its support elsewhere was taken, or is pushed in by a
  vehicle, is not kept out.
- A vehicle standing in someone's plot may be driven off (locks are V's).
- No one is told they were let into a plot, but by the line the window shows as they come near.
- ä is shown as "ae", other scripts as `?`.

## V, begun 2026-12-14: the tiny and the person together

Two windows, one tiny and one a person, in a shared world (`README.md`).

- [ ] The tiny places something small on a log the person placed; the person tries `G` (carry),
      `K` (chop) and taking it away: each is refused, naming the tiny. The tiny holds a plot (`4`)
      a step off and lets the person in (`5`): now the person carries the log, and the tiny's thing
      falls.
- [ ] In a world whose rule book gives the tiny a reserve (a plot where others sculpt only at a
      tiny's size), the person digs beside it: the hole stops at the reserve's edge, square, and
      nothing inside changes. Dug into it, refused.
- [ ] **Taking back** (`Shift+Z` with a tool, or `Ctrl+Shift+Z`): the tiny holds a plot (`4`) and
      lets the person in (`5`); the person digs a hole in it and places something there. The tiny
      aims at the hole and takes it back: the ground is whole. Aimed at what was placed: it is gone
      from there, and the person's HUD says something was sent back to them; their `8` puts it down
      again before them. The person's `Z` does not bring either back. A hole the person digs across the plot's edge is
      refused to the tiny ("reaches beyond your land"); the land's owner (`--public ann`: ann)
      takes back anything there.
- [ ] **Roles** (`7`, on a tile you own: `--public` off, the world's tiles given an owner): looking at
      the other player, `7`: they are told they are builder, and they place and dig as you do; `7`
      again: refused again. `Shift+7`: anyone places; again: no one but you and builders. The other,
      pressing `7` on your tile, is refused ("only its owners").
- [ ] **Locks** (`6`): aim at a log of yours, `6`: locked. The other grabs it (`G`), chops it (`K`),
      shoves it (`X`): each refused, saying you locked it. `6` again: they carry it.
- [ ] **A tile's mode** (`U`, on a tile you own, in a world in world mode): the HUD says "workshop
      on this tile" and the tool becomes the workshop's; you dig with it. Stepping off the tile, the
      tool goes back to the world's. The other, with no role there, digs with world tools only;
      given the builder role (`7`), as you do. `Shift+U`: the world's mode, not the tile's.
- [ ] **Notice** (`6`, `8`): the other places a log on your tile (opened with `Shift+7`). `X` on it
      is refused ("give notice"); `6`: notice given; the other's HUD says when you send it back; `6`
      again tells you the minutes left. Ten minutes on, `6`: it is gone, and the other's HUD says
      something was sent back; their `8` puts it down before them, where placing is allowed.
- [ ] **Claiming** (`9`): in a world with a landscape, walk off the world's tiles onto wild land
      beside them, `9`: yours (the HUD's tile line); a tile two away from any land: refused
      ("borders no land"). `Shift+9`: the wilderness again.
- [ ] **Routes on owned land**: on a tile you own that a river crosses, placing a tree in the
      channel is refused, and so is adding ground into it; carving there is not.
- [ ] **Craft and clearing**: on that tile, a boat (`boat`) and a log placed on the river are
      placed; a hill is refused. A strong character shoving a log from the bank into the river is
      refused and the log stays. `6` aimed at a tree standing in a river (an old save) moves it to
      the bank.
- [ ] **Co-owner** (`9` on your tile, looking at the other): they are told they own it with you,
      and `U`, `7` and `Shift+7` work for them; their `Shift+9` gives up their share.
- [ ] **Notice, the rest of it**: the HUD of whoever gave notice says "your notice on bea's Log: 10
      min more", and "run out: 6 sends it back" once it has. `Shift+6` on it takes the notice back:
      both HUD lines go. Given again, then the server stopped and started again (Ctrl+C) after a few
      minutes: the notice is still there with the minutes it had left, not ten again. `X` on
      another's thing off your land: "only they take it away". In `--public ann`, ann's `X` on
      bea's log is refused too ("give notice").
- [ ] **Putting back where one may not**: with something sent back to you, stand at a river's edge
      and aim into the channel, `8`: refused ("river's channel"); aimed at dry ground, put down. In
      another's closed tile, refused as placing there is.
- [ ] **Claiming, the limits**: claim four tiles joined to each other (`9` on each); the fifth is
      refused ("as many as one may"). A tile the other owns: refused, naming them. Walk to the
      landscape's edge and `9` beyond it: "beyond the world". The server stopped and started again:
      the tiles are still yours.
- [ ] **A tile's mode, kept**: set your tile to workshop (`U`), stop and start the server: the HUD
      still says "workshop on this tile" there. With the workshop's tool (`N` to "all"), step off
      it: "world mode here", and the tool is the world's. `U` again on it: "the world's mode".
- [ ] **Lapse** (a save whose rule book says `lapse 120`): claim a tile and walk away without
      building: two minutes on, it is the wilderness again (`Shift+7` there: "no one owns"). Claim
      another and place something on it, standing on it, every minute: it stays yours.
- [ ] **Quotas grown by play, and a claim's cost** (a save with `claims 1`, `grow 120`, and in world
      mode `economy on` and `claim-cost stone 10`): a second claim is refused ("the quota grows with
      play"); two minutes played on the server later, it is made. With no stone in your pack, a
      claim is refused ("costs 10 kg of stone"); having dug 10 kg of stone on a public tile, it is
      made and the pack is 10 kg lighter.
- [ ] **A path is kept as a river is**: on a tile you own that a path crosses, placing a log on the
      path is refused ("the path"); beside it, placed.
- [ ] **A crossing in the wilderness** (two players on land no one claimed, by a river): lay a
      bridge across it (`P`, the bridge made larger with the wheel till it reaches both banks). The
      other walks over it. You: `X`, `G`, `K` on it and `Z` after placing it are each refused
      ("everyone's crossing"). The same bridge on your own tile you take up again.
- [ ] **Clearing what is locked**: a save with a stone pillar of the other's, locked, standing in a
      river (as before routes were kept; a log would float, and a floating thing is in no one's
      way): your `6` on it moves it to the bank, still theirs and locked. `6` on a thing in no
      route locks it or gives notice as before.
- [ ] **Slowed near a tiny**: as a person, walk towards the tiny: within about ten metres you slow,
      and `Shift` no longer runs; walking away, full pace again.
- [ ] **The mark over a tiny**: as the person, a ring in the tiny's shirt colour where the tiny
      is, the same size on the screen near and 30 m off, seen through what stands between; none
      over another person, and none for the tiny looking at the person.
- [ ] **Reserves shown**: holding the brush (`B`) or placing (`P`), the person sees the tiny's
      reserve as an orange box (edges and a faint fill), at its place, of its size; without a tool
      it is hidden. The tiny, who may sculpt there, sees no box.
- [ ] Falls after the lake fix (2026-12-14): a log and a stone on the lawn, a lake laid under them:
      the log floats, the stone sinks to the bed. A log let fall where a hill meets the lawn rests
      in the crease.

## Mended 2026-12-13, to be looked at in the window

- [ ] **Lily pads from afar** (Y, "Left of Y"): from the pond's south shore and from 15 m further
      (tour stops `person-south-of-the-pond`, `person-far-south-of-the-pond`), the pads are flat on
      the water at every distance, not shrinking, not gone from 12 m.
- [ ] The **raft glides over the pads**; the tiny **stands on a pad**; a log dropped on one rests on it.
- [ ] **The tiny's moss** before the garden's crack (stops `tiny-before-the-crack-21-cm-off`,
      `-19-cm-off`): walking towards the wall, the moss's edges along the mortar stay the same, not
      ragged on one side of a ring and ruled straight on the other.
- [ ] **A car on a lake laid on the lawn** sinks; a rowboat floats on it (fixed headless).
- [ ] **A rower under a low arch**: the boat stops at the rower's head, not the bow (the windmill's
      bridge, or any arch lower than a seated person).
- [ ] **Something dropped on a player** rests on them, a tiny too, and falls when they step away.

## Played only headless or by a tour, never at the keys

Older phases whose new things were driven by tests or tours, and not yet tried by a person:

- [ ] **M, seats and controls** (2026-12-03): sit on the bench; row the two-seat rowboat by its oars;
      push the cart by its handle; as a tiny, be refused a person's seat and told why; sitting, be
      made larger and stand up.
- [ ] **N, physics from parts** (2026-12-03): a car of parts on the lawn cannot climb the wall nor
      fly; a boat cannot drive; the plane flies through a cloud, not through rock; the amphibious car
      drives in and swims.
- [ ] **N and O, finished** (2026-12-04): the sled, the strider, the quadcopter and the jet kart,
      each at the keys (the vehicles tour drove them, as keys would, but no hand did).
- [ ] **O, relations players define** (2026-12-04): `3` ties a rope to the raft and it moves with;
      cutting the rope ends it; `Shift+3` unties; a crank powers the lantern.
- [ ] **Q, detail at the viewer's size** (2026-11-29): the tiny among the meadow's blades sees them
      at full height in every ring.

## Island I5, 2026-12-23: what things do with each other

Every one is kept by a test without a window (`docs/ISLAND_WORKS.md`). What a hand at the keys would add:

- [ ] **A shovel in the hand** (`J` to Digger, `Shift+G`, left button): seen before the eyes and from behind
      (`V`), as a person and as a tiny with a tiny shovel; the swing meets the ground where the hole comes.
- [ ] **Take the blade off** (`Shift+F` on the shaft) while someone else watches; put it back.
- [ ] **An engine out of the roadster**, another in, and a drive with each.
- [ ] **A log into the saw bench** by the cart, the wheel in a river; part the shafts halfway (`Shift+3`).
- [ ] **A meadow left alone** for a year of its clock (48 minutes) and looked at each season.
- [ ] **The house with real tools** (`real-tools 1` in the save's rules, `F2`, `F6`), as slow as it is.

## Measured on mains, not on battery

The GTX 1650 is held to 20 W on battery, and every frame rate there is about a third of what it is.

- [ ] **The tiny holds 90 frames a second** on `pond-sketched` (Measures, "Frame rate, tiny"), on
      mains. Q's frame rate was never measured on mains.
