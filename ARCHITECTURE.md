# Plateau's architecture

How the parts work together, what the words mean, and where each thing lives. The module list
itself is made from the code: [`docs/MODULES.md`](docs/MODULES.md) (each module, what it says it
is, and what it uses). The picture is `docs/architecture.html`. The rules are in `AGENTS.md`; the
plan is `WORLD_PLAN.md`.

## The crates

| Crate | What it is | Knows of |
|---|---|---|
| `sdk/` (`plateau-sdk`) | What an area's, element's, or character's program is written with: `sample` answers, shapes and their sums, noise, `MeshBuilder`/`SceneBuilder`, what it scatters (`Scatter`), what it offers a character (`Seat`, `Control`), what it is made of (`Part`, `drive`), `Character` (`plateau:character@0.3.0`), the deterministic maths. Compiled into each `.wasm` | Nothing of the engine |
| `engine/` (`plateau-engine`) | Everything a world is and does, without a window: modules checked and run in a sandbox, the SDF made into chunks, bodies, player-made characters (`character`), the laws, pictures, and the live world (`live::World`) | The SDK's interfaces (`sdk/wit/region.wit`, `sdk/wit-character/character.wit`), never Bevy |
| `net/` (`plateau-net`) | A shared world over a network: `plateau-server`, which keeps one, a player's side of it (`client::Online`), and `plateau-bot`, a player no one plays | The engine, never Bevy |
| `play/` (`plateau-play`) | The window (Bevy): input, aiming, ghosts, the surface drawn, what changed shown; its own world, or a server's (`shared`) | The engine, `plateau-net` |
| `make/` (`plateau-make`, the `plateau` command) | Claude makes areas, elements, and characters: writes the source, builds it with the SDK, judges it by the laws, pictures it, asks again | The engine (to judge and picture) |
| `inspect/` (`plateau-inspect`, `plateau inspect`) | The inspector: reads what the others write (the code map `inspect/gen.sh` makes, action logs, traces, saves) into SQLite, and says why an object is as it is (`why`), an action's path through the engine (`trace`), what a module owns (`owns`); views on `127.0.0.1` | Nothing of Plateau's: only the files they write |
| `areas/`, `elements/`, `characters/`, `made/` | Hand-written and Claude-made areas, elements, and characters, as source and `.wasm` | The SDK |

## Two layers of geometry

- **The SDF layer** owns what can be carved: terrain, hills, caves, water, rock. An area answers
  `sample(points, size) -> (distance, material, water)`; the engine lays edits (`edit::EditLog`),
  water (`water::WaterLog`) and placed SDF elements over it (`compose::Composed`), in the order
  they were made. Chunks (`chunk`), bodies (`body`), reach (`reach`), the laws and pictures all ask
  the same `Region`, so they all see every change. `distance` is what things meet; `water` is how
  far the water's own shape is, told apart from the bed under it (`0.12.0`), and chunks draw the
  nearer of the two (`Answer::drawn`), so water's top is drawn at its level in coarse voxels. Far
  off, a chunk is asked as the viewer it is for (`chunk::level_size`, up to `FARTHEST`, 160 m), and
  an area draws what holds something up at least a voxel thick (`View::drawn_at_least`; the law
  `nothing_floats_far`).
- **Ground and features** (phase S): a new area is `areas/ground`, rolling ground made from the
  world's seed and where its tile lies (an area in a world is given `[gx, gz]` as its `params`,
  `atlas::tile_params`), so tiles of it meet at every edge without being told each other's. Lakes,
  rivers and hills are placed on it as elements. An element that **opens** (`Region::opens`,
  `plateau:region@0.8.0`) is laid in two steps in `Composed`: the space it opens carved out of what
  is under it, smoothly by its blend, the walls left of what they were; then what it answers added,
  not blended (its water, a sand shore). Where the water stands is measured from the ground when
  it is placed (`World::lay_open`, `World::river_along`); after that it is an ordinary `Place`.
