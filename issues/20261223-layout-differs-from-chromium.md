# Layouts that differ from Chromium by choice

**Status** Open · 2026-12-23

**Systems** Layout (`layout/grid/src/lanes.rs`, `layout/grid/src/lib.rs`)

**Related** LLP 1186

The cold and general solvers agree on each case, and follow the specification where Chromium 156
does not.

## How often each occurs

Random trees that differ from Chromium, of every 10,000 with a grid, a block or grid lanes at the
root. The trees nest up to three containers of any of these kinds and flex, and use percentages,
sizing keywords, spans, baselines, right-to-left text and absolute boxes far more often than pages
do. A rate below 1 comes from 100,000 trees or more.

| Difference | Grid | Block | Lanes |
|---|---|---|---|
| Percentage inset of a relative item in a lane | 34 | 30 | 299 |
| `justify-self: baseline` in a right-to-left container | 4 | 6 | 38 |
| Static position of an absolute box in an aligned lanes item | 0 | 0 | 23 |
| Percentage padding or height in an item stretched along its lanes | 0 | 0 | 2 |
| `auto-fit` in lanes | 0.2 | 0 | 1.5 |
| Rows repeated to fill a height that the parent assigns | 0.7 | 0 | 0.3 |
| Baseline alignment with percentages | 0.2 | 0 | 0.1 |
| Baseline space beside an authored minimum in lanes | 0 | 0 | 0.5 |
| Sparse placement after an item over several rows | 0.1 | 0 | 0 |
| Free space shared among implicit tracks | 0.1 | 0 | 0 |
| Lanes with a negative automatic height | 0 | 0.1 | 0.1 |

Without these cases no block, grid or lanes difference is left in 200,000 trees of each kind. What
still differs there is inside flex containers: 9, 4 and 5 trees of the 200,000.

The trees above have no wrapping flex columns. With them, 14 flex, 5 grid, 1 block and 1 lanes tree of
10,000 differ, nearly all in the width of an item of such a column. Firefox agrees with Exact on each
it can lay out.

Trees with `calc()`, `min()`, `max()` and `clamp()` in place of half their percentages differ no more
often than trees without.

The trees also have no floats, tables, vertical text, subgrids, scroll bars, fragmentation or
`flow-tolerance` other than 0. The gaps that LLP 1186.000 names are not counted.

Trees with images or aspect ratios differ more often. Of 10,000 of each kind, without the differences
in the table:

| Trees with | Grid | Block | Lanes | Flex |
|---|---|---|---|---|
| Aspect ratios | 44 | 30 | 32 | 20 |
| Images | 8 | 0 | 0 | 1 |

"Images and aspect ratios" below names the causes.

A second search makes trees as an app does, from its own tags and styles: tables with spans and
captions, buttons, images, ratios, scroll containers, sticky boxes, right-to-left text, sizing keywords
and `calc()`. Of 260,000 such trees 317 differ, and 231 of these have a wrapping flex column with an item
as wide as its line. The pages of 52,000 more trees then got the same edits and resizes as Exact, in
199,700 turns. 87 trees differed after one. In 25 of them Chromium kept boxes that a new page with the same
content does not have, and 40 of the others are trees of tables. The causes are listed here.

One more difference is in the cold path alone; the general solver agrees with Chromium. An item of a
wrapping column can be widened by a percentage width or maximum around a box of fixed width that
grows. Chromium then breaks the column's line at its content height, and the cold path keeps it
(LLP 1186.001): 2 of 100,000 trees made for this shape.

## Each difference

- A percentage inset of a relatively positioned item in a lane, `left` or `right` in column lanes and
  `top` or `bottom` in row lanes, resolves against the lane, which is the item's containing block in
  that axis (CSS Grid 3 §4.4). Chromium resolves it against the container's size, but the item's own
  size against its lane.
- A percentage padding or height in an item that stretches along its lanes resolves against the
  item's containing block (CSS Box 4 §4, CSS Sizing 3 §5.1). Chromium lays the item out again with
  the item's own size in place of its containing block.
- The static position of an absolute box in an item moves with the item when the item aligns along
  its lanes (CSS Position 3 §4.1). In Chromium it stays where the item was before.
- `auto-fit` keeps the repeated tracks that items can fill (CSS Grid 2 §7.2.3.2). With implicit
  tracks before the first line, Chromium keeps tracks at the end of the repetition instead. An item
  that the lanes place also sizes each track it could take (CSS Grid 3 §3.4); in Chromium it does not
  size the repeated tracks that only an item with a set place keeps.
- The space that aligns an item with `justify-self: baseline` in a right-to-left container follows from its
  narrowest width where its column asks for that, and else from its max-content width, as an item "can have
  different shims for each one" (CSS Grid 2 §12.5, step 1). Chromium takes the max-content width for both. In 30px
  with columns of `1fr 24px`, `abcd a` over both columns beside a box 100px wide is one line of 60px here, and two
  lines 40px wide in Chromium and Firefox.
