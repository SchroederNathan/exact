# Two grid-lanes layouts that differ from Chromium in both solvers

**Status** Open · 2026-12-23

**Systems** Layout (`layout/grid/src/lanes.rs`)

**Related** LLP 1186

The cold and general solvers agree on each case. Chromium 156 differs from them.

- [ ] A percentage height of a grid-lanes item resolves against the container's definite height.
  With `display: grid-lanes; height: 100px`, an item with `height: 50%` is 50px tall in Chromium.
  Here the height is automatic, because the stacking axis has no percentage basis.
- [ ] The columns of a grid-lanes container with `direction: rtl` start at its right edge. With 50px
  columns in a 320px container, Chromium puts the first item at x = 270px. Here it is at x = 0.
