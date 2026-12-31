# A weeping willow that loves water. It is planted as a cutting and grows, first into a slender young tree and then into a full willow with long branches hanging almost to the ground, but only while its foot stands in water. In dry ground it waits. If it is sawn down low, its stump sprouts again while it is wet, and what was cut off is only wood. A tiny can climb its trunk.

Keeps everything it is held to, after 5 rounds, 627 s of the writer's, worth $2.69 at the API's prices (estimated, actual billing unknown).

| Round | Asked | Took | At the API's prices | Came |
|---|---|---|---|---|
| 1 | brief | 37 s | $0.74 | no brief: say what it does (`does`) in 1 to 600 bytes |
| 2 | rebrief | 16 s | $0.09 | a brief with 6 tests |
| 3 | write | 299 s | $0.74 | breaks: the test "sawn low and wet, its stump sprouts and what was cut off is only wood", the test "the young willow sawn down sprouts from its stump while wet" |
| 4 | laws | 159 s | $0.66 | breaks: the test "sawn low and wet, its stump sprouts and what was cut off is only wood", the test "the young willow sawn down sprouts from its stump while wet" |
| 5 | laws | 117 s | $0.46 | keeps every law and 6 tests |

## Adapted by hand

2026-12-27, for `plateau:region@0.16.0`: each strand and cluster of leaves says which wood it is fastened in. Its young twigs, which leaves hang from, are solid now, and the full willow keeps them. Its trunks begin in the ground, 19 cm down, not over it, and the hold on them there too (hand test, G31). All else is as the model wrote it (`rounds/`).

2026-12-31, for `plateau:region@0.17.0`: it says that it has nothing in store to bring up young with (`stocked: 0`). The source is now `9c4a79efa10a3937e04a325246d3bc30f6edca33eb6bee46f24b6ba73030ce93`.