- Row lanes with `repeat(auto-fill, ...)` rows, inside other row lanes, get their width from the
  number of rows that fit their own row's height, which is definite by then (CSS Grid 2 §6.2, §7.2.3.2).
  Chromium's lanes measure that width as if one repetition fitted, so two 200px texts in two lanes
  are in a box 400px wide. A grid around the same lanes gives 200px in Chromium too.
- A grid with `repeat(auto-fill, ...)` rows and `grid-auto-flow: column` is as wide as the columns that
  its items need at its height, also where that height is known only after a first measurement: a row
  stretched by a row of automatic height, an item that grows in a column, or an automatic grid row. The
  stretched height is definite (CSS Flexbox 1 §9.4, step 11). Chromium keeps the width it measured
  before: at 141px, with rows of 20px and items 90 and 40px wide, the grid is 90px wide here and 130px
  there, with both items in one column. Where the height is known from the start, as in a row with
  `height: 141px`, Chromium has 90px too. Firefox has 130px in each case.
- An item placed automatically goes to the first free place after the one before it (CSS Grid 2
  §8.5, "sparse"). After an item over several rows whose column was automatic too, Chromium can skip a
  row that has room: in three columns, with an item in the first, one over three rows, and one at
  column 2 and row 2, an item over two columns fits row 3. Chromium puts it in row 4.
- An implicit track is maximized by itself (CSS Grid 2 §12.6). Chromium first shares the free space
  among groups of equal tracks and counts a run of implicit ones as one group: in 320px, a `1fr`
  column, a 200px text and a 200px text over three implicit columns get 0, 120 and 200px here, and
  20, 100 and 200px there.
  What an item over several tracks adds to them is shared the same way.
- Grid lanes are never less than 0px high (CSS Sizing 3 §2.1). In Chromium, items whose negative
  margins take more than the gap after them give their lanes a negative automatic height, which moves
  the boxes below up. At -1px it also drops their `min-height`. The negative height is taken from the
  lanes' padding too: with `padding: 2px` around an empty item with `margin-top: -3px` they are 1px high there,
  and 4px here.
- `justify-self: baseline` leaves an item's percentage margins and padding to resolve against its area
  (CSS Box 4 §3, §4). Chromium lays such an item out with the size it had while they were unknown: with
  `margin-bottom: 10%` in a row 74px high and 320px wide it stretches to 74px, not to 42px. The same
  happens to an item with `align-self: baseline` in row lanes when a `max-width` or padding of the
  lanes, or a margin or width of the item, is a percentage.
- The space that sharing a baseline puts before an item counts in lanes as it does in a grid, where it
  does not add to an authored minimum. Chromium adds it to one in lanes if the lanes place the item, or
  the one it shares the baseline with.
- The flex base size of a grid is its content's size without its `min-width` or `min-height` (CSS
  Flexbox 1 §9.2, step 3). Chromium stretches the grid's automatic tracks to that minimum (CSS Grid 2
  §12.8) and takes the result as the base: in a column 200px high, a grid at `min-height: 60px` and a
  box, both with 20px of content and `flex-grow: 1`, are 120 and 80px high there, and 100px each here
  and in Firefox. This is about 1 of 10,000 trees with flex at the root.
- An item of a wrapping flex column that does not stretch fits its content into the container's width
  (CSS Flexbox 1 §9.4, step 7). In Chromium it can be as wide as its line: next to a box 150px wide in a
  column 136px wide, a 200px text is 150px wide there, and 136px here and in Firefox. Vertical text in a
  wrapping row does the same with its height: beside a box 80px high in a row 50px high, `abcd ab` with letters
  10px long is 70px high there, and 50px here and in Firefox.
  Where the wrapping row has that height by being stretched, in a row or a grid, or by `height: 100%` of a grid's
  row, both browsers are against Exact beside a high box, each for its own reason. `abcde a abcd ab ab`, 180px long,
  in 94px beside a box 1200px high is 94px high here and 180px in both. Chromium gives the text its line's height, and
  has 94px too beside a box 10px high. Firefox lays the text out without the row's height, and has 180px beside the
  low box as well. Such a height is definite (CSS Flexbox 1 §9.8, CSS Grid 2 §12), so here the text fits into it.