- **The landscape** (phase T) is the world's large shape above its tiles: plains, hills and
  mountains worn by erosion, rivers down to a sea, lakes in its hollows (each at one level, held
  by ground all round its region, a dam raised where it spills), paths and roads from the garden
  (routed by least cost, the ground brought to them; a road over a river on a stone bridge, its
  deck the SDF layer's like the road it carries, the river's banks left their own under it), made
  once from a seed and a shape (a mainland, or an island with the sea all round: `landscape::Shape`)
  (`landscape::Landscape::make`, `plateau landscape`) and saved as hashed data beside the save
  (`landscape <path> sha256 <hex> seed <n> reach <r> shape <name> wild <module>`, made again from
  its seed and shape if the file is missing). A tile is given its part of it, the control points about its square and
  the courses, lakes and ways near it, as pure data (the host's `landscape`; `plateau_sdk::Land`):
  the same spline is read in the SDK and the engine, so two tiles meet without being told each
  other's borders. Every tile no one made is **wilderness**: `areas/ground` made on the landscape
  (`atlas::Wild`, at most `WILD_KEPT` kept), not blended with wilderness beside it; past the chunks,
  `play/far.rs` draws the landscape's own heights kilometres out, and the sea. A tile that reads
  the landscape is held to it at every edge (`laws::meets_the_landscape`): ground, rivers, sea,
  lakes, paths and roads, bridges (the deck, and the river's water under it), cover, no other
  water; in world mode a world with one that does not is not opened.
- **The scene layer** owns what is thin, repeated, built, or moved: grass, reeds, trees, bridges,
  boats, lanterns. Meshes from `MeshBuilder`, instanced; solid ones collide through
  `scene::Combined`. A scene element carved into is **promoted**: its solid meshes become an exact
  SDF (`mesh_sdf::MeshSdf`) so the carve cuts it, and it can still be chopped and carried. It is
  still drawn from its own triangles, not by the terrain's chunks (which leave it out,
  `ComposedLog::without_promoted`): `carved` keeps every triangle away from the carves as made and
  dual-contours only the carved surface, sharp-rimmed, in bark and fresh-cut tints.
- **What is fastened to what** (`fastened`, `plateau:region@0.17.0`): an element's solids that do not
  move are its **body**; every other part of it (moss, leaves, trim, a door's leaf) says at which point
  inside a solid it is fastened, and whether it is stiff, hangs or is moved. A part goes whole with the
  piece that keeps its point, and is gone where that is carved away. What the script moves is a solid
  of its own, carved in its own frame (`PlacedElement::part_edits`, `live::parts`), so a sawn door goes
  on swinging. What hangs is posed as its element lies (`hanging`; only seen). A saw on a limb takes
  off the limb (`limb`, `World::limb_at`), and on a leaf the limb that leaf is on.
- **Scatter** (`scatter`, phase Q) is the scene layer's thin, repeated detail over the ground:
  blades of grass, tufts, moss sprigs, flowers. An area (or a placed landform) declares as data
  what it scatters (`Region::scatter`, `region.wit`'s `scatter`, since `plateau:region@0.3.0`); the
  engine places it chunk by chunk as each chunk is made (`chunk::make_scattered`, `scatter::place`),
  at the viewer's own size whatever the ring (a chunk far off is made for a larger viewer, its
  scatter for the one who sees it), on the surface the chunk found, seeded by place, fewer further
  off (`scatter::thinned`, down a tree of cells so a farther ring keeps a subset of a nearer one's),
  never where a carve dug. `play` draws it in the chunk's own mesh, so it fades with the chunk. Seen
  only: never collided with, carved or saved. The law `rings_agree` finds thin detail left in
  `sample`.

## How a change is made

```
play (input, aim)          engine (live::World)                                play (shown)
──────────────────         ─────────────────────────────────────────────       ─────────────────
key, ray, brush  ──Action──▶ apply ─▶ fall under way finished                   take_changes:
                            ├─ mode & tool (WorldMode, check_carve_brush, can_add) ─▶ Denied / Shrunk
                            ├─ rule book (rules::RuleBook) ─▶ Denied           ├─ SDF snapshot +
                            ├─ the change (edit, place, cut, carry, steer, move)│  Invalidation ─▶ chunks
                            ├─ material economy (Inventory yield/consume)      ├─ LayerChange ─▶ scene meshes
                            ├─ what follows (promotion, water, buoyancy)       └─ words ─▶ HUD
                            ├─ support (live::falls): mended, come apart, fallen
                            ├─ the graph (derived_from, rests_on, owned_by, attached_to, fills, carved_into, flooded_by, uprooted, and kinds modules declare)
                            ├─ commit: a new ComposedLog snapshot
                            ├─ history (undo/redo per player, with graph & inventory deltas)
                            └─ action log line (--log) ─▶ Outcome
```

- Everything a save keeps changes only through `World::apply`; `play` asks and shows. What is only
  seen (a fall under way, bobbing, a rider pressing a boat down) is shown between actions
  (`World::tick_falling`, `World::animate`) and moves nothing saved, so a log replays
  (`live::replay`) onto the save it began from. One action's changes (a cut, then what came apart
  and fell) are undone and redone together (`WorldAction::Many`).
- **The world graph** (`graph::Graph`, kept by `live::relations`): typed relations between
  elements, the terrain and players, in an ordered map. A cut makes two new pieces, each
  `derived_from` the original along its side of the cut and `owned_by` the original's owner (not
  the cutter); `Place`, `Drop` and a cut piece's landing write `rests_on` from real contacts
  (`World::contacts_at`: the element's solid points touching something from above, within 5 % of
  the smaller one's size). A fitted `Place` (given where its opening was measured) `fills` and is
  `attached_to` what the opening is in (`World::host_at`: what is solid just behind its wall); a
  terrain carve is `carved_into` the terrain and the elements it cuts; a water body is
  `flooded_by` the carves it came in through. Each action's `GraphDelta` is in its `Summary` and
  kept with its undo. The rule book asks the graph who owns what. Its laws (`laws::world_graph`)
  are kept by every test world.
- **Relations players define** (`live::declared`; phase O): beside the engine's kinds, a world
  holds kinds declared by element modules (`plateau:region@0.6.0`'s `declares`, named
  `module/name`: `rope/tether`, `crank/powers`) or its rule book (`world/name`), each a
  `graph::Declaration` of properties, not code: its ends' sorts, its cardinality, whether it holds
  up or moves with its `to`, whether acyclic, what a cut, a removal or a move does to it, how many
  numbers it carries. `Action::Relate` and `Action::Unrelate` write and end them, checked by
  `Graph::admits` and capped; the engine handles every kind by its properties alone (support asks
  `Graph::holds_up`, the one move's `riders_of` asks `Graph::moves_with`, cuts ask
  `carry_declared_through_cut`, removals `Graph::leaving`). Saved as `relkind` records before the
  `rel` records; each element is shown the relations it is in (`host.relations`). No declared kind
  is an engine kind (`laws::declared_relations_hold`). An element writes relations of its own
  module's kinds itself (`0.7.0`'s `relate` and `unrelate` commands, `@` for whoever asked), checked
  as that player's actions (`DeclaredState::ask_ties`). A `moves_with` kind with a `length` is a
  tether: slack, its `from` stays; taut, it is drawn after its `to` (`Action::Draw` when the `to` is
  a character: a sled after whoever holds its lead). The rule book's `grant <kind>` lets whoever an
  element is tied to by that kind act on it as its owner may (`rules::Given`).
- **Support and falling** (`live::falls`, with the arithmetic in `support`): an action notes what
  it shook (carved, cut, moved or took away from under something), and `settle_support` runs after
  it, in rounds. Loose elements the world changed under rest on what they now touch. An element
  carved or cut is made into cells in its own frame (about 48 along its longest side, from the SDF
  the world has of it); a part no longer joined to what holds it up comes away along a plane
  between them — or, where no single plane parts them (a ring cut round an island, an interlocking
  joint), by complementary box-carve masks in each piece's `local_edits` (`support::mask_boxes`,
  recorded as `derived_from ... split`, with non-solid trim and lights culled to match) — as two
  new pieces `derived_from` it; where a carve left a cross-section that cannot hold the mass above
  it (overhanging it by more than a quarter of its width), it breaks there.
  Then every loose element that nothing bears, and every piece that may not stand, falls: straight
  down to the first thing beneath, then over the edge its centre of mass overhangs, turning until it
  meets something, against the terrain and every other element. A touch bears it only from below, on
  a face no steeper than 60 degrees that it would come into, let down, and only if what it touches stands *without it*
  (`borne_without`): two pieces holding each other up do not, nor does someone standing on it. Wedged is only what is
  held from two sides: what lies against one steep face goes off it. Two halves that stop each other as they tip give way, each as far as it needs. Water
  bears what is in it: all of it (it floats), or its share while the ground bears the rest
  (`live::afloat`). What would stop its fall but does not stand without it is taken along. What
  rested on it is asked next, and what leaned on a thing as soon as it is picked up. What is mounted on it stays so and goes along. A thing only
  *placed* stays as placed until something near it changes. The laws over it: `none_unsupported` and
  `nothing_falls_further` (`laws`), asked in `engine/tests/holds.rs` and `machines.rs`. At most `World::fall_limit` falls an action (`FALL_LIMIT`, 24); what is left falls
  with the next action. One element falls, or runs out of budget falling, at most `MOST_FALLS_OF_ONE`
  times by one change, however often it settles further (`Action::Settle`), falls that bring it lower not
  counted, and then stays. A chop (`K`) is a cut and a push the way the player faces: no scripted
  topple.
