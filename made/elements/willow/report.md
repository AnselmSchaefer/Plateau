# Judged

Module `f38f455f7dd1a1949876ecb12c0b8965c3cf0ccac38b09a167a95a6271f26d54`, 90314 bytes.

A willow cutting planted in the ground. While its foot stands in water it grows one step at a time, first into a slender young willow and then into a full weeping willow about 3.6 m tall. Its long leafy branches hang almost to the ground. You can walk through them; only the wood is solid. In dry ground it waits where it is. If it is sawn down low, its rooted stump puts up fresh shoots once its foot is wet. What was sawn off is only wood. A tiny can climb the trunk of the young willow and the full willow.

- cannot: loves water, as a willow that seeks it out: an element senses water only at its own foot. Once it is placed it takes or pours no water, so it cannot reach toward water nearby or drink a pond lower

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

### in dry ground the cutting waits: kept

- placed: "a cutting" (waits: it grows with its foot in water, and that is dry), 0.360 m tall
- step 2, 12 s pass: "a cutting" (waits: it grows with its foot in water, and that is dry), 0.360 m tall

### with its foot in water it grows into a young willow, then a weeping willow: kept

- placed: "a cutting", 0.360 m tall
- step 2, 3 s pass: "a young willow", 1.656 m tall
- step 4, 3 s pass: "a weeping willow", 3.145 m tall
- step 6, 6 s pass: "a weeping willow", 3.145 m tall

### a young willow in dry ground grows no further: kept

- placed: "a young willow" (waits: it grows with its foot in water, and that is dry), 1.656 m tall
- step 2, 12 s pass: "a young willow" (waits: it grows with its foot in water, and that is dry), 1.656 m tall

### sawn low and wet, its stump sprouts and what was cut off is only wood: kept

- placed: "a weeping willow", 3.145 m tall
- step 2, it is sawn through at [0.0, 0.3, 0.0]: "a willow stump" (waits: Weeping willow lies on it), 0.300 m tall; piece 1 without life, 3.145 m tall
- step 5, its piece 1 is taken away: "a willow stump", 0.300 m tall; gone
- step 6, 4 s pass: "a sprouting stump", 0.950 m tall; gone

### sawn low in dry ground, its stump waits: kept

- placed: "a weeping willow", 3.145 m tall
- step 1, it is sawn through at [0.0, 0.3, 0.0]: "a willow stump" (waits: it grows with its foot in water, and that is dry), 0.300 m tall; piece 1 without life, 3.145 m tall
- step 4, its piece 1 is taken away: "a willow stump" (waits: it grows with its foot in water, and that is dry), 0.300 m tall; gone
- step 5, 4 s pass: "a willow stump" (waits: it grows with its foot in water, and that is dry), 0.300 m tall; gone

### the young willow sawn down sprouts from its stump while wet: kept

- placed: "a young willow", 1.656 m tall
- step 1, it is sawn through at [0.0, 0.15, 0.0]: "a willow stump" (waits: Weeping willow lies on it), 0.150 m tall; piece 1 without life, 1.656 m tall
- step 4, its piece 1 is taken away: "a willow stump", 0.150 m tall; gone
- step 5, 4 s pass: "a sprouting stump", 0.950 m tall; gone