- A wrapping column is measured for its width in the lines that its items make (CSS Flexbox 1 §9.3, step 5, and
  §9.9.2), and an image's content is as high as the image is by nature. While Chromium measures such a column,
  it takes the `height` of an image that has a ratio and no width for the height of its content. That changes
  the image's automatic minimum, and its flex base where a percentage `flex-basis` has nothing to refer to yet.
  Chromium then lays the image out by its natural height, as here. Firefox measures the column as if it had one
  line. The width of the column in three examples:

  | Column | Items | Here | Chromium | Firefox |
  |---|---|---|---|---|
  | `height: 120px; row-gap: 10px` | a box with `flex-basis: 60px`, an image of 100 by 30px with `flex-basis: 30px; height: 60px`, a box of 44 by 30px | 244px | 200px | 200px |
  | `max-height: 40px` | an image with `width: 20px` that has no natural size, an image of 40 by 60px with `flex-basis: 50%; height: 40px` | 46.7px | 26.7px | 26.7px |
  | `max-height: 40px` | a box of 20 by 5px, an image of 40 by 20px with `flex-basis: 50%; height: 40px` | 80px | 100px | 80px |

  In the first two both browsers are narrower, each for its own reason: with a box of 200 by 60px in place of the
  image of the first, Chromium has 244px too. In the third the items end in one line, and Chromium's column is
  wider than that line. Of 3,000 random pages with a wrapping column around images, boxes and texts, 83 differ in
  this way. Firefox agrees with Exact on 60 of them and with Chromium on 2. Of 6,000 pages that also have ratios
  and padding, 129 differ, and Firefox agrees with Exact on 67 and with Chromium on 10.
- `justify-items: stretch` on a block, or `justify-self: stretch` in it, does not widen a box with an
  automatic margin at a side: the margin takes the room (CSS Align 3 §6.1). In a block of 240px a button
  with 12px of content and `margin-left: auto` is 12px wide and ends at the right edge. Chromium makes it
  240px wide. The same holds for a table, an image, and a box with a height and a ratio. Firefox does not
  stretch in a block at all, and so agrees with Exact on these.
- A scroll bar takes no room, as on iOS, Android and a Mac with a trackpad, where it is drawn over
  the content. Chromium on Linux and Windows takes 15px from a box with `overflow: scroll`, and from one
  with `overflow: auto` whose content is larger. Whether hosts with such bars should take the room is
  open.

## Images and aspect ratios

Of 80,000 trees, with a grid, lanes, flex or block at the root and either ratios or images, 135 differed
from Chromium when these causes were counted. Firefox agreed with Exact on 69. It has no grid lanes and
does not align blocks with `justify-self`, and where it differs from both the line says so.

- 45 trees: lanes and grids with a ratio can be higher than it gives, since they are no less high than
  their content (CSS Sizing 4 §4.3). `align-content` shares the space of that final height. Chromium
  uses the height from the ratio: 80px of text in lanes 60px wide at 3:2 starts at -40px with
  `align-content: end`.
- 31 trees: a `box-sizing: border-box` with a ratio, padding or a border and no content is as wide as
  its padding and border when it is sized to its content (CSS Sizing 3 §5.1). In Chromium it is as wide
  as the ratio makes its vertical edges: `padding: 10px 0` at 2:1 gives 40px, and 0 here.
  An item of a grid or lanes is an exception: such a box holds its column at the width from the ratio
  here too. In a block it does not: `padding: 3px 1px 3px 2px` at 3:1, in a block in each column of
  `2fr 1fr 2fr` in 54px, gives columns of 18px each in Chromium, and 21.6, 10.8 and 21.6px here and in
  Firefox. Firefox gives these also without the block.
- 27 trees: the percentage rows and row gaps of a grid with a ratio keep the size they have at the height
  that the ratio gives. Chromium resolves them again against the final height: at 60px and 3:2,
  `grid-template-rows: 50% auto` with 80px of text gives a first row of 20px here and 50px there.
- 13 trees: a grid item with a ratio, holding a box with a ratio and a percentage height, keeps the
  width of its column. Chromium takes the inner box's width as the item's minimum and lays both out
  again larger: in a 320px column, a 1:2 item around `height: 50%` at 3:2 is 480 by 960px there and
  320 by 640px here. Where the item is a grid or lanes, all three can differ: each width follows a height
  that follows a width, and the specification does not say where to stop.
- A percentage height in a box with a ratio can refer to the height from the ratio or to the one that the
  box has in the end. The two differ only if its content is higher than the ratio allows, as a longer
  caption over an image can be. A box 120px wide at 2:1 around 67.5px of content and a box of
  `height: 100%` is 127.5px high.
  - In a row directly in a block, the inner box is 60px high, as in Chromium. In Firefox it is 127.5px high.
  - In a row that is an item of a column, a row or a grid, it is 127.5px high, as in Firefox. In Chromium
    it is 60px high.
  - A percentage `flex-basis` of an item in a column with a ratio does the same. A column 160px wide at 1:1 holds
    a box of `flex: 0 0 100%` and 16px of text, and stands in a row that is an item of a column. The box is 176px
    high, as in Firefox, and 160px in Chromium. In a row directly in a block, it is 160px, as in Chromium. Of 324
    such pages, 116 differ from Chromium, and all have Firefox's boxes.
