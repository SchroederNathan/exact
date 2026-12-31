# An edit that keeps lines can differ from a new paragraph

**Status** Open · 2026-12-31

**Systems** The text engine's edits (`text/engine/src/edit.rs`, `text/engine/src/lines/prepare.rs`)

**Related** LLP 1186, UAX #24 §5.1, UAX #9 BD16

`ParagraphState::apply` prepares a few lines around an edit, the window, and keeps the others. The result must
equal a new paragraph with the same text. It does not for the texts below, and one of them panics.

No app reaches this yet: only tests make a `ParagraphState`. Cure these before a host keeps lines in an edit,
the first two first.

Each text is the smallest one found. The shaper is `DeterministicShaper { em: 10. }` with
`fallback_is_edit_local` true. The width is 1, so each word has a line of its own, unless the table gives
another. Offsets are bytes.

| # | Text and style | Edit | After the edit | In a new paragraph |
|---|---|---|---|---|
| 1 | `aبباa`, `overflow-wrap: anywhere` | delete 1..3, then insert `x` at 5 | panics: "mapped paragraph offset" | a line for each letter |
| 2 | `a <span> b</span> cd`, 1 px of padding in the span | insert `e` at 6 | the line `b` has no inline box and is 11 wide, with `b` at 0 | it has the box and is 12 wide, with `b` at 1 |
| 3 | `(a\nb c)`, `pre-wrap`, `anywhere` | replace `a` with `ж` | `)` is Latin | Cyrillic |
| 4 | `\u{2329}\u{3009}b c\u{232a} d e` | replace `e` with `f` | U+232A is Latin | the script of U+2329 |
| 5 | `ж\u{2067}(\u{2069} b c) d e` | replace the last `e` with `e` | `)` is Latin | Cyrillic |
| 6 | `က ၁ a b` | replace `b` with `c` | `၁` is Chakma | Myanmar |
| 7 | `e \u{61c} f gh` | insert `c` at 8 | U+061C has a line of its own | it shares the line of `f` |
| 8 | `e a  \u{301}`, `pre-wrap`, `anywhere`, width 30 | insert `e` at 5 | lines `e ` and `a  ` | one line, `e a  ` |
| 9 | `a b` and three spaces, `break-spaces`, right to left, width 30 | insert `a` at 6 | the space of line 1 is left of `a` | right of `a` |

What is known of the causes:

- **1.** `shifted` reads the byte before a kept line from `CachedLine.edges`, which still names the cell that
  stood there before the first edit.
- **2.** The span's start lies before the kept line's `source.start`, because the space between them collapses.
- **3, 4, 5.** A closing bracket takes the script of the bracket it closes, so no window may begin or end
  inside a pair. `bidi::resolve_steps` checks this for the pairs that UAX #9 forms. It is called for each
  part between line feeds, so it misses a pair around a line feed (3). It takes U+2329 for U+3008, which the
  itemizer does not (4). It does not pair a bracket inside an isolate or an override with one outside (5; the
  same with U+202D and U+202C).
- **6.** `restart` asks for the script of the next character, and the itemizer for its script extensions. 155
  characters with a strong direction have several, such as the digits of Myanmar and Bengali. A window that
  begins only at a character with exactly one cures it.
- **8.** One unbreakable piece lies over more than two lines, and the window begins after its start.

A change that has not landed cures 3, with a test, and none of the others. It adds 13 lines to `text`.
An edit inside a pair around a line feed, or after a bracket that is never closed, then lays out every line
from before that bracket on.

In 600,000 random paragraphs ten differences remain unexplained. Balanced text, `fallback_window_limit` and
Thai were not searched.

## A difference that comes from the search

A test shaper that wraps `BundledShaper` and answers `fallback_is_edit_local` with true finds 89 differences
in 10,000 paragraphs. The answer is untrue for the bundled fonts. `BundledShaper::parts` takes one font for a
whole word, and a letter that only the second font has moves the word there. A window can begin inside a word,
where `overflow-wrap: anywhere` broke it, and then chooses a font without the letters before. The smallest
text is `ᾡeè` at one letter to a line: `è` alone is in the first font, and after `ᾡ` in the second.
`BundledShaper` does not give that answer, so every edit lays out every line. To search with kept lines,
choose the font of each character alone.