- **Whether it fits** is asked before anything changes, of the thing as it will be, where it will be: the
  nearest place it is whole in and in nothing solid, with a free way there, or why there is none. Of a
  body that is to grow or become a character: `Body::room_for` (no sizes in between: the size asked for,
  or the one it had). Of a thing set down: `World::place_to_set_down` (`live::setting`), which the window
  asks for the ghost, too. The law over all of it: `engine/tests/fits.rs`.
- **One way things move** (`live::moves`, phase P): every solid that moves goes through
  `World::move_solid` — a script's `SetTransform` of a solid (an area's raft), a boat paddled, and
  what rides either. It is swept from where it is toward where it is asked against everything solid
  (`World::solid_distances`: the terrain without water, SDF elements, placed elements' exact solids,
  the areas' own solids, a body in the way) and stops at first contact; what gives way (water,
  leaves) is no obstacle. What stands on it (a body) and what rests on it alone (`rests_on`,
  through the graph) go with it, each swept in its turn; what is stopped is left and settles. The
  areas' and elements' scripts run on the world's clock (`World::tick`, `TICK_HZ`); what they ask
  of a solid within its band about where it rests is only shown (`LiveInstance::shown`), beyond it
  it is an `Action::Move`, logged, so a ride replays without the script. A moved area object's place
  is saved (`object` records).
- **Durable lives** (`live::lives`, `wasm::life`, I1). An element opts in by declaring
  forms. The host gives it a fresh guest for each event and checks the new record
  before replacing the old one. An immersion subscription watches a local wet
  probe. A move or a nearby field change queues a comparison with its saved
  reading. Each placement has one queue entry for the earlier of its water
  check and wake, ordered by deadline, placement ID and sequence. The queue
  indexes the earliest entry for each owner. At most eight per owner and
  sixteen total run each tick. A deferred
  wake keeps its key, even across a transfer or restart. The graph and saved
  records suffice to rebuild the queue. Solo logs record `Advance` before ordinary
  script effects. Session logs use `Tick`. Both advance the same queue one tick at a time.
  A switched light uses the same transition for a wake and a player press. The
  engine checks the switch in the live scene and validates the debit, deadline
  and local light before committing. See [ISLAND_PLAN.md](ISLAND_PLAN.md).
- **Young and what a wake is told** (`live::births`, `live::senses`; I5): a proposal's births wait in
  their parent's record and are brought up at most four a tick, oldest first, or refused and given back.
  Season, light, warmth, damp and kin are read at the wake from what the world keeps, and never saved.
