It builds, but it breaks these laws:

- **materials go down**: materials do not go down: at (47.43, -3.24, 29.41) (30.0 cm inside the grass surface at (47.51, -2.96, 29.47)), the material is still grass (2 of 410 solid surfaces failed; seed 1). Thin surface coats (grass, moss, leaf) must give way to subsoil or core material (soil, mud, sand, stone, wood) with depth; layer materials with `strata(depth, &[(Material::Grass, 0.08), (Material::Soil, 0.7), (Material::Stone, 0.0)])`.
- **meets the landscape**: along the east edge (x = 64), 12 of 95 dry stations are not of the landscape's cover (at z = 54.5 m, the landscape covers it with grass, this tile with mud). Coat the ground as `land().cover` says.
- **gates are real**: a gate is not real: "the otter's holt in the bank", meant for a tiny person, is not reached by them from the start, even changing size on the way: out from it, there are 43841 places a tiny person can stand, and none of them is one a person can come to, shrink and walk from: the way in is shut.

Answer with the whole of `area.rs` again, fixed, in one ```rust block. Keep what is right; change what the laws found.