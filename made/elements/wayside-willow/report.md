# Judged

Module `5ddf49670fe07207905914e3f6b52fb9cf1ebd602fd5286237fe56b9730f91ea`, 85808 bytes.

A weeping willow planted as a cutting that grows in dry ground just as it does with its foot in water. Every `patience` seconds it grows one stage: first a slender young willow, then a full weeping willow about 3.2 m tall, whose long leafy strands hang almost to the ground and can be walked through. The tiny can climb the trunk of the young and the full willow. Sawn down low, its rooted stump puts up fresh shoots after the next step, wet or dry, and the piece sawn off is only wood.


## Laws

Kept every one.

## Left alone

- 4 left alone in puddles for 10 min, no one by and no two of one seed
- each may grow to 3.85 m tall, 1.95 m out and 0.22 m deep, the size its author gave it; what is solid of it, to 4 m from end to end
- 4 came to "a weeping willow", 3.11 to 3.17 m tall, at rest: it asks for nothing more
- none of them goes on, after at most 2 wakes each
- held as it was while it was paused, and gone without a trace when taken away

In the game, `Shift+0` pauses the one aimed at and lets it go on, and `P`, then `X`, takes it away.

## Tests

### with its foot in water it grows into a young willow, then a weeping willow: kept

- placed: "a cutting", 0.360 m tall
- step 2, 3 s pass: "a young willow", 1.600 m tall
- step 4, 3 s pass: "a weeping willow", 3.145 m tall
- step 6, 6 s pass: "a weeping willow", 3.145 m tall

### sawn low and wet, its stump sprouts and what was cut off is only wood: kept

- placed: "a weeping willow", 3.145 m tall
- step 2, it is sawn through at [0.0, 0.3, 0.0]: "a willow stump" (waits: growth space occupied), 0.300 m tall; piece 1 without life, 3.145 m tall
- step 5, its piece 1 is taken away: "a willow stump", 0.300 m tall; gone
- step 6, 4 s pass: "a sprouting stump", 0.950 m tall; gone

### the young willow sawn down sprouts from its stump while wet: kept

- placed: "a young willow", 1.600 m tall
- step 1, it is sawn through at [0.0, 0.15, 0.0]: "a willow stump" (waits: growth space occupied), 0.150 m tall; piece 1 without life, 1.600 m tall
- step 4, its piece 1 is taken away: "a willow stump", 0.150 m tall; gone
- step 5, 4 s pass: "a sprouting stump", 0.950 m tall; gone

### in dry ground the cutting grows into a young willow, then a weeping willow: kept

- placed: "a cutting", 0.360 m tall
- step 2, 3 s pass: "a young willow", 1.600 m tall
- step 4, 3 s pass: "a weeping willow", 3.145 m tall
- step 6, 6 s pass: "a weeping willow", 3.145 m tall

### a young willow in dry ground grows into a weeping willow: kept

- placed: "a young willow", 1.600 m tall
- step 2, 3 s pass: "a weeping willow", 3.145 m tall

### sawn low in dry ground, its stump sprouts and what was cut off is only wood: kept

- placed: "a weeping willow", 3.145 m tall
- step 1, it is sawn through at [0.0, 0.3, 0.0]: "a willow stump" (waits: growth space occupied), 0.300 m tall; piece 1 without life, 3.145 m tall
- step 4, its piece 1 is taken away: "a willow stump", 0.300 m tall; gone
- step 5, 4 s pass: "a sprouting stump", 0.950 m tall; gone

### the young willow sawn down in dry ground sprouts from its stump: kept

- placed: "a young willow", 1.600 m tall
- step 1, it is sawn through at [0.0, 0.15, 0.0]: "a willow stump" (waits: unsupported attachment), 0.150 m tall; piece 1 without life, 1.600 m tall
- step 4, its piece 1 is taken away: "a willow stump", 0.150 m tall; gone
- step 5, 4 s pass: "a sprouting stump", 0.950 m tall; gone
