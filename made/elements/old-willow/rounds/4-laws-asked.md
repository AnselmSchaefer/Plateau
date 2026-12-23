It builds, but it breaks:

- **the test "its trunk can be sawn through and the tree carried off"**: step 5: [0.0, 0.3, 0.0] is open, not solid. What was seen on the way:
  - placed: without life, 6.804 m tall
  - step 1, it is sawn through at [0.0, 0.6, 0.0]: without life, 6.802 m tall; piece 1 without life, 6.804 m tall
  - step 3, its piece 1 is taken away: without life, 6.802 m tall; gone
  - step 4, 5 s pass: without life, 6.802 m tall; gone

Answer with the whole of `element.rs` again, fixed, in one ```rust block.