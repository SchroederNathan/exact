# An edited right-to-left line moves by the paragraph's indent

**Status** Closed · 2026-12-31

**Resolution** An edit's window that begins after the first line is laid out without an indent.
`only_the_first_line_of_an_edited_paragraph_has_the_indent` covers both directions.

**Systems** The text engine's edits (`text/engine/src/edit.rs`, `text/engine/src/lines/paint.rs`)

**Related** LLP 1186.004

`ParagraphState::apply` lays out a few lines around an edit and keeps the others. In a right-to-left
paragraph with an indent, the first of those lines stands too far left by the indent, unless it is the
paragraph's first line. No app reaches this yet: only tests make a `ParagraphState`.

The smallest text, with `DeterministicShaper { em: 10. }`, a width of 30, an indent of 5 and
`Direction::Rtl`, is `aa bb cc dd`. Replace the byte at 7, the second `c`, with `x`:

| Line | Starts at after the edit | In a new paragraph |
|---|---|---|
| `aa` | 5 | 5 |
| `bb` | 5 | 10 |
| `cx` | 10 | 10 |
| `dd` | 10 | 10 |

The width of a right-to-left line already leaves room for the indent on its right.
`PaintJob::aligned_origin` therefore takes the indent off the left again for the paragraph's first line,
which it knows by `self.start == 0`. An edit prepares only the text around it, so its first line
starts at 0 too. `lines/balance.rs` asks the same question of a balanced paragraph.

A search over 12,000 random Latin texts with six edits each found it on 75, and finds none now.
