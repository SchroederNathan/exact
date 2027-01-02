# LLP 1280: Typefaces drawn for Exact

**Type:** RFC
**Status:** Implemented, 2026-12-29
**Systems:** Fonts
**Related:** [LLP 1019](1019-fonts.rfc.md), [LLP 1280.000](1280.000-explain-sans.rfc.md), [LLP 1280.001](1280.001-extra.rfc.md), [LLP 1280.002](1280.002-exeter.rfc.md), [LLP 1280.003](1280.003-narrow-and-skinny.rfc.md), [LLP 1280.004](1280.004-exterm.rfc.md), [LLP 1280.005](1280.005-explain-flat-and-extra-flat.rfc.md)
**Governs:** `fonts/`

## Beauty comes first

These typefaces should be beautiful, and fonts that a person can love. Even a very plain one should have great innate beauty. This outranks everything else in this record: a typeface can meet every other requirement and still not be worth making.

Beauty and plainness do not conflict. A plain typeface has no ornament to be beautiful with, so its beauty is in the parts themselves:

- the tension of a curve, and where it turns;
- how a bowl leaves its stem, and how much white opens at the join;
- how the white inside `n` answers the white between `n` and `o`;
- how a paragraph lies on the page as an even, living texture.

Someone who looks closely should find that every part was cared for. Someone who does not look should only feel that reading is pleasant.

There are two ways to fail. A typeface can be **correct and lifeless**, with matching stems and tidy circles and no feeling in them. Checks and measurements push toward this one. Or it can be **charming**, with a quirk that is lovely once and tiresome by the hundredth time.

## The families

| Family | For | Design |
|---|---|---|
| Explain Sans | text | LLP 1280.000 |
| Extra | menus, titles, buttons and headings | LLP 1280.001 |
| Explain Flat | text as plain as a system font | LLP 1280.005 |
| Extra Flat | headings and buttons beside Explain Flat | LLP 1280.005 |
| Exeter | long reading, in a serif | LLP 1280.002 |
| Exchequer Mono | code | `fonts/README.md` |
| Exterm | terminals | LLP 1280.004 |

Explain Flat and Extra Flat are here in the Narrow width, and every other family also in the normal width and in Skinny (LLP 1280.003).

## Drawn from scratch

Every outline is drawn for its family. No existing font is opened, traced, measured or averaged to make one. A typeface is familiar because it uses the ordinary forms of letters, and it can do that and still be its own.

A measurement supports this. Take the share of two letters' combined area that they do not have in common, averaged over `a–z A–Z 0–9`, with both typefaces at one x-height and stem weight. Two faces from one design are 2% to 11% apart, and unrelated plain sans-serifs mostly 16% to 21%. Explain Sans is 21% from the nearest of 23 published sans-serifs, Extra 21% from the nearest of 13, and Exeter 25% from the nearest of 29 serifs. Treat a drawing under 10% as a derivative and do not use it. The measure is a check on a finished drawing and not a goal to draw toward.

## How a typeface is chosen

**Draw whole typefaces, independently.** Several designers work from one brief, which puts beauty first and sets no proportions, and none sees another's work. People and models cannot tell small variations apart, and beauty is a property of the whole.

**Judge blind.** The drawings carry random labels. Each judge looks at every drawing by itself, at reading sizes, in an interface and very large, before comparing. The questions are, in order: which is more beautiful, which draws less attention to itself in reading, and which is better made. A judge favours drawings that resemble its own, so use judges of more than one kind.

**One drawing is the base.** It supplies the proportions, weight, curves and rhythm, because those hold a typeface together and cannot be mixed. It may take an idea from another drawing, redrawn in its own terms. Outlines are never pasted in, and taking nothing is a good outcome.

**Refine one change at a time.** An editor proposes changes to a drawing it did not make, and a change stays only if the judges prefer it with the sides both ways round. Changes are accepted or refused and never averaged, because an average of tastes is correct and lifeless.

**A person chooses.** Agreement between models is evidence and not proof. They may share blind spots, so a person sees the finalists in use and decides.

These traps cost the most:

- **A judge can vote by position.** One picked the drawing labelled "A" in 12 votes out of 12. Count a vote only if the answer holds with the sides swapped.
- **Small votes cannot see the whole.** Changes that each won their vote left the round letters of a bold light and its diagonals dark. Look at the colour of whole pages after a round of small changes.
- **Whole pages hide single letters.** Judges asked whether each letter was sound passed a bold `p` with a pinched counter. Asked for the five weakest letters of the set, they named it. A review of letters must force a ranking.

## Growing a family

- **A bold is a drawing of its own.** It makes the same drawing calls as the regular with different numbers, so that every weight between them can be built. Accents and punctuation need redrawing too.
- **An italic is a drawing of its own**, with a bold italic as its second end.
- **A finished letter stays as it is.** Adding characters changes no outline, width or kerning that was there. An app's text must not move because the font learned another language.
- **Look at the weights in between.** A wrong match between two outlines shows only there, as a nick or a clipped corner.
- **One character set.** `fonts/README.md` lists the languages. A letter with the shape of a Latin one uses that drawing.

Each family has separate files for its weights, and variable fonts where it has more than two. An app that uses only Regular and Bold downloads about as much either way.

## Files

The released fonts are in each family's folder. Exact draws text with each platform's own rasterizer, so the drawings do not rely on special rendering at small sizes. Exterm also carries instructions that fit its letters to pixels.

A build with the packages in `requirements.txt` gives the released bytes, so a change to a drawing shows in exactly the files it affects. `uniform/` embeds some of these fonts and compares its drawing with stored pictures, so a change of one unit there needs new pictures in the same change.

All families are under the SIL Open Font License 1.1, which suits a font that is bundled with other people's apps. Every file carries the notice.

## Known limits

- No reader of Vietnamese, Greek, Cyrillic or the African languages has looked at those letters yet.
- The other forms that Bulgarian and Serbian readers may prefer are not drawn.
- Nothing is lighter than Regular or heavier than Bold.