- **What things are to work with** (`gear`, `live::hands`, `live::fitted`, `live::tools`; I5,
  [how it works together](docs/ISLAND_ECOSYSTEM.md)): an element says its grips, wears, edges, sockets,
  plugs, shafts, wheel, engine and mills. A fitted piece is a mount of the engine's own kind
  (`engine/fitted`), so holding, falling, cutting and riding have one rule for all that is fastened.
  `Use` is one stroke of an edge; on the ground it is labour at a step of the holder's own design.
- **What goes by itself** (`live::works`, `live::fire`; I5): saws, fires and births are one action of the
  clock's, `Works`, logged only when something came of it and no one's to undo. What a thing has been
  through (worn, burnt, wet, its fuel, a cut half made) is its `Condition`, saved apart from its placement.
- **Building by a design** (`blueprint`, `live::projects`; I1, I4; the [house trial](docs/ISLAND_HOUSE.md)).
  A blueprint is data: steps in whole millimetres from an origin (survey, dig, put down, place, fit,
  build another by its hash) and what must be so at the end. `blueprint::estimate` builds it on a copy
  of the world as the player's own actions, and answers with a `Plan` that pins every operation and its
  price, and with what is wrong. `StartProject` begins the approved plan for its owner at a site;
  `BuildStep` checks the next step and runs the normal sculpt or placement path, or finds the step done
  by hand (`found`); `ReviseProject` agrees anew to what is left when the site has changed, and
  `CancelProject` gives it up. `TakeDown` takes a project's steps back from the last on, each as its
  receipt says, also after a restart, and returns what they cost (`live::taken`); the project then
  begins again from there, is over, or goes on by another plan (`Then`). `blueprint::change` works that
  plan out for another design of the same building: what differs, and what rests on it, is taken down,
  and the rest stays as done. `ghost::of` makes the shapes of a design to be seen before any of it is
  built. A receipt joins its operation's undo entry. Spent costs and what is held
  follow from the completed prefix. Where material is counted, the plan's timber and stone are taken out
  of the owner's pack as they are put to it (`World::supplied`), and what is not spent goes back. A placement's receipt names its element ID, and the live graph
  records the actual connections. `blueprint::capture` goes the other way: what a player built by hand in
  a box of the world, as a design without who or where they were. `make/src/design.rs` has a model draw
  one up for a site, first roughly for the player to agree to, then exactly, and otherwise in their words;
  what they asked is kept beside it (`asked`), where the window finds it. Building it asks no model.
- **Another version of one thing** (`live::upgrade`, I4). `Action::Upgrade` gives one placement of the
  actor's, or the character they are, another version of its module, by the hashes of both.
  `World::try_upgrade` works the whole of it out first and changes nothing. A version with the same
  solids keeps the carving, cuts and ties made of the old ones; one of another shape is let in only
  where nothing was made of the old. A life is carried by its form's ID, its stock and its room never
  more than they were; a thing without one begins it then. What cannot be carried over refuses the
  upgrade. Undo puts the earlier version back where the thing is by then. `revision::propose` puts
  before the owner what the version changes, told from both modules' bytes, its tests (`trial`) and
  the upgrade made, watched, undone and redone on a copy of the world.
- **Making one from words** (`make/src/workshop.rs`; ISLAND_PLAN.md, I4): the writer is asked for a
  brief first (`brief`): what it will do, what of the request nothing here can, and tests. Whoever
  asked changes and agrees to it, and the writer cannot change it after. Then its source is compiled
  (`compile`: with an empty environment, bounded, and refused if any file but its own was read) and
  judged by the laws, the brief's names and the tests. What broke goes back with what was seen step by
  step (`trial::Tried`), at most three times. A draft that never keeps it stays in its folder without
  a module, so nothing can place or publish it. `trial::run` tries each test in the same new world;
  `trial::stands` sets the thing out in one like it for `plateau-play --trial`.
- **Bodies of parts** (`live::vehicles`, with the arithmetic in `vehicle`; phase N): an element
  that says what it is made of (`Region::parts`: wheels, hulls, paddles, propellers, wings, rotors,
  sails, legs, jets, motors) is a rigid body the world steps at its clock (`Action::Drive { ticks }`,
  asked by `World::tick`, logged), within `DRIVE_BUDGET` an action. No force but gravity, contact,
  what it is in and what its parts make, each part only in its own medium: a wheel pushes where it
  touches solid ground, as its grip allows; a hull floats it as it displaces; a propeller pushes as
  the medium's density lets it; a wing lifts moving through air or cloud. Its points touch the
  world through `solid_distances` (distances divided by how fast they grow, as an area's may be
  short), a step that would leave a point deeper in a solid than `PEN_MOST` of its size is not
  taken, and what rides it goes with it (`carry_along`). Its control works its parts
  (`Command::Drive`); with no one at it, it is parked. Still, it sleeps. Its footing is `Body`: not
  support's and falling's, nor the old buoyancy's. The rule book sets strengths (`Strengths`:
  gravity, wind, grip, lift), never laws. Laws: `moved_by_parts` (it gains no energy its parts and
  medium did not give it) and `bodies_clear` (kept by every world).
