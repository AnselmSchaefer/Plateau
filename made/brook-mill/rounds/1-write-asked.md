Make this area: A meadow where the brook turns a small wooden waterwheel beside a miller's hut, and stepping stones the tiny can cross.

This area is the tile at (-4, -5) of a landscape: its corner is at x = -256, z = -320 of the world, and `land()` gives you the landscape about its square, in your own metres (`plateau_sdk::Land`). Its edges are the landscape's: tiles on one landscape meet because each is built on it, not because they are told each other's borders. The law `meets the landscape` holds you to it, every half metre of every edge:

- Stand the ground on `land.height(x, z)`: swell and roughness of your own on it, but within 1.00 m of it at your edges.
- Coat it as `land.cover(x, z)` says at your edges (sand, grass, moss or stone); inside, as you like.
- Carry the landscape's rivers where it puts them: `land.rivers_at(p)` gives what they open, their sand and their water (cut the ground with `open`, then add the sand and the water, as `areas/ground` does). They cross your edges at its level.
- Where the landscape is under the sea (`land.sea`, y = -24.0 m), water at that level.
- Fill the landscape's lakes to their level: union `land.lakes_at(p, ground)` as water with your ground (after cutting its rivers), and keep none of your own swell on a lake's bed and shore (`land.lake_calm(x, z)`), as `areas/ground` does.
- Water of your own (a brook, a pond) must end inside your square: none may reach an edge where the landscape has no river, lake or sea. Places, gates and walls keep clear of rivers' banks and lakes' shores.

The landscape's height every 8 m over your square (x across, z down, metres):

```
         x=0    x=8   x=16   x=24   x=32   x=40   x=48   x=56   x=64
z=0     -1.7   -1.7   -1.7   -1.8   -1.8   -1.9   -1.9   -1.8   -1.8
z=8     -1.7   -1.7   -1.7   -1.7   -1.8   -1.8   -1.8   -1.8   -1.8
z=16    -1.7   -1.7   -1.7   -1.7   -1.8   -1.8   -1.8   -1.8   -1.9
z=24    -1.7   -1.7   -1.7   -1.7   -1.8   -1.8   -1.8   -1.8   -1.9
z=32    -1.8   -1.8   -1.8   -1.8   -1.8   -1.8   -1.8   -1.8   -1.9
z=40    -1.9   -1.9   -1.8   -1.9   -1.9   -1.9   -1.8   -1.8   -1.9
z=48    -1.9   -1.9   -1.9   -1.9   -1.9   -1.9   -1.8   -1.8   -1.8
z=56    -1.9   -1.9   -1.9   -1.9   -1.8   -1.8   -1.8   -1.8   -1.8
z=64    -1.9   -1.9   -1.9   -1.8   -1.8   -1.8   -1.8   -1.7   -1.8
```

Its cover every 8 m (G grass, S sand, M moss, R stone, W the sea or a lake):

```
G G G G G G G G G 
G G G G G G G G G 
G G G G G G G G G 
G G G G G G G G G 
G G G G G G G G G 
G G G G G G G G G 
G G G G G G G G G 
G G G G G G G G G 
G G G G G G G G G 
```

Its rivers through your square (`land.rivers_at` carves them; each point is x, z, and the water's level there):

- a river 4.2 m wide and 0.7 m deep: (56.0, 40.0, -2.74) → (40.0, 47.5, -2.78) → (24.0, 48.5, -2.79) → (8.0, 53.0, -2.82) → (0.0, 53.0, -2.85) → (-16.0, 48.5, -3.08)

No lake of the landscape reaches your square.

Answer with the whole of `area.rs` in one ```rust block.