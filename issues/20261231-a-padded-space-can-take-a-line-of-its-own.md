# A padded inline box that holds only a space can take a line of its own

**Status** Open · 2026-12-31

**Systems** The text engine's line breaking (`text/engine/src/linebreak/css.rs`, `text/engine/src/lines/prepare.rs`)

**Related** LLP 1186.003, CSS Text 3 §4.1.2 and §5.1

No app reaches this: the engine gives every run of a paragraph an inline box without padding, border or
margin. A direct user of the layout crates can.

The page is `aa<b> </b>km` in the bundled font at 16 px, with `b { padding: 0 6px }`, a width of 1 and
`overflow-wrap: anywhere`:

| Text | Chromium | Exact |
|---|---|---|
| `aa<b> </b>km` | `a`, `a` and the box, `k`, `m` | `a`, `a`, the box and `k` at 12 px, `m` |
| `x aa<b> </b>km` | `x`, `a`, `a` and the box, `k`, `m` | `x`, `a`, `a`, the box alone, `k`, `m`: one line too many |

Chromium never breaks before the space. Exact does, and then has two answers for a line that begins with it.
`prepare_steps` keeps such a space in `trim_start`. It drops that table when no other space of the paragraph
is trimmed, and `Flow::trimmed_start` then trims this one too.

`line-break: anywhere` and `overflow-wrap: break-word` do the same. Without padding, all of the 100 pages
tried match Chromium: five texts, five ways to break, four widths. With it, 19 do not.

**A cure:** no break before a collapsible space that follows text, in `tailored_from`. It is five lines. 6 of
the 100 pages then differ, all of them among the 19, and the suite of `exact-text` passes. On four of the six,
with `line-break: anywhere` at a width of 20, the text `aa` fits and the box does not. Chromium lets the box
hang there; Exact then breaks inside `aa`. The other two have `word-break: break-all` at a width of 30.