- A box with a ratio, a width of its own and a flex basis widens its row by its automatic minimum, which
  follows the height of the row (CSS Flexbox 1 §4.5). In Chromium the row can be 0px wide around it: in a
  column that does not stretch, a row 87px high around `width: 20px; flex-basis: 0` at 3:1 is 20px wide
  here and in Firefox, and 0px there. In a row inside another row, all three can differ.
- A percentage height without a basis gives a flex container or a grid with a ratio no minimum height
  from its content. This follows Chromium, as blocks do. CSS Sizing 4 §4.3 gives the minimum, and so
  does Firefox for blocks and grids.
- Without a width, a grid takes the percentages of repeated tracks from its minimum width, as
  Chromium does. CSS Grid 2 §7.2.3.2 names no basis, and Firefox takes none.
- A grid item keeps the width that it had before its row was sized, without its percentage `min-height`, also
  where it has a height and a ratio. In Chromium one tree of 400,000 differs: a grid 80px high at 1:2 with
  `min-height: 100%` and `repeat(auto-fit, minmax(30px, 1fr))` columns is 60px wide there, and 40px here and
  in Firefox. With `min-height: 80px`, the same size, it is 40px wide in Chromium too.
- A grid with `aspect-ratio: 1; min-height: 25%` in a column 100px high that does not stretch, around a box at 3:2, is
  37.5px wide and high here, and 25px in both browsers. The size of the box from the minimum height widens the
  grid. Chromium does the same in the three cases beside it: with `min-height: 25px`, in a row, and without the
  ratio the grid is 37.5px wide there and here. Probably Chromium measures the flex base size without the
  percentage; its code was not read. In Firefox the box takes no size from the minimum height in any of the
  four. In a grid with `align-items: start; justify-items: start` it is the other way round: such a grid is
  25px wide here and in Firefox, and 37.5px in Chromium.
- `1fr` written several times in a row sizes as `repeat()` of it does, in a grid as wide as its content. An item of
  180px across seven such columns makes the grid 180px wide, here, in Firefox and in Chromium with `repeat(7, 1fr)`.
  With `1fr 1fr 1fr 1fr 1fr 1fr 1fr` it is 179.98px wide in Chromium. A text of 180px stays on one line there, since a
  line may be 1/64 px wider than its box.
  An item of a given width makes such a grid wider there, as each column is rounded up: an item of 67 units of 1/64 px
  across `1fr 1fr 1fr` gives 69 units in Chromium, and 67 here and with `repeat(3, 1fr)` in Chromium. Firefox gives
  67.2 with both, as it counts in 1/60 px.
- Flexible columns share the width of a grid as wide as its content without a loss, as CSS Grid 2 §12.7.1 has it.
  Chromium computes the shares in binary32, where a size divided by a factor such as 1.3 and multiplied by it can come
  out 1/64 px lower. An item of 250px in the second column of `1.3fr 1.3fr` makes the grid 500px wide here, and 499.98px
  in Chromium. Percentage margins and `aspect-ratio` carry this on: the largest difference seen is 6/64 px, and 8/64 px in
  nested boxes. Of 700,000 random app pages with every `1fr` written as `1.3fr`, 843 differ for it, and 23 with `1fr`.
  The exact share stays because a text can break without it. A grid and its columns can lose 1/64 px each in Chromium,
  and a line may be only 1/64 px wider than its box. With other items in the columns, a text across `1.3fr 1.3fr 1.3fr`
  breaks in Chromium at 7 of 128 widths, and without them at 34 of 384. Here it breaks at none of these.
  In the grid's own width, columns are still computed in binary32. A unit lost there goes to an automatic column beside
  them, which is 1/64 px wider than in either browser. An image in such a column whose height is three times its width
  was 3/64 px higher than in both.
- An item as wide as the exact share of its column can hold it, by the last bit of a product in binary32. That is as
  in Chromium. Firefox differs in some: with an item of 120px in the second of `0.7fr 1.2fr` in 190px the first column
  is 70px wide here and in Chromium, and 49px in Firefox.
- So does a square as wide as its column. With `1.1fr 1.1fr 1.1fr` in 236.109375px and a square in the second column,
  the first is 78.6875px wide here and in Chromium, and 78.7px in Firefox, where the columns are equal.
- By calculation, not from a page: in a grid wider than about 27,700px, an item as wide as the exact share of its
  column can hold it in the general solver and not on the fast path. The two compare it with sums that are 1/64 px apart.
