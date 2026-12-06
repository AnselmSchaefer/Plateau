Make this area: Reeds and rushes along the brook, an otter's holt dug into its bank, and a path of flat stones beside the water.

This area is the tile at (-6, -5) of a landscape: its corner is at x = -384, z = -320 of the world, and `land()` gives you the landscape about its square, in your own metres (`plateau_sdk::Land`). Its edges are the landscape's: tiles on one landscape meet because each is built on it, not because they are told each other's borders. The law `meets the landscape` holds you to it, every half metre of every edge:

- Stand the ground on `land.height(x, z)`: swell and roughness of your own on it, but within 1.00 m of it at your edges.
- Coat it as `land.cover(x, z)` says at your edges (sand, grass, moss or stone); inside, as you like.
- Carry the landscape's rivers where it puts them: `land.rivers_at(p)` gives what they open, their sand and their water (cut the ground with `open`, then add the sand and the water, as `areas/ground` does). They cross your edges at its level.
- Where the landscape is under the sea (`land.sea`, y = -24.0 m), water at that level.
- Fill the landscape's lakes to their level: union `land.lakes_at(p, ground)` as water with your ground (after cutting its rivers), and keep none of your own swell on a lake's bed and shore (`land.lake_calm(x, z)`), as `areas/ground` does.
- Water of your own (a brook, a pond) must end inside your square: none may reach an edge where the landscape has no river, lake or sea. Places, gates and walls keep clear of rivers' banks and lakes' shores.

The landscape's height every 8 m over your square (x across, z down, metres):

```
         x=0    x=8   x=16   x=24   x=32   x=40   x=48   x=56   x=64
z=0     -3.3   -3.1   -2.9   -2.8   -2.7   -2.7   -2.6   -2.5   -2.5
z=8     -3.4   -3.3   -3.1   -3.0   -2.9   -2.9   -2.8   -2.6   -2.5
z=16    -3.6   -3.4   -3.2   -3.1   -3.1   -3.0   -2.9   -2.7   -2.6
z=24    -3.6   -3.5   -3.3   -3.3   -3.2   -3.1   -2.9   -2.8   -2.7
z=32    -3.6   -3.5   -3.4   -3.3   -3.2   -3.1   -3.0   -2.9   -2.7
z=40    -3.6   -3.5   -3.4   -3.3   -3.2   -3.1   -3.0   -2.9   -2.8
z=48    -3.6   -3.5   -3.3   -3.2   -3.1   -3.0   -3.0   -2.9   -2.8
z=56    -3.6   -3.4   -3.3   -3.2   -3.1   -3.0   -2.9   -2.8   -2.7
z=64    -3.6   -3.4   -3.3   -3.2   -3.1   -3.0   -2.9   -2.8   -2.7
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

- a river 4.2 m wide and 0.7 m deep: (72.0, 47.5, -3.66) → (64.0, 45.5, -3.77) → (32.0, 34.5, -4.19) → (24.0, 33.0, -4.28) → (0.0, 39.5, -4.60) → (-8.0, 40.0, -4.68)

No lake of the landscape reaches your square.

Answer with the whole of `area.rs` in one ```rust block.