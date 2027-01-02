# Fonts

Typefaces drawn for Exact. An app that uses one copies its files, because the compiler reads a font only from the app's own `assets/` ([bundled fonts](../docs/site/pages/styles.md#bundled-fonts)).

| Family | For | Weights | Characters |
|---|---|---|---|
| Explain Sans | text | 400 to 700, upright and italic | all of the shared set |
| Explain Flat Narrow | text that should be as plain as a system font, in 88% of the width | 400 to 700 | all of the shared set |
| Extra Flat Narrow | menus, titles, buttons and headings beside Explain Flat | 400 | all of the shared set |
| Exeter | news articles and other long reading, in a serif | 400 to 700, upright and italic | the shared set without key signs |
| Extra | menus, titles, buttons and headings | 400 | all of the shared set |
| Exchequer Mono | code | 400 and 700, upright and italic | the shared set, line drawing, blocks, braille and prompt signs |
| Exterm | terminals, after the 9x15 font of the X Window System | 400 and 700 | those of Exchequer Mono |

The shared set covers the languages of Europe, Vietnamese, Pinyin, Turkish and Azerbaijani, Hausa, Yoruba and Ewe in the Latin alphabet; Greek; and Cyrillic for the Slavic languages, Kazakh, Kyrgyz, Tatar, Mongolian and Tajik. It has fractions, small raised and lowered figures, currency signs, arrows and key signs such as ⌘.

Copy the files you need into `assets/fonts/` and declare them:

```contract
font "Explain Sans":
  400 = "assets/fonts/ExplainSans-Regular.ttf"
  400 italic = "assets/fonts/ExplainSans-Italic.ttf"
  700 = "assets/fonts/ExplainSans-Bold.ttf"

font "Exeter":
  400 = "assets/fonts/Exeter-Regular.ttf"
  400 italic = "assets/fonts/Exeter-Italic.ttf"
  700 = "assets/fonts/Exeter-Bold.ttf"

font "Extra" = "assets/fonts/Extra-Regular.ttf"

font "Exchequer Mono" = "assets/fonts/ExchequerMono-Regular.ttf"

component App:
  view:
    column gap=8 padding=16 font-family="Explain Sans, system-ui":
      text "Chapter one" font-family="Extra, system-ui" font-size=24 font-weight=400
      text "Read this first." font-weight=700
      text "Then come back to it." font-style="italic"
      text "The council met for nearly six hours." font-family="Exeter, ui-serif" font-size=18
      text "let village = 3" font-family="Exchequer Mono, ui-monospace"
```

Extra is a strong companion to Explain Sans, with the same letter heights and line spacing. Its one style is weight 400, so set `font-weight=400` where the default is bolder.

Explain Sans and Exeter each have separate files for weights 400, 500, 600 and 700, each with an italic. Each family also has two variable fonts, which hold every weight from 400 to 700. Use them for a weight in between, such as 450, or when the app uses several weights. They replace the separate files:

```contract
font "Explain Sans":
  400 700 = "assets/fonts/ExplainSans-Variable.ttf"
  400 700 italic = "assets/fonts/ExplainSans-VariableItalic.ttf"

font "Exeter":
  400 700 = "assets/fonts/Exeter-Variable.ttf"
  400 700 italic = "assets/fonts/Exeter-VariableItalic.ttf"
```

The [uniform renderer](../contract/reference/APP-JSON.md#draw-the-app-with-exacts-renderer) uses Explain Flat Narrow and Extra Flat Narrow for text that names no font. Their files are in `explain-flat/narrow/` and `extra-flat/narrow/`. Other widths and the italics are not here yet.

Extra has no italic. Every character of Exchequer Mono has the same width, in all four styles.

## Narrower widths

Explain Sans, Extra, Exeter, Exchequer Mono and Exterm have two narrower versions for the same languages. Skinny fits the most words on a line, as in a list of video titles. Narrow lies halfway between Skinny and the normal width.

| Family | Narrow | Skinny | Weights of the narrower fonts |
|---|---|---|---|
| Explain Sans, Exeter | 88% | 76% | 400 to 700, upright and italic |
| Extra | 88% | 76% | 400 |
| Exchequer Mono | 91% | 83% | Narrow 400 and 700, Skinny 400 to 700; no italic |
| Exterm | 78% | 67% | 400 and 700 |

The numbers are the length of a line of text beside the normal width. They are in `narrow/` and `skinny/` in each family's folder, and each is a family of its own:

```contract
font "Explain Sans Skinny":
  400 = "assets/fonts/ExplainSansSkinny-Regular.ttf"
  700 = "assets/fonts/ExplainSansSkinny-Bold.ttf"

component Title:
  view:
    text "How a lighthouse keeper spends the winter" font-family="Explain Sans Skinny, system-ui" font-size=17 font-weight=700
```

Skinny letters are as tall as the normal ones but look smaller, so set them about a point larger where there is room. Skinny also has variable fonts of Explain Sans, Exeter and Exchequer Mono; Narrow does not.

In Exterm, `0` and `O` look alike. A terminal that can turn on OpenType features gets a dot in the zero from `zero`.

## Changing a letter

[LLP 1280](../llp/1280-typefaces-drawn-for-exact.rfc.md) says what these typefaces should be. Read it before changing a letter.

| Drawings | Folder | Build |
|---|---|---|
| Exeter | `exeter/source/` | `python3 fonts/exeter/source/build.py` |
| Exchequer Mono | `exchequer-mono/source/` | `python3 fonts/exchequer-mono/source/build.py` |
| Explain Sans | `source/` | `python3 fonts/source/build.py` |
| Extra | `source/extra/` | `python3 fonts/source/build_extra.py` |
| Narrow, Skinny and Exterm | `source/widths/` | `bash fonts/source/widths/build.sh` |

The numbers in folders such as `regular/` and `bold/` are the outlines, so changing a letter means changing its numbers and building again. Install the packages first, from the `requirements.txt` beside the drawings. For Exeter:

```sh
pip install -r fonts/exeter/source/requirements.txt
python3 fonts/exeter/source/build.py
```

Each build replaces the released font files. Unchanged drawings give the same bytes with the versions in `requirements.txt`.

Exeter blends its other weights from Regular and Bold, and from Italic and Bold Italic. The two of a pair must therefore make the same drawing calls with the same points. This tests a pair, then compares the variable font with the fixed weights:

```sh
cd fonts/exeter/source
python3 blend.py regular bold --check
python3 variable.py regular bold /tmp/exeter.ttf --check
```

The build slants the italics once, at the end, so draw them upright.

Narrow is blended from the normal width and Skinny. After a change to a letter of the normal width, build that family first and then the narrower widths.

All the families are under the SIL Open Font License 1.1, which lets an app bundle them. Each family's folder has the text in `OFL.txt`, and every font file carries the notice.