- Between columns of `minmax(0, 1fr)` that each hold an item, Chromium loses a unit of 1/64 px. An item of 14 units
  across three of them gets a grid of 13 there, and of 14 here. With 65 units it is 64 there and 65 here.
- Many rows under several items of different heights add up their roundings, up to 1/64 px for each row. With
  `repeat(200, auto)` rows under items of 20px and 21px a grid is 21.38px high here, and 21px in both browsers.
- `align-content` in a flex container can differ by up to 0.25px, from another order of rounding.
- In a space of no given size, a `0fr` track sizes a `1fr` beside it by its base size (CSS Grid 2 §12.7), as in
  Chromium. Firefox leaves it out.
- A box with a ratio in a row that becomes higher than the box: the columns are sized again with the width that
  follows from the row, as in Chromium. Firefox keeps the first columns.
- Open, not intended: a grid of `min-height: 100%` in a row that grows in a column and is not stretched
  across it takes its width from the ratio of a box in it.

  ```html
  <div style="display: flex; flex-direction: column; height: 112px; align-items: center">
    <div style="display: flex; flex-grow: 1; align-items: flex-start">
      <div style="display: grid; min-height: 100%; grid-template-columns: 1fr">
        <div style="aspect-ratio: 2/1"></div>
  ```

  The grid and the row are 224px wide here, and 0px in Chromium and in Firefox. Chromium gives 224px too
  with `height: 112px` on the row in place of `flex-grow`, with `height: 100%` on the grid, or with
  `align-items: flex-start` on the column and none on the row. Firefox gives 0px in these as well.
- An image keeps its natural size where no limit changes it (CSS 2.2 §§10.3.2, 10.6.2), also when that
  is a fraction of a pixel, as in some SVG files. Chromium takes the width back from the rounded height,
  and in some containers the height from the rounded width first. An image of 40 by 30.01px in a block is
  2560/64px wide, and 2559/64px in Chromium. One of 60.01 by 30.3px with `max-width: 100%`, which limits
  nothing there, in a centred column in a box of `width: fit-content` is 3840/64px wide, and 3838/64px in
  Chromium. Of 120,930 trees around an image of one of four such sizes, 82,806 have Chromium's boxes to
  the 1/64px and 17,496 differ by more than 2/64px, nine in ten of them by at most 8/64px. From Firefox
  34,254 differ by more than 2/64px.
- An image with `max-width: 100%` adds nothing to a `min-content` grid or an automatic lane
  (CSS Sizing 3 §5.2.2). In Chromium it adds its natural width if it has `width: max-content`, and
  nothing with any other width.
- An item that a flex container stretches leaves room for its percentage margin. Where a ratio and a
  maximum height make the container 3px wide at first and 40px in the end, Chromium moves the item by the
  final margin, 4px, but takes only 0.3px from its height.
- A least height gives a box with a ratio a least width, which exceeds a `max-width` of `min-content`: that
  is not a definite size (CSS Sizing 3 §2.1), and only a definite one caps it (CSS Sizing 4 §4.4). In a grid
  with `width: min-content`, an item with `width: max-content; min-width: fit-content; max-width: min-content;
  min-height: 120px; aspect-ratio: 1/2` around two words of 40px is 60px wide here, 80px in Chromium and 40px in
  Firefox. With `max-width: 50px` it is 60px wide too, but should be 50px, as in Firefox.
- An image with an `aspect-ratio` of its own and no width or height has the size from that ratio before it
  has loaded, here and in Firefox. In Chromium it can be empty until then. An image that is expected to
  load is a replaced element (HTML §15.4.2), which takes its size from the ratio (CSS Sizing 4 §4). The
  sizes of such an image at 1:2, 120px wide at most:

  | Where it stands | Here and in Firefox | Chromium |
  |---|---|---|
  | `display: block` in a block | 120 by 240px | 0 by 0px |
  | in a row as wide as its content, beside a text of 40 by 16px | 40 by 80px | 0 by 16px |
  | the same row, stretched by a row of automatic height | 40 by 80px | 8 by 16px |

- An image without a source keeps the place that its `aspect-ratio` gives it, as one that has not loaded does.
  With `alt=""` and no width, height or stretching column, both browsers give it none, since it stands for
  nothing (HTML §15.4.2). `image(alt="", aspect-ratio="3")` in a box 120px wide is 120 by 40px on native hosts,
  and 0 by 0px on the web. So a row that has no picture yet does not collapse. With a text for `alt` the
  browsers show the text, and the image is as large as that. The layout does not know the `alt`.
- In a column, an image with a percentage `height` has an automatic minimum height, also before it has loaded
  if it has an `aspect-ratio` (CSS Flexbox 1 §4.5). In Firefox it has none. With
  `width: 90px; flex-basis: 20px; height: 50%` at 1:1, in a column of automatic height, the image is 90px high
  here and in Chromium, and 20px in Firefox. Without the `height` it is 90px high there too.