- **Many players in one world** (`live::shared`; R1): every action names its player
  (`Actor { id, body }`), and a player is in the world from their first action (`Action::Join`)
  until `Action::Depart`. Their body is kept in `World::players`. Bodies are solid to each other
  (`World::walking`) and to everything that moves: a mover that meets a player stops at them, and
  nothing pushes a player. What the world does to a body (carried by what it stands on, moved
  with a seat) is handed back with `World::take_moved`. Each player carries at most one element
  (`World::held`, by player) and works their own controls; a `Drive` works every player's.
  Undo and redo are per player: each change keeps its `author`, and a player's undo takes back
  their own last change, wherever it falls among others'. A terrain stroke taken out of the
  middle renumbers every edit index named after it. An undo is refused while another player
  carries one of its elements, is related to it, or made a later change whose reach (its
  elements, its boxes) meets it. A world played alone (at most one player in it) is its player's.
  Scripts see every player near (`0.12.0`, R2): `tick` and `interact` are given at most
  `MOST_NEAR` players, nearest first, in the script's own frame (`nearest`, `Seen`), `interact`
  also who pressed; a control is told how fast what it works turns (`PlayerState::spin`).
  Shared, land no one claimed is the **wilderness tier**: `RolePolicy::wilderness()` allows
  going, working, placing within `WILD_QUOTA`, and cutting or carrying one's own. It allows no
  sculpting, no water change, no landform placed, and nothing placed in a route's clear volume:
  a river's channel up to `ROWER_HEADROOM` over its water, or a path or road up to
  `HEAD_HEIGHT` over it (`World::blocks_route`). A player who departs has what they carry put
  down where they stand, where it falls; what they own stays theirs.
