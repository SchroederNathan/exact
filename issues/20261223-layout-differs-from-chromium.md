# Layouts that differ from Chromium by choice

**Status** Open · 2026-12-23

**Systems** Layout (`layout/grid/src/lanes.rs`, `layout/grid/src/lib.rs`)

**Related** LLP 1186

The cold and general solvers agree on each case, and follow the specification where Chromium 156
does not.

- A percentage `left` or `right` of a relatively positioned item in a lane resolves against the lane,
  which is the item's containing block in that axis (CSS Grid 3 §4.4). Chromium resolves it against
  the container's width, but the item's `width` against its lane.
- A percentage padding or height in an item that stretches along its lanes resolves against the
  item's containing block (CSS Box 4 §4, CSS Sizing 3 §5.1). Chromium lays the item out again with
  the item's own size in place of its containing block.
- The static position of an absolute box in an item moves with the item when the item aligns along
  its lanes (CSS Position 3 §4.1). In Chromium it stays where the item was before.
- `auto-fit` keeps the repeated tracks that items can fill (CSS Grid 2 §7.2.3.2). With implicit
  tracks before the first line, Chromium keeps tracks at the end of the repetition instead.
- An item with `justify-self: baseline` in a right-to-left container is measured at its used width
  (CSS Grid 2 §11.5). Chromium measures it at its max-content width.
- Row lanes with `repeat(auto-fill, ...)` rows, inside other row lanes, get their width from the
  number of rows that fit their own row's height, which is definite by then (CSS Grid 2 §6.2, §7.2.3.2).
  Chromium's lanes measure that width as if one repetition fitted, so two 200px texts in two lanes
  are in a box 400px wide. A grid around the same lanes gives 200px in Chromium too.