- An image that has not loaded, with an `aspect-ratio` and a percentage `height`, keeps its place in a column
  here and in neither browser, each for its own reason above: it is empty in Chromium until it has loaded, and
  has no automatic minimum height in Firefox. In `<div style="width: 150px; display: flex; flex-flow: column wrap">`,
  `<img style="flex-basis: 0px; aspect-ratio: 1/1; height: 50%">` is 150 by 150px here, and 150 by 0px in both.

One case is wrong here, since Firefox agrees with Chromium: an image with `width: min-content` and a
percentage maximum, directly in a wrapping column that has a maximum height and is as wide as its content.
The image of 40 by 20px at `max-width: 50%` is 20px wide in both browsers, and 7.5px here beside a box of
15px.

A second gap is a flex container in a flex container. A height that an item gets only after it was asked for its
widths, from a row without a height or from the free space of a column, does not count for a percentage
`min-height` of a grid in it (`HeightKnown::Late`). Exact follows this for the items of a grid, not for those of a
flex container:

```html
<div style="display: flex; min-height: 100px">
  <div style="display: flex">
    <div><div style="display: grid; min-height: 100%"><img style="height: 100%"></div></div>
```

With an image of 40 by 20px the grid is 40px wide in both browsers and 200px here. Of 9,000 random pages made for
such heights 12 differ from both browsers, all through this. A cure was built and not kept:

- The question for an item's layout must say that the height came late, in the general solver, and the fast path
  must leave such an item to it. If any item with a percentage height and an image or a ratio counts, pages leave
  the fast path, `chat-mac` of the benchmark trees among them. A count of the grids in question in `SubtreeHints`
  prevents that: none of 204 pages leaves it.
- With that count a resize costs 0.4 to 0.7% more on 5 of the 204 pages.
- The fast path must decline items of rows too, not only of columns. A row of `min-height: 60px` around a flex
  container of `width: 120px` stayed on it and came out too wide.
- No test was found that fails if an edit does not tell the boxes above that such a grid came or went.

A wrapping column with a height of its own is another gap. A column of `height: 60px` holds a box 50px high and
a block with `min-height: 100%`, and in the block is a grid with `min-height: 100%` around a square. The block
is 160px wide in both browsers and 190px here. None of the 9,000 pages has this shape.

A third gap is a wrapping column with a ratio, in a row that shrinks it, where the row stands in a column of a
definite height:

```html
<div style="display: flex">
  <div style="display: flex; flex-direction: column; width: 8px">
    <div style="display: flex">
      <div style="display: flex; flex-flow: column wrap; aspect-ratio: 3/1; min-width: 2px">
        <div style="width: 8px; height: 16px"></div>
        <div></div>
```

Both browsers break the lines in the height that the ratio gives, 2.67px, and then make the box 16px high, so the
empty box starts a second line at 8px. Here the row's height of 16px counts as definite, the lines are broken in
it, and the empty box is below the first. 10 of 60 pages made for this differ from both browsers. With
`width: 40px` Chromium has one line, as here, and Firefox two. No cure was tried.

Not settled, since all three differ and the specification leaves it open, one tree each unless it says
otherwise:

- 2 trees: `min-block-size: max-content` on a grid with a box that has a ratio.
- A box at 3:2 in two automatic columns of a grid that grows to 180px in a flex column of
  `min-height: 180px`: 295, 240 and 160px wide here, in Chromium and in Firefox. Chromium gives 295px too if
  the grid has the height itself.
- Lanes in a flex container around boxes of 2:1 and 1:3, whose widths follow the lanes' height and the
  other way round.
- A table with a percentage padding in a wrapping column that is reversed: at 78px high and with the line
  at 6px it starts at -72px here, since the line begins at the column's main end (CSS Flexbox 1 §9.5). Chromium
  makes the table 6px high, and Firefox puts it at 0.

## Controls, canvases and positioned boxes with a ratio

Unless the line says otherwise, these are gaps and not choices.

- A border that an author writes on a checkbox: Chromium and Firefox draw their own checkbox and leave
  the border out. A web page made by Exact does so too, and a native host should show the border.
- A canvas with boxes in it is not sized as an empty one. Without a size it is 300px wide whatever the limits
  of its height are, no flex column stretches it, and a width of `min-content` or another keyword is that of
  its boxes. They can also enlarge it: around a box of 20 by 400px it is 300 by 400px. In both browsers the
  content of a canvas does not count.
- By choice, a range 10px wide at 2:1 keeps the height of the platform's range. The browsers make it 5px
  high.