- **A shared world** (`session`; R3): a `Session` puts what every player asks
  in one order and answers each `Submission` with a `Line` (its number, who, what, what came of it);
  every `Replica` applies the same lines in that order and so holds the same world. Only actions
  travel. The session owns the clock: `Action::Tick` runs the scripts, steps the bodies of parts and
  draws what is tied, on every replica alike (`live::clock`); `Walk` says where a player is and what
  they look at, `Press` is `F` with the scripts' answer part of it. A replica makes its own player's
  change at once and takes it back if the session's next lines are not what it guessed:
  `World::state` and `World::restore` (`live::state`), which make again only what differs. Actions
  that run scripts are not guessed (`Action::is_guessed`): a script's memory cannot be taken back.
  Every line's outcome is compared, and every `HASH_EVERY` lines the whole world's hash
  (`World::hash`); what differs is told by `World::unlike`. A player joins from a `Checkpoint` (a
  sealed save, what a save does not keep, the history, every script's memory) and the lines since.
  What a window shows of a replica (bobbing, a topple) is laid to rest before each line, so a world
  looked at is the same world as one that is not.
- **Over a network** (`net/`; R5): the server holds the `Session`, each window and bot a `Replica`;
  JSON lines over a WebSocket between them, read and written on threads of their own. One who comes in
  is told the world's files by path and hash, fetches those it lacks, and plays from a copy laid out
  by hash (`files::Cache`), as the server does, so a module built again changes nothing under a running
  world. Both sides must be built from the same engine source (`build.rs` hashes it). A name belongs to
  whoever came with it first (a key made from the player's own secret). A lost connection is
  sought again and goes on where it was (`Session::resume`); after 30 s its player leaves the world.
  No one slows the rest: a queue for each player, served in turn (so many asks a second, and a share of
  the server's time), and a limit on what each one's scripts run a tick
  (`wasm::FUEL_PER_PLAYER_TICK`, those waiting taking turns). Where a player says they walked is checked
  (`pace`: how far in how long, and not through a wall), and they are held back where they could not.
- **Building side by side** (R6): a player may hold a plot while they build (`live::stakes`,
  `Action::Stake`, `Unstake`, `Welcome`): part of the world (its hash, its checkpoint), no part of a
  save; every change asks it (`staked_off…`) besides the rule book, and it only ever refuses. What
  players show each other (tool, brush, preview, what is carried) and say is not the world's: it goes by
  the server beside the lines (`net::shows`), the latest only, and `play::beside` draws it.
- **What a window may do in a shared world** (`play`, `shared::Held`): change it only by
  `Online::act`, and take its lines by `Online::poll`; anything else that changes what `World::hash`
  covers takes it apart from the server's. Looking does not (`set_view`, `animate_for`). What the lines
  moved is drawn going there between them, and falls are drawn by the window (`scene::Paced`).
- **A site's neighbourhood** (`World::neighbourhood`, `live::near`): what a measured site is in and
  who owns it, what that was cut from, carves and water there, what already fills it, and the
  elements near by, in words, saved in the `.site` file (`near` lines) and given to Claude in
  `describe_for_prompt`. `play`'s `I` fills it; `make --place` places through `World::apply`.
- `--log actions.jsonl` writes every action and what came of it; `--trace trace.json` writes the
  engine's spans for the Perfetto UI. An action's `apply` span names its line of the log (`seq`), and
  its stages are spans of their own (`tool`, `rules`, `edit_log`, `promote`, `water`, `commit`,
  `support`; a chunk's `chunk_sample`, `chunk_mesh`, `chunk_shade`, …), so the inspector reads a log
  and a trace together. `inspect/showcase/` keeps the showcase's saves, log and trace
  (`engine/tests/showcase.rs`): `plateau inspect gen`, then `plateau inspect load --code
  target/inspect/codemap.json --dir inspect/showcase`, then `plateau inspect why 3` or `serve`.

## Invariants (from `AGENTS.md`)

- **Sandbox**: areas and elements are single `.wasm` modules with no host capability but their seed;
  checked on every load (`check`), run with fuel and memory caps (`wasm`), their outputs capped.
- **Determinism**: the same inputs give the same bits on every machine. Areas use the SDK's maths;
  the engine uses `math` (no platform maths library outside `picture`, enforced by a test; `least` and
  `most` for `min` and `max`, which differ between machines in the sign of nought, enforced by
  `engine/clippy.toml`); recorded sessions come to the same on x86 and ARM, optimized or not
  (`engine/tests/machines.rs`, run on each by `.github/workflows/machines.yml`); saves name
  modules by hash (`modules`); chunk hashes are kept (`laws`, `areas/*/hashes.txt`).
- **No Bevy in the engine.**

## Words

| Word | Meaning | Where |
|---|---|---|
| Area | A 64 m square of world: one `.wasm` module answering `sample` and `describe` | `sdk`, `engine::wasm` |
| Atlas | Areas side by side, their borders matched | `engine::atlas` |
| Size | The player's height: tiny 1.7 cm, person 1.7 m, or between | `engine::SIZES` |
| Sample | An area's answer at a point for a viewer of a size: distance to the surface, material, and how far the water's own shape is | `Region::sample`, `Answer` |
| Drawn | What a chunk draws at a corner: the nearer of what is met and the water's top (`0.12.0`) | `Answer::drawn` |
| Chunk | A cube of surface made by surface nets, at a level of detail for the viewer | `engine::chunk`, `rings` |
| Edit, stamp | One brush stroke: add or carve a shape, made at the player's size (`stamp_size`), recording the `tool` that made it | `engine::edit` |
| Strata | Layering materials by depth below the local surface (`strata(depth, &[(Material, thickness)])`) so surface coats (`Grass`, `Moss`, `Leaf`) give way to subsoil and core material (`laws::materials_go_down`) | `plateau_sdk::strata`, `laws::materials_go_down` |
| World mode, inventory | `WorldMode::World` (tools gated, no wall repainting on carves, carving yields volume × density kg into per-player `Inventory`, adding consumes it, carrying weight counts it) vs `WorldMode::Workshop` (free sandbox) | `physics::WorldMode`, `physics::Inventory` |
| Element | A standalone `.wasm` placed onto any area: an SDF landform or a procedural scene | `engine::compose` |
| Gallery, entry | What was made, kept by the SHA-256 of its module in `catalog/<sha256>/`: its bytes, source, pictures and a manifest that keeps its author's words (revised in place, older revisions kept) apart from what was observed of its bytes; found through an index made from the entries alone; a save's module whose folder moved or changed is read from the entry with its recorded hash | `engine::gallery`, `modules::exact_bytes`, `make/src/gallery.rs` |
| Brief | What a thing is to do, agreed before it is written: its params, forms and tests, and what of the request cannot be. It is `brief.json` and `tests.json` in the made folder, and the module is held to it | `make/src/brief.rs`, `make/src/workshop.rs` |
| Test, case | What an entry's author says it does, as data that is run: a site, steps taken there and what must then be so. A remix is held to its parent's tests too, unless it names one and says why not | `engine::trial`, `revision::inherit`, `tests.json` |
| Trial | A thing just made, set out in a world no other knows of: tried by its tests, or walked about with the clock to stop and hurry | `engine::trial`, `play/src/trial.rs` |
| Upgrade | One thing given another version of its module, made from the one it is; every other thing keeps its own | `live::upgrade`, `engine::revision`, `play/src/refine.rs` |
| Blueprint, project | How something is built, as steps from a site's origin, kept in the Gallery by its hash; and one being built somewhere: its approved plan, whose it is, and a receipt for each step done | `engine::blueprint`, `live::projects`, `make/src/blueprint.rs`, `make/src/design.rs`, `play/src/build.rs` |
| Ground | The area a new world is made of: rolling ground from the seed and the tile's place, grass over soil over stone | `areas/ground` |
| Landscape, window | The world's large shape over many tiles, made from a seed and saved as hashed data; a tile's window is the part about its square it is given (`land()`) | `engine::landscape`, `plateau_sdk::Land` |
| Course, channel | A line of the landscape (a river: points, width, depth, bank, a falling level) carried across tiles; carved by `plateau_sdk::Channel`, as `elements/river` is | `landscape::Course`, `plateau_sdk::Channel` |
| Wilderness | Every tile of a world on a landscape that no one made: the ground made on the landscape, made when asked and let go | `atlas::Wild`, `areas/ground` |
| Join, meets the landscape | What crosses from a tile to the next is the landscape's: the law every tile that reads it keeps at every edge (ground, rivers, sea, cover, no other water); refused in world mode; where it breaks is posted in the window (tiles made before the landscape too, blended, never refused) | `laws::meets_the_landscape`, `laws::joins_broken`, `World::broken_joins`, `play/src/joins.rs` |
| Feature, opens | An element laid on the ground and taken away again (a lake, a river, a hill); one that opens carves the space it opens before adding what it answers | `Region::opens`, `live::features` |
| Placed element | An element in a world: module, seed, transform, scale, cut planes, its own edits | `compose::PlacedElement` |
| After-edits | How many edits existed when an element was placed: edits before it are under it, after it cut it | `PlacedElement::after_edits` |
| Promoted | A scene element turned to an exact SDF by the first carve into it | `mesh_sdf`, `PlacedElement::promoted` |
| Fastened, body | Where a part of an element that is not of its body (its solids that do not move) is held, and how: stiff, hanging or moving | `sdk::Fastening`, `engine::fastened` |
| Carved mesh | How a promoted element is drawn: its own triangles, remade only about its carves | `carved::Carver`, `ElementRuntime::drawn_scene_of` |
| Macro proxy | A promoted element's mesh kept in collisions for viewers far larger than it (whose coarse SDF skips it) | `compose::PROMOTED_SDF_MAX_SIZE_RATIO` |
| Clip | A plane an element was chopped along: a piece is its scene clipped and capped | `cut::ClipPlane` |
| Water body, basin | Engine-owned water flooding a carve that opens onto it, at its level | `engine::water` |
| Rule book | Who may do what where, up to which size | `engine::rules` |
| Tool | What the player holds; each carves, adds, and cuts its own materials, checked over the whole `5×5×5` brush volume (`check_carve_brush`) | `physics::Tool`, `physics::check_carve_brush` |
| Site, cavity, opening | A place measured at the player's size; an opening's rim, outline, depth, floor | `engine::site` |
| Fit | Whether an element meets its site (rim fit, ground fit), and where it goes to | `engine::fit` |
| Law | A property every area must keep, searched for, never assumed (sizes agree, gates are real, …) | `engine::laws` |
| World save | `plateau-world 17`: clock and wake sequence (`clock`), durable element records with when each life and its form began, a growing body's room and when it was paused (`life`), construction plans and receipts (`project`), mode, tiles, module hashes, rules (tiles' and plots' named `role`s and a tile's own ` mode`, the world's `cap`, `claims`, `lapse`, `notice-for`, `wild`, `grow`, `growth-room` and `claim-cost`, capability `caps`, and `strengths`), bodies moving (`body`), water, edits (with `tool`), elements (`locked` if their owner locked them, `clip-at` to limit a cut to earlier instances, `el-sdf` with `cut` to split earlier additions in edit order, `el-part` for a stroke on a part its script moves), declared kinds (`relkind`), relations (`rel`), player inventories (`inv`), areas' objects moved (`object`), active player characters (`character`), notices given (`notice`), things sent back to their owners (`returned`), when claimed tiles lapse (`lapse-left`), how long each has played (`played`), the plots players hold, for a while or for good (`stake`), and where each player last stood (`stood`) | `edit::WorldSave`, `modules` |
| Declared kind | A kind of relation a module (`rope/tether`) or the rule book (`world/...`) declares: properties the engine keeps (ends, cardinality, holds up, moves with, acyclic, on cut, on removal, on move, numbers), never code | `graph::Declaration`, `live::declared` |
| World graph, relation | What each element was cut from (`derived_from`), rests on (`rests_on`), is owned by (`owned_by`), is attached to (`attached_to`) and fills (`fills`); what each carve cut (`carved_into`) and let water into (`flooded_by`); which elements lost their roots (`uprooted`); which character each player plays as (`plays_as`) | `engine::graph` |
| Host | What an opening is in: the terrain or an element, solid just behind its wall | `World::host_at` |
| Neighbourhood | A site's surroundings in the world, in words, for Claude | `live::near`, `SiteContext::near` |
| Footing | How an element is held up: ground (an SDF landform), rooted, afloat, carried, a body of parts (by its own physics), or loose (resting on something) | `live::relations::Footing` |
| Contact | An element's solid touching something from above, within 5 % of the smaller one's size (a field only where the point, let down that far, is in it): what `rests_on` is made of. A carved element touches with its cells, not its meshes | `World::contacts_at` |
| Uprooted | Rooted by its shape, but no cell of it touches the terrain any more (dug round, carved away): loose, and its pieces too | `graph::Kind::Uprooted` |
| Grounded | Held up by what reaches the ground: ground, rooted, afloat, carried, or resting on or attached to the terrain or something grounded | `World::grounded` |
| Support check | What runs after an action: rests mended, parts come away, cross-sections break, what is not grounded falls | `live::falls` |
| Cells | An element's solid sampled on a grid in its own frame, to find its parts, its centre of mass and what it falls with | `support::Grid` |
| Part, come apart | Cells joined face to face; a part not joined to what holds the element up is split off along a plane between them (`support::separating_plane`), or by complementary box-carve masks (`support::mask_boxes`, `derived_from ... split`) when no plane parts them | `support::separating_plane`, `support::mask_boxes` |
| Section, grip | A level cross-section a carve reached; it holds the mass above it while that overhangs it by at most a quarter of its width (`SECTION_GRIP`) | `support::overhang` |
| Fall, tip | Dropping straight down to what is beneath, and turning over the edge a centre of mass overhangs, against everything but itself | `live::falls` |
| Fall limit | The most falls one action sets off; the rest fall with the next | `World::fall_limit` |
| Piece, original | The two elements a cut makes, and the element they were cut from (gone, its id kept) | `live::objects`, `graph` |
| Action, outcome | A change asked of the live world, and what came of it | `live::action` |
| Action log | `plateau-log 2`: one JSON line an action | `live::log` |
| Trace, span | The engine's spans, as Chrome trace events: an action's `apply` (naming its log line, `seq`), the stages inside it, and the chunks made after it | `live::action`, `chunk` |
| Inspector, code map | What reads the code map, logs, traces and saves and says why the world is as it is; the code map made from the code by `inspect/gen.sh` | `inspect` |
| Changes | What the window must show after actions: SDF snapshots, layers, words | `live::Changes` |
| Scatter, kind | A thin repeated thing an area or landform scatters over its surface (a mesh, a density, the materials and slopes it grows on, the viewers it is for); placed by the engine per chunk at the viewer's own size, seen only | `scatter`, `Scatter`, `Region::scatter` |
| Thinned | How much fewer of a kind a ring of chunks holds than all: none out to `FULL_HEIGHTS` of the viewer (or the thing), then about an eighth each time the ring's distance doubles | `scatter::thinned` |
| Ring | The chunks of one level about a viewer: a block six chunks wide, less the finer level's block within it; each ring further off is made for a viewer twice as tall | `rings` |
| Player, body in the world | Who acts (`Actor::id`) and their body as the world keeps it (`World::players`): solid to others and to what moves, pushed by nothing; joined by acting, left with `Action::Depart` | `live::shared` |
| Wilderness tier, route | Land no one claimed in a world several play in: go, work, place within `WILD_QUOTA`, take up one's own; no sculpting, no water, nothing placed in a route's clear volume (a river's channel, a path's or road's width) | `rules::RolePolicy::wilderness`, `World::in_wilderness`, `World::blocks_route` |
| Author, reach | Who made a change (only they undo it), and what it touched (its elements and boxes); an undo is refused while another's later change meets its reach | `live::history::Done`, `live::Reach` |
| Session, line, submission | Who orders a shared world; one action of it in its place, with what came of it; what a player asks of it | `session` |
| Replica, guess | A player's copy of a shared world; their own change made in it before the session answers, taken back if it came otherwise | `session::Replica`, `Action::is_guessed` |
| State, checkpoint | Everything a world knows between two actions, to put it back to; the same as data with every script's memory, to begin another copy from | `live::State`, `live::Checkpoint` |
| Plot held, stake | The ground a player keeps others from changing while they build, until ten minutes after they last did (a rule book's `Plot` is kept for good) | `live::Stake` |
| Carried | How far the world has carried a player who stands on what moves, in all: a client's word of where they are is corrected by what came since | `live::Carried` |
| Gaze, told | What a player looks at, as scripts are told it; what a script did to a player, for their own window to do | `live::Gaze`, `live::Told` |
| Move, mover | A solid swept from where it is toward where it is asked, stopped at first contact (`World::move_solid`); a placed element, or a scene's solid object | `live::moves`, `live::Mover` |
| Area object | A dynamic solid instance of an area's own scene (the pond's raft): a node of the graph (`obj:0:100`), moved only by the world, saved where it rests | `graph::Node::Object`, `live::moves` |
| Rider | What goes with a mover: a body standing on it, and the elements resting on it alone (or on another rider) | `World::standing_on`, `riders_of` |
| Band | How far a script may ask a solid from where it rests and be only shown (bobbing, rocking), not moved | `live::moves::within_band`, `LiveInstance::shown` |
| World's clock | The fixed rate the world runs scripts at (`TICK_HZ`), at most `TICKS_PER_FRAME` a frame; their time is the world's | `World::tick`, `World::clock` |
| Gives way | What a moving solid passes through rather than stops at: water, leaves | `live::moves::gives_way` |
| Ride | A rider carried by one mover over consecutive moves, told by the inspector as one history | `inspect::history::rides` |
| Character | A player-made `.wasm` module (`plateau:character@0.3.0`) returning bounded body (a jointed mesh), capabilities, and abilities; adopted through `Action::Become` and left through `Action::Unbecome`, held to the `CapabilityCaps` of the tile its body stands in, saved with its SHA-256 hash | `engine::character`, `live::characters` |
| Affordances, seat, control | What an element offers a character (`plateau:region@0.4.0`): seats it fits and controls it works (axes, buttons, from a seat or a handle); matched by `Sit`, `Work`, `Leave`, kept as `seated_in` / `works`; a worked element asks to be moved (`propel`) and jolts who sits in it (`jolt`) | `engine::live::seats`, `Affordances` |
| Pose, sheet | How a figure holds itself from moment to moment (each joint's turn as it stands, walks, runs, jumps, sits), shared by `play` and the character sheet drawn on the CPU (`plateau look-character`) | `engine::pose`, `engine::gait`, `engine::look` |
| Part, medium | What an element is made of that moves it (`plateau:region@0.5.0`'s `part`: a wheel, hull, paddle, propeller, wing, rotor, sail, leg, jet, or a motor driving others), each pushing only in the medium it is in: air, water, cloud (a solid is no medium) | `vehicle`, `PartSpec`, `vehicle::Medium` |
| Body of parts, drive | An element with parts, stepped by the world as a rigid body at its clock (`Action::Drive`), asleep when still; its control asks its parts (`Command::Drive`) | `live::vehicles`, `Vehicle` |
| Cloud, mist | Materials that are not solid (`Material::Cloud`, `Material::Mist`, since `0.5.0`): what moves passes through them, slowed more than in air; nothing stands or rests on them | `Material::is_solid`, `elements/cloud` |
| Strengths | The rule book's physics, the world's and a tile's own: gravity, wind, grip, lift ("no flying here" is lift at nought) | `rules::Strengths`, `RuleBook::strengths_at` |