- An absolute box with a width, a height and a ratio is at least as wide as its content:
  `width: 10px; height: 20px` at 16:9 around a box 44px wide is 44px wide. Chromium does this too, and
  Firefox gives 10px, as CSS Sizing 4 §4.3 does, since the ratio does not set the width. For a control
  both browsers give 10px.
- By choice, an absolute control with `top`, `bottom` and a ratio but no width is at least as wide as its
  content, as other boxes are in Chromium. Both browsers give the control the width from the ratio.

## Paragraphs with styled runs

Of 6,471 random paragraphs of a few runs, with every property that a run takes, 123 differ from
Chromium: 49 only in where the text stands, the others also in a box. The causes are these. The first two are
gaps, and the others choices.

- A run that holds only runs adds no line height of its own, since a paragraph is a flat list of runs
  here. `font-size: 20px` around a run at 5px gives a line 10px high here and 20px in both browsers.
- Two `nowrap` runs beside each other stay on one line. In both browsers a line can break between them
  where the paragraph wraps, for example after `ab-`. Exact cannot tell them from two runs inside one
  `nowrap` run, which stay together in the browsers too.
- `text-wrap-style: balance` leaves it to the browser how to balance (CSS Text 4 §6.4). Of two divisions
  that are equally even, Chromium and Exact can take different ones, and Firefox a third.
- A newline in a hidden line of a `line-clamp` text ends a line that does not count for the max-content
  width (LLP 1186.000 S11.4). The browsers count it.
- A preserved space at a line's end hangs also when a collapsible space follows it (CSS Text 3 §4.1.3). In
  both browsers it then takes room, which shows with `text-align: end`.
- A line does not break before a space that opens a `nowrap` run. Firefox agrees. Chromium breaks there
  after a run inside a run, and after a `nowrap` run that is too wide it gives that space no line height.
- A line can break after `!` before a letter, as in `a!b`, and between `)` and `+`, as in `(a)+7`, by the current
  UAX #14 (LB31, LB25). Firefox does the first too. Chromium does neither.

To close the two gaps, the list of runs that the core makes (`OwnedTextRun`) must say which run holds which.
Two readers use the list:

- Exact's own paragraphs, in iOS, macOS and Android builds whose plan needs them (`engine/core-layout/src/inline.rs`).
  They make one inline box for each entry, and would make the outer ones too. This closes both gaps there.
- The measurement of a text by the platform, on Apple, Android, Windows, Linux and in the terminal. It gets a copy
  of each entry's text, font, line height and letter spacing (`engine/core/src/layout_seam/points.rs`), so nothing changes
  on a host that is not told of the outer runs. There a paragraph has one `white-space`, so the second gap
  does not arise. The first stays until each host adds the outer run's line height both where it measures and
  where it draws.

## A text that is itself a flex row or a grid

This is a gap and not a choice. It shows where such a text is narrower than its longest word.

- `abcdefghijkl abc abc abc` with `display: flex`, 60px wide, in a font whose letters are all as wide as each
  other: Chromium and Firefox make it 20px high, and Exact 40px. With `display: grid` it is the same. A
  flex column and a block have the same height in all three.
- In the browsers the text is an item inside the box (CSS Flexbox 1 §4). An item does not become narrower than
  its longest word, so it sticks out of the box and breaks its lines at that word's width. Exact takes the box
  and its text as one leaf (`LeafSizing::BlockText` in `engine/core-layout/src/convert.rs`), whose lines break
  at the box's width.
- The Linux host draws the lines at the box's width too (`content_width` in `host/linux/src/paint.rs`). A cure
  in layout alone would draw four lines in a box two lines high. So either layout tells every host the width
  at which it broke the text, or such a text gets a box of its own inside the container. The other hosts have
  not been checked.
- It is rare: of about 17,000 texts on 204 pages, 9 are a flex row or a grid, and 3 of those are narrower than
  their longest word. Each of the 3 is a single word, whose height is right.

## Grids at a maximum height in a column

Here Exact follows Chromium and not the specification. This is not settled.

- In a column of automatic height, a grid with `max-height: 20px` holds an item with `overflow: hidden` around a
  box 40px high, and a second item 10px high. If the grid's own height is `auto`, a percentage or `max-content`,
  Chromium and Exact keep the first item at 40px. Firefox makes it 10px.
- CSS Grid 2 §12.6 supports Firefox: if the grid would be larger than its `max-height` allows, its rows are sized
  again for that height. Chromium and Exact do so too if the grid also has a definite height, such as
  `height: 120px`.

## Vertical text

- Here Exact follows Chromium and not the specification. A grid with `max-height: 60px` holds an item with
  `min-height: 30px` around a box 200px high. CSS Grid 2 §12.6 grows the row to 60px only, Chromium and Exact to
  200px. They keep to the 60px if the item holds vertical text, a wrapping column, a picture or a box with a ratio
  whose width it asks for and whose height follows the row.
- `height: 50%` on vertical text in an automatic block that is an item of a column or of a grid 200px high: Chromium
  gives half of the page's height. Exact and Firefox give a quarter, since the item's own height, half of the page's,
  is definite once it is laid out (CSS Flexbox §9.8).
- In an automatic block in a scroller 200px high, Exact and Chromium give such text half of the page's height. Firefox
  gives 100px, and CSS Writing Modes 4 §7.3.1 agrees with it: the nearest scrollport counts before the page.
- The height that an item gets in a column with a height of its own is definite (CSS Flexbox 1 §9.8), so vertical
  text in the item breaks at it: `abc abcd` in an item with `min-height: 0`, in a column 60px high, is 60px high
  here. If that column is an item of a column of automatic height, the text is 80px high in both browsers. If it is
  in a block, or in a column with a height, Chromium has 60px too, and Firefox 80px.

## Tables

- A box that is narrower than the caption around it stands at the caption's start. Chromium centers it,
  and Firefox does not.
- In a column, a table with a ratio and a caption is as high as the ratio gives and the caption, as in a block:
  at 300px wide with `aspect-ratio: 4` and a caption 10px high it is 85px high, in Firefox too. Chromium counts the
  caption in the ratio's height, 75px. Where the table is not stretched, its width follows from that whole height
  here: with `aspect-ratio: 1/2`, a cell 46px wide and that caption it is 51 by 102px. Chromium has 46 by 92px and
  Firefox 46 by 102px.
- Open: the height of a table's content goes through its ratio into its width, although §4.4 carries over only a
  definite least height. In a column with `align-items: flex-start`, a table with `min-width: min-content;
  max-width: 50px; aspect-ratio: 2/1` around two words is 52 by 26px here, 50 by 26px in Firefox and 50 by 25px in
  Chromium.
- In a column, a table with a ratio, a maximum width and a cell over several rows gives other rows the height that
  the cell lacks, although Chromium and Firefox both leave them alone. With `aspect-ratio: 2; max-width: 50px`, a
  row 20px high, and in a second `tbody` a cell 12px high over two empty rows, the first row is 29px high here. The
  browsers have different reasons: the table is 25px high in Chromium, which has no height to share out, and Firefox
  counts the cell first (LLP 1186.000 S12.3 has both rules). The table is 38px high in Firefox and here.
- In a column, a table with a height of its own keeps it, whatever its ratio: its automatic minimum is at most that
  height (CSS Flexbox 1 §4.5). With `width: 70px; height: 30px; aspect-ratio: 1/2` in a column with
  `align-items: flex-start`, around two words of 40px, it is 30px high here, 92px in Chromium and 140px in Firefox.
  With `max-height: 50px` it is 50px high in both. In a block it is 30px high in all three.

## Out of an app's reach

A table keeps its size when a `tbody` or `tr` is removed and the boxes in it are not. No turn an app
can make does this: a removed row takes everything in it along (`retire_row` in
`engine/core/src/keyed.rs`). Only a direct call of `Turn::remove` with that one box can.

A grid in a block of vertical text fills the width of that block. In Chromium and Firefox it is as wide
as its content (CSS Writing Modes 4 §7.3). An app cannot show this: Contract takes `writing-mode` on a
`text` only, and core-layout lays out every box as horizontal.

A vertical flex column or grid in a horizontal row is measured for its width before its height is known. In a
row with `max-height: 60px`, a vertical grid around five vertical words of 40px is 16px wide here and 80px in
Chromium and Firefox. A vertical column around a box of 90 by 90px and one with `aspect-ratio: 1` has no width
for the second. An app cannot show this either, for the same reason.

An item with a percentage height in a vertical flex row takes no space where the height of the row comes from its
content: beside an item 150px high, one with `height: 90%` is 0px high here, and the other keeps its 150px. In
Chromium and Firefox they are 71.05px and 78.95px high. An app cannot show this, for the same reason.

A block with a height of its own in a box with `-webkit-line-clamp` is cut to the clamped lines
(`layout/block/src/clamp.rs`): with a height of 50px, 9px of it padding below, and 3px of padding around it, the
box is 44px high at two lines of 16px. Chromium and Firefox keep the block's height, which makes 53px.
Only the layout tests build a `ClampFrame`; core-layout does not.

Under `align-items: last baseline`, a block whose last child is a wrapping flex row or a grid of several rows
offers that child's first line. Chromium and Firefox take its last. In a grid 300px wide with two `1fr` columns, a
block around a wrapping row of four boxes of 40 by 10px stands beside a flex row around a box of 9 by 33px: the
grid is 43px high here and 33px in both browsers. In a line of text it is the other way round: there the child's
first line counts, here and in both browsers (36 pages). An app cannot ask for this: Contract has no `last baseline`.
