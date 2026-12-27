# Styles, fonts and icons

An attribute such as `padding=16` styles one element. A named style lets you share the same padding across cards and change their appearance on hover or press. The tables show which styles each host draws and which `exact check <host>` refuses. For named colours and lengths, see [Design tokens with Forma](forma.md). For transitions and animations, see [Motion and gestures](motion.md).

## Reusable styles

A `style` block names a set of attribute rows, written as on an element. A line can hold several rows. `class=Name` applies a style to an element.

- `style Raised = Card with:` starts from `Card`'s rows and adds its own.
- `style Badge(urgent: bool):` takes parameters, and a row can compute from them.
- `style=[Card, Badge(true)]` applies several styles, with arguments for a parameterized one. A later style wins over an earlier one, and the element's own attributes win over every style.
- `use Card from "./styles.contract"` brings in a style that another file declares. With `by platform` at the end of the line, a platform can have [rows of its own](#give-a-platform-its-own-styles).
- `with style(...)` gives the elements inside it attributes that children inherit: `color`, `font-size`, `font-weight`, `font-family`, `font-style`, `line-height`, `letter-spacing`, `text-align`, `color-scheme`, `direction` and `accent-color`. As in a browser, an `input` or `textarea` does not inherit `letter-spacing`. Set it on the field itself. On the web, a `textarea` takes the font family around it but not the size. An `input`, a `select` and a button with the browser's look keep the browser's font. Give any of them `font-family` and `font-size` to change it.

```contract
style Card:
  padding=16  border-radius=12  gap=8
  background-color="light-dark(#f1f3f5, #1c1f24)"

style Raised = Card with:
  border-width=1  border-style="solid"  border-color="light-dark(#d4dbe2, #2e4052)"

style Badge(urgent: bool):
  padding=4  border-radius=6
  background-color=(urgent ? "light-dark(#fee2e2, #7f1d1d)" : "light-dark(#dbeafe, #1e3a8a)")

component App:
  view:
    column gap=12 padding=16:
      column class=Raised padding=24:
        text "A raised card with its own padding"
      text "New" style=[Card, Badge(true)]
      with style(color="-exact-secondary-label", font-size=13):
        text "Updated today"
```

This app passes `exact check` on the web, iOS, Android, macOS and Linux.

`exact check` refuses a `class=` that names no style in the file or its imports (`lower-unknown-class`), a parameterized style without arguments or a plain one with parentheses (`syntax-style-args`), a computed row in a style without parameters (`contract-style-literal`), a row written as CSS, such as `padding: 8` (`syntax-expected-attr`), `@media (prefers-color-scheme: dark)` in place of `light-dark()` (`syntax-media-unsupported`), and an attribute in `with style(...)` that children do not inherit (`syntax-with-style-non-inherited`).

### Leave a property to the class

Pass a `number?` or `string?` to a CSS property that takes that kind of value. With `some(64)`, the card below is 64 pixels wide. With `none`, the class supplies its width of 120 pixels. If neither a class nor an earlier declaration sets the property, the element keeps its usual value.

```contract
style Card:
  width=120

component App:
  state maybeWidth: number? = none
  action narrow:
    maybeWidth = some(64)
  action reset:
    maybeWidth = none
  view:
    column:
      column class=Card width=maybeWidth height=8 background-color="blue"
      button "Narrow" press=narrow
      button "Reset" press=reset
```

You can also write `top=(open ? some("3px") : none)`. Use one kind of present value, either numbers or strings. A quoted `"none"` is a CSS keyword, as in `display="none"`. Each host's limits on computed values still apply.

### Size a component where it is used

A component can let each use set its size. It declares `style: sizing?` and writes `style=[style]` on its one outer element. The use passes a named style.

```contract
style Grow:
  flex=1  min-width=0

component App:
  view:
    column:
      row:
        Title(value="Japanese", style=[Grow])
        text "128"
      Title(value="Japanese")

component Title(value: string, style: sizing?):
  view:
    text value style=[style] white-space="nowrap" overflow="hidden" text-overflow="ellipsis"
```

The first title fills the space beside the count and ends in an ellipsis when it does not fit. The second has its natural width. No element is added around either.

- The style may set `width`, `height`, their `min-` and `max-` forms, `aspect-ratio`, `flex`, `flex-grow`, `flex-shrink`, `flex-basis`, `align-self`, `grid-column` and `grid-row`. Any other property is refused (`syntax-sizing-style`): set it inside the component.
- Conditions work as on an element: `style=[wide ? Grow : none]`. A parameterized style may compute a number, as in `style=[Column(width)]`. A percentage or a keyword is a literal or a choice between literals.
- In the component, a later style in the list wins over an earlier one, and the element's own attributes win over the style from the use. Write `style=[Default, style]` for a size that a use may replace.
- A component that starts with another component passes the style on: `Title(value=name, style=[style])`.
- No style of the app can be named `style` (`syntax-sizing-name`).
- `style` goes on one element that is always there (`syntax-sizing-place`). Put a `column` around a view that starts with an `if`, a loop or several elements.

### Keep the end of a long file name

On iOS, macOS, Android and Linux, `-exact-middle` puts the ellipsis in the middle of a line that is too long, so names that differ at the end stay apart.

```contract
component App:
  view:
    column width=200:
      text "https://example.org/courses/2026/autumn/lesson-01.pdf" white-space="nowrap" overflow="hidden" text-overflow="-exact-middle"
      text "https://example.org/courses/2026/autumn/lesson-02.pdf" white-space="nowrap" overflow="hidden" text-overflow="-exact-middle"
```

The `text` needs a literal `white-space="nowrap"` and no elements inside it. Screen readers and copied text have the whole line. The web, Windows and the terminal refuse the value: give the file name a `text` of its own there.

### Break a long word

A name or a link can be one word that is wider than its box. Give the `text` a `max-width` and `overflow-wrap="break-word"`:

```contract
component App:
  view:
    column width="12rem" align-items="flex-start":
      text "LongUnbrokenNameContinuesPastTheEdgeOfTheCard" max-width="100%" overflow-wrap="break-word"
```

- Without `max-width`, a text in a box with `align-items="flex-start"` is as wide as its longest word. A text that its box stretches, as a `column` does by default, needs no `max-width`. In a `row`, give the text `min-width=0`.
- Without `overflow-wrap`, the word runs past the edge of the text on the web. iOS and macOS break it there.
- `overflow-wrap="anywhere"` needs neither `max-width` nor `min-width`. `exact dev macos` compiles another host for it, which takes a few minutes the first time.

### Change a style with the width of the window

Give a style other values in a narrow or a wide window with `@media (max-width: …)` and `@media (min-width: …)`. The width is in pixels, and a window of exactly that width matches.

```contract
style Card:
  padding=16  border-radius=12
  background-color="light-dark(#f1f3f5, #1c1f24)"
  @media (max-width: 480px):
    padding=8  border-radius=0
  @media (min-width: 1024px):
    padding=32

component App:
  view:
    column class=Card testId="card":
      text "Milk" testId="milk"
```

This app passes `exact check` on the web, iOS, Android, macOS, Linux and Windows. In a window that does not match, a row in `@media` changes nothing: a `column` with `flex-direction="row"` for wide windows is a column in a narrow one. An element's own attributes win over the rows in `@media`, as they win over the rest of the style. An element also takes `@media` directly, among its attributes. iOS, Android, macOS, Linux and Windows refuse a `grid-template-columns` or `grid-template-rows` in `@media` (`style-binding.computed`). Write one list that fits its columns to the width, such as `repeat(auto-fill, minmax(160px, 1fr))`, or put a grid for each width under an `if`, as below. To show other elements in a narrow window, read `width` from [`exactViewport()`](../../@main/modules/BUILTINS.md#viewport-fields) and branch on it with `if`.

### Choose a style from state

Use `class=(selected ? Selected : Plain)` to choose between two styles. For more choices, nest conditions in either arm. Each arm names a style or uses `none` to leave the element unstyled. An element's own attributes still apply.

```text
text "Label" class=(size == "sm" ? Small : size == "md" ? Medium : none)
```

A choice can have up to 16 arms, including repeated names and `none`. The compiler checks every style name, even when a literal prop determines the choice at build time. If a style sets a prop such as `buttonStyle`, set it in every possible style or on the element itself.

Use `style=[Badge(urgent)]` to pass state to a parameterized style. iOS, Android, macOS and Linux accept both forms. On the web, run `exact check web` to see which rows can change with state.

### Set the height of a line

A bare number in `line-height` is a multiple that each element applies to its own font size. `em` and a percentage are a length of the element that has the property, and the elements inside inherit that length, as in CSS.

| `line-height` on a 20 px `column` | Its own lines | A 40 px `text` inside |
|---|---|---|
| `1.5` | 30 px | 60 px |
| `"1.5em"` or `"150%"` | 30 px | 30 px |
| `"24px"` | 24 px | 24 px |

A number suits text of several sizes.

On iOS and macOS, `line-height="-exact-gap(4px)"` puts room between lines and leaves each line the height that its text style or font gives.

```contract
component App:
  view:
    column gap=12 padding=16 font="-exact-body" line-height="-exact-gap(4px)":
      text "山"
      text "山\n川\n海" white-space="pre-line"
```

The first label is as high as without the gap, and the second is 8 points higher, at every text size. Lines that wrap get the same room. The elements inside inherit the gap. As with any `line-height`, an element with its own `font` or `line-height` starts anew. `1lh` is then the height of a line and the gap after it. `exact check` refuses the value for the other targets, where `line-height=1.5` gives every line a height.

### Reserve room for lines of text

In a size, padding, margin or inset, `lh` is the line height of the element that has the property. A label with `min-height="2lh"` keeps two lines of room in its own font, so a control under it stays in place when the text is empty, short or wrapped.

```contract
component App:
  state meaning = ""
  action show:
    meaning = "Bone"
  view:
    column gap=8 padding=16:
      text meaning font="-exact-body" line-clamp=2 min-height="2lh"
      button "Show" press=show
```

The room follows the reader's text size, a `line-height` that the element sets, and a font that changes under the same text. `min-height="calc(2lh + 4px)"` adds to it. `line-clamp` stays a limit of its own: without it a longer text takes the lines it needs. A text that it cuts ends in an ellipsis on the web, iOS, macOS, Android and Linux. In a terminal app `lh` is one row of cells. In other properties, such as `gap`, `1lh` is 16 px.

### Shrink a text to its box

`text-fit="shrink 50%"` draws a text that is too large for its box at the largest size that fits, down to half of its font size.

```contract
component App:
  state sentence = "A long flashcard sentence that wraps across lines and should shrink to fit"
  view:
    column width=200 gap=12 padding=16:
      text "1,204,331 ml" font-size="2rem" white-space="nowrap" text-fit="shrink 50%"
      text sentence font-size="1.5rem" line-clamp=2 text-fit="shrink 50%"
      text sentence font-size="1.5rem" max-height="4rem" text-fit="shrink 50%"
```

| Host | A line with `white-space="nowrap"` | A text that wraps |
|---|---|---|
| iOS, macOS | shrinks | shrinks |
| Web | shrinks | keeps its font size and is cut off |
| Android, Linux, Windows | shrinks | `exact check` refuses `text-fit` |

On iOS and macOS, a text that wraps shrinks until three things hold:

- It has no more lines than its `line-clamp`.
- It is no higher than its box, if the box has a `height` or a `max-height`. In a `column` of a fixed height, `min-height=0` on the text lets the column bound it.
- No word is wider than the box, unless `overflow-wrap` lets a word break.

A text that is still too large at the limit is cut off there. The `text` elements inside a paragraph shrink by the same share as the paragraph. `exact check` refuses `markup` and images in it. The size follows the words, the box and the reader's text size.

The host measures a text that wraps 15 to 35 times to find its size, and again only when one of these changes. In a virtualized list, that happens for the rows near the screen.

For a web app, choose a `font-size` that fits a text that wraps. `exact check web` names the first such text with a `line-clamp`, a `height` or a `max-height`.

### Fit a corner to the box around it

On iOS, macOS, Android, Linux and Windows, `border-radius="-exact-concentric"` gives a box corners that run parallel to the corners of the card it stands in.

```contract
component App:
  view:
    column border-radius=24 padding=8 background-color="-exact-secondary-background":
      view height=160 border-radius="-exact-concentric" background-color="AccentColor"
```

The inner radius is 16, the radius of the card less the 8 points between the two edges. It changes with the padding and with the card.

- The nearest box around with a round corner counts, also the card of a grouped list. Boxes between the two only add distance.
- Each corner has its own distance to the two sides that meet there. Where they differ, the corner is an ellipse; Android draws a circle there, with the horizontal radius.
- A corner as far away as the radius is square. For a least radius, write `border-radius="max(6px, -exact-concentric)"`.
- A `dialog` or a popover does not follow the box that declares it. Transforms and scrolling change no radius.
- `exact check` refuses the value on the web and in the terminal. Write the difference there, such as `border-radius=16`.

### Cast a shadow from text or artwork

`box-shadow` follows the box of an element. To follow the letters of a label, use `text-shadow`. To follow everything that an element draws, including its children, use `filter` with `drop-shadow()`.

```contract
component App:
  view:
    column gap=16 padding=16:
      text "12" font="-exact-title1" text-shadow="0 1px 3px light-dark(#00000066, #000000cc)"
      row gap=8 filter="drop-shadow(0 2px 4px #00000066)":
        image "symbol:add" alt=""
        text "New"
```

The web and iOS draw both shadows. `exact check` refuses them on macOS, Android, Linux and Windows, and a terminal app cannot draw them. On macOS and Android, put a `box-shadow` on a box instead. On Linux, Windows and in a terminal, set the text on a contrasting `background-color`.

iOS draws one of these shadows for each element:

- Put `text-shadow` on a `text` that is not inside another `text` and has no elements inside it. For a button, a container or a `text` with elements inside it, put `drop-shadow()` on the outer element. iOS refuses both shadows on a `text` inside another `text`.
- To stack two shadows, put a `drop-shadow()` on an element around the one that has the first shadow.
- To combine a shadow with `blur()`, put the `blur()` on the inner element and the `drop-shadow()` on an element around it. iOS refuses a `blur()` around an element that has a shadow.
- An element that clips or scrolls cannot cast either shadow. This includes `scroll`, `list` and any `overflow` other than `visible`. Put a `drop-shadow()` on an element around it.

### Blur a picture

Put `filter="blur(16px)"` on an `image` to blur it. This works on the web, iOS and Android. Here a button switches between the blurred picture and the sharp one:

```contract
component App:
  state clear = false
  action toggle:
    clear = !clear
  view:
    column gap=12 padding=16:
      image "https://example.com/cover.jpg" alt="" width=320 height=180 object-fit="cover" filter=(clear ? "none" : "blur(16px)")
      button (clear ? "Blur" : "Show") press=toggle
```

- Write each value out, as above. `exact check` refuses a radius computed from state that changes, such as ``filter=`blur(${size}px)` ``, on the web, iOS and Android.
- On iOS and Android, use a single `blur()` with a radius from 0px to 64px.
- On iOS, `blur()` also works on a standalone `text` that has no handlers, padding, background or border.
- On iOS, `blur()` also works on an empty box. The box can set only `width`, `height`, `background-color`, `align-self`, `opacity` and one `border-radius` for all corners, as a fixed length and not a percentage. Write its `filter` as one fixed value, and give it no handlers. `exact check ios` refuses `blur()` on a `button` and on a box with children.
- Android accepts `filter` only on an `image` that is not a `symbol:` icon, and only to blur it.
- To blur a background on iOS or Android, blur an `image` behind the content.
- `exact check` refuses `filter` on macOS, Linux and Windows, and a terminal app cannot draw it. On macOS, Linux and Windows, use a picture file that is already blurred.

### Layer gradients behind a container

`background-image` takes up to four gradients, separated by commas. The first one paints above the others. This card puts a glow over a diagonal gradient:

```contract
component App:
  view:
    view height=160 background-image="radial-gradient(circle at 25% 50%, #ffffff66, transparent 70%), linear-gradient(45deg, navy, teal)"
```

This app passes `exact check` on the web, iOS and macOS. Each host takes different gradients:

- **iOS and macOS** draw linear and radial layers.
- **Android** draws one linear gradient. Keep only the `linear-gradient()` layer there. To ship both versions in one app, choose by platform as in the example below.
- **The web** also draws `conic-gradient()`, `repeating-linear-gradient()`, stops in `px`, system colors such as `AccentColor` in a stop, and an `in <space>` interpolation clause (such as `in oklch`) between plain sRGB colors.
- **Linux, Windows and terminal apps** refuse `background-image`. Use `background-color` instead.

On iOS, macOS and Android, each gradient can expand to at most 16 stops (stops after `0%` or before `100%`, `transparent` stops and transitions between different nonzero alphas add extra stops). Write stop positions as percentages or omit them, and use fixed colors or `light-dark()`. These hosts accept `background-image` only on box containers such as `view`, `column` or `row`, and refuse it on other elements such as `text`, `button` or `scroll`. Put it on a container around the element.

Write each `background-image` as a complete literal. To switch gradients, choose between complete literals, as in `background-image=(on ? "linear-gradient(45deg, navy, teal)" : "linear-gradient(90deg, navy, teal)")`. `exact check` refuses an interpolated angle or color on the web and iOS, built macOS and Android apps cannot parse one at run time (see [Diagnose a style refusal](platforms/android.md#diagnose-a-style-refusal)), and the web also refuses a gradient read from a string state.

This app reads the platform from [`exactPage()`](../../@main/modules/BUILTINS.md#read-the-time-the-screen-and-the-page) to draw one gradient on Android and both layers on the web, iOS and macOS:

```contract
type Page = { platform: string }

component App:
  resource page = exactPage() as shape Page
  view:
    column:
      if page.platform == "android":
        view height=160 background-image="linear-gradient(45deg, navy, teal)"
      else:
        view height=160 background-image="radial-gradient(circle at 25% 50%, #ffffff66, transparent 70%), linear-gradient(45deg, navy, teal)"
```

## Give a platform its own styles

Declare the style for every platform in one file, and again in a file beside it that is named after the platform:

```text styles.contract
style Surface:
  background-color="-exact-secondary-background"
```

```text styles.ios.contract
style Surface:
  backgroundMaterial="glass"
  background-color="transparent"
```

A `use` line with `by platform` loads the platform's file when there is one:

```contract
use { Surface } from "./styles.contract" by platform

component App:
  view:
    column class=Surface padding=16:
      text "Hello"
```

An iOS build reads `styles.ios.contract`, and every other build reads `styles.contract`. The suffix is `ios`, `macos`, `tvos`, `android`, `web`, `linux` or `windows`. Both files must declare each name in the line, and a style takes the same parameters in both. Any declaration that a `use` line can name works in the same way: a component, a `fn`, a `type`, an `enum`, `data` or `keyframes`. A `fn` can have another body, and `data` other content.

A platform's file can also `use` a package that the other files do not. List the package in `packages` in `app.json`. A build links it only if its own files use it.

To test a platform's own file, [run the tests as that platform](testing.md#run-the-tests-as-another-platform).

## Publish a value to a web stylesheet

Declare a [CSS custom property](https://www.w3.org/TR/css-variables-1/) on a built-in element that takes styles. On an SVG, put it on `svg` itself. Shapes inside it cannot declare one. On an app-owned native view such as `map-view`, `--accent` is a module prop.

The web build publishes the property in the element's style. A stylesheet can read it on that element or a descendant, and a browser test can read it with `getComputedStyle(element).getPropertyValue("--slider-progress")`.

```contract
component App:
  state progress = 42
  action advance:
    progress = 75
  view:
    column:
      box width=200 --slider-progress=`${progress}%`:
        box id="fill" height=4 background-color="AccentColor"
      button "Advance" press=advance
```

Put `#fill { width: var(--slider-progress, 0%) }` in `assets/slider.css` and add `{"link":{"rel":"stylesheet","href":"/assets/slider.css"}}` to `host.web.head` in `app.json`. The fill starts at 84 pixels and grows to 150 when you press Advance.

- Use lowercase letters, digits and hyphens after `--`. Exact reserves `--exact-*` and `--x-*`. Navigation and sheets also reserve `--route-width`, `--sheet-width`, `--sheet-height`, `--sheet-side`, `--sheet-end` and `--sheet-clear`.
- Supply a string, a unitless number or an option of either. For a constant percentage, write `box width=200 --slider-progress=42%:` above the child. Use `none` or `""` to remove the declaration. For a boolean, write `--dragging=(dragging ? 1 : 0)`.
- Choose the value on the element. Keep the declaration outside `style`, `@media`, state blocks such as `:hover` and parts such as `::backdrop`.
- Give one CSS value with balanced quotes and brackets. Functions, parentheses, brackets and braces can nest up to 64 levels. Omit `<` and top-level `;`, `}` and `!`. The compiler refuses an invalid literal. The page omits an invalid computed value, including text with a NUL character.

If a component writes `box --badge=tint`, passing `tint="var(--ink)"` leaves `var(--ink)` for the browser to resolve. This also works through an imported component.

To draw the fill on every host, give the inner box `width="var(--slider-progress, 0%)"`. The same declaration on the outer box supplies the percentage. You can omit the stylesheet and its link.

A style row reads the nearest declaration on its element or an ancestor, through components and slots. Write the read in the row, or pass `"var(--slider-progress)"` as a component argument or prop default for the row that uses the prop. A `derive`, state, function, `let` or `for` has no element to read from, so Exact refuses a row that gets the reference from one. Text that no style row uses is left as written.

To refer to another property in a declaration, write the reference in a string literal, as in `--fill="var(--slider-progress)"` or `--fill="calc(var(--slider-progress) + 1px)"`. The reference reads the value where `--fill` is declared. Exact refuses cycles, and a reference inside a computed value such as `? :` when a style row reads the property.

When a value is `none` or `""`, Exact tries the next declaration outward, then a [design token](forma.md) of that name, then the fallback. If none supplies a value, the row clears. If the property is declared only in another branch, provide a fallback or a token. A name the app never declares is an error even with a fallback.

`contract migrate` keeps declarations and reads as written, in [older files](migrate.md#update-contract-files) too.

## States

A state block restyles an element while it is in that state. Write it in a style or under an element, as `:hover:` on its own line with its rows indented below.

| State | When | Rows |
| --- | --- | --- |
| `:hover`, `:focus-visible` | The pointer is over the element, or it has keyboard focus. | `background-color`, `color`, `border-color`, `opacity`, `box-shadow`, `scale`, `outline` and its longhands |
| `:active` | The element is pressed. | `background-color`, `color`, `cursor`, `opacity`, `scale` |
| `:disabled`, `:checked` | `disabled` is true, or `checked`, `aria-checked`, `aria-selected` or `aria-pressed` is true. | `background-color`, `color`, `border-color`, `opacity`, `box-shadow`, `-exact-tint-color` |

On the web, `:hover` rows apply only on a device whose pointer can hover, so a tap on a phone doesn't leave them on. `:hover` and `:focus-visible` rows are literals. `:focus`, a combined state such as `:hover:active`, and a second block for the same state are refused (`syntax-state`).

```contract
style Tool:
  padding=8  border-radius=8  background-color="light-dark(#f1f3f5, #1c1f24)"
  :hover:
    background-color="light-dark(#e5e7eb, #2a2f36)"
  :focus-visible:
    outline="2px solid AccentColor"
  :active:
    background-color="light-dark(#d1d5db, #374151)"

component App:
  state count = 0
  action cut:
    count = count + 1
  view:
    button class=Tool press=cut:
      text "Cut"
```

This app passes `exact check` on the web, iOS, macOS and Android, so one style serves all four. The web and Android draw the `:hover` look, and only the web draws the `:focus-visible` look. The other hosts accept both and show the resting style. To show a hover look on a Mac, set a state from the element's [`hover` event](interactions.md#gestures-and-pointer-events) and choose the colour from it. Linux draws a `:hover` look too, but refuses this app for its `:active` look.

On Android and Linux, `:hover` shows while a pointer is over the element or anything inside it, and none of your app's code runs for it. On Android the pointer is a mouse, a trackpad or a stylus, so a tap never leaves the look on. The look follows the content: when a list scrolls under a still pointer, the row that arrives takes it. A disabled element doesn't show one. While the element is pressed on Android, its `:active` rows go over its `:hover` rows.

A `:hover` look appears and goes away at once, unless the element has a [`transition`](motion.md#animate-a-change-with-transition) for that property. On Android that eases `opacity` and `scale` only, and the colours change at once. A `color` in `:hover` also reaches the text inside that inherits it. Android and Linux don't draw a `:hover` block on a `text` inside another `text`.

| State | Web | iOS | macOS | Android | Linux |
| --- | --- | --- | --- | --- | --- |
| `:hover` with `background-color`, `color`, `border-color`, `opacity` or `scale` | Yes | Not yet | Not yet | Yes | Yes |
| `:hover` with `box-shadow` or `outline` | Yes | Not yet | Not yet | Not yet | Not yet |
| `:hover` with `#name:`, a child's rows | Yes | Not yet | Not yet | Yes | Yes |
| `:focus-visible` | Yes | Not yet | Not yet | Not yet | Not yet |
| `:active` with `background-color` | Yes | Yes | Yes | Yes | Refused |
| `:active` with `opacity` or `scale` | Yes | Yes | Yes | Yes | Refused |
| `:active` with `color` or `cursor` | Yes | Refused | Refused | Refused | Refused |
| `:active` with `#name:`, a child's rows | Yes | Yes | Not yet | Yes | Refused |
| `:disabled`, `:checked` | Yes | Yes | Yes | Yes | Yes |

### A child in its parent's state

A state block under an element can also restyle something inside it, such as the dot of a row while the row is pressed. Give the child an `id`, and write its rows under `#` and that name:

```contract
component App:
  state chosen = "Small"
  action choose(size: string):
    chosen = size
  view:
    column role="radiogroup" aria-label="Size":
      for size in ["Small", "Large"] key=size:
        row press=choose(size) role="radio" aria-checked=(chosen == size) aria-label=size gap=8:
          :hover:
            #dot:
              opacity=0.7
          :active:
            #dot:
              background-color="GrayText"
              scale=0.8
          view#dot width=16 height=16 border-radius=8 background-color=(chosen == size ? "AccentColor" : "ButtonFace")
          text size
```

Each row restyles its own dot, and so does each use of a component. The child can be any depth inside the element, in an `if` too, but it is written in the same component and not in a `for` of its own. A name that isn't there is refused, with the names that are (`syntax-state`).

A child takes the rows of `:hover`, `:focus-visible` and `:active` from the table above, as literals. `:disabled` and `:checked` are states your app knows, so choose the child's value there, as the dot's colour does here. If the child has the same state block itself, its own rows win on the web. On Android and Linux such a child takes only the rows of its own `:hover` block. A native control's states restyle no child, a list's row takes `:active` only, and a named child can't be a native control, a run inside a paragraph or a shape in an `svg` (`lower-state-target`). Put one of those in a `view` with the name.

A component that you use more than once needs a name that nothing else refers to: an `id` that `aria-labelledby` or a link points at has to be the only one on the page.

The child's `opacity` and `scale` replace the ones it rests at, so a dot with `scale=0` can appear when the row's `:active` says `scale=1`. iOS and Android play the press without running a line of your app. They show one press on an element, so `exact check` refuses `:active` rows of its own on a child that an element's `:active` names, and a child that two elements name. A child's pressed `scale` is one number from 0 up there.

A press eases `opacity` and `scale` in and out over 120 ms, or changes them at once with reduced motion. On the web, a `transition` on the element replaces that timing.

"Not yet" means that `exact check` accepts the look and the host shows the resting style. A native button, one without its own background, border or corner radius, keeps the platform's states: it takes `:active` only, and other states on it are refused with `lower-state-target`. So is `:checked` on `input type="checkbox"`. The [controls reference](controls.md) says when a button is native.

## Parts

A part block styles a piece of an element that has no element of its own. Write it like a state, with two colons: `::placeholder:`.

| Part | On | Rows |
| --- | --- | --- |
| `::placeholder` | A text field | `color` |
| `::selection` | Text | `color`, `background-color` |
| `::slider-track`, `::slider-fill` | `input type="range"` | `background-color`, and the track's `height` |
| `::slider-thumb` | `input type="range"` | `width`, `background-color`, `box-shadow`, and a `transition` of `box-shadow`. `:hover::slider-thumb` and `:active::slider-thumb` take `box-shadow`. |
| `::backdrop` | `dialog` | `background-color`, `backdrop-filter` |
| `::color-swatch` | `input type="color"` | `border-width`, `border-radius` |

Slider parts take a literal `#RRGGBB` or `#RRGGBBAA` for `background-color`. Widths, heights and radii are whole pixels. `::before` and `::after` are refused (`syntax-part`).

```contract
component App:
  state query = ""
  action search(v: string):
    query = v
  view:
    column gap=12 padding=16:
      input value=query input=search placeholder="Search" aria-label="Search":
        ::placeholder:
          color="light-dark(#6b7280, #9ca3af)"
      text "Select this text":
        ::selection:
          background-color="light-dark(#bfdbfe, #1e3a8a)"
```

A placeholder colour can follow state, such as `color=(invalid ? "#bc002d" : "#6b7280")` for an empty field that fails a check.

This app passes `exact check` on the web, iOS, Android and macOS. Linux refuses `::selection`.

| Part | Web | iOS | macOS | Android | Linux |
| --- | --- | --- | --- | --- | --- |
| `::placeholder` | Yes | Yes | Yes | Yes | Yes |
| `::selection`, `::slider-*` | Yes | Not yet | Not yet | Not yet | Refused |
| `::backdrop` | Yes | Refused | Refused | Refused | Refused |
| `::color-swatch` | Yes | Not yet | Not yet | Not yet | Refused |

"Not yet" means that `exact check` accepts the part, but the host does not draw it. A terminal app draws a hint in its `::placeholder` colour, or the nearest one that the terminal has.

### Dim the page behind a web dialog

Set `background-color` in a `::backdrop` block on the dialog or in a reusable style. The same colours work as on the panel, including hex values, `light-dark()` pairs and [Forma colour tokens](forma.md). A row on the dialog overrides the same row in its style. For blur, set `backdrop-filter` to a single `blur()` from 0px to 64px.

```contract
style Editor:
  ::backdrop:
    background-color="light-dark(#00000066, #00000099)"
    backdrop-filter="blur(6px)"

component App:
  action show:
    showModal("editor")
  view:
    column:
      button "Open" press=show
      dialog id="editor" class=Editor aria-label="Edit draft":
        input aria-label="Draft"
```

The backdrop follows the dialog’s colour scheme. Switching to dark changes the tint from 40% to 60% black while the field keeps focus and its draft. Set `color-scheme="dark"` on the dialog to keep the darker tint in both schemes.

## Style or press words in a paragraph

Put `text` inside a `text`. Each inner `text` keeps its own font, color and action, and the words wrap as one paragraph:

```contract
component Entry:
  state shown = false
  action show:
    shown = !shown
  view:
    column padding=16 gap=12:
      text:
        text "Read the "
        text "house rules" role="link" color="LinkText" press=show
        text ", fill in the "
        text "marked" font-weight=600 background-color="light-dark(#ffe58f, #5c4a00)"
        text " fields, or ask for "
        text "help" href="https://example.com/help"
        text "."
      if shown:
        text "No shoes on the mats."
```

A `text` with `press` needs a `role`. A `button` or `link` cannot go inside a `text`.

| On an inner `text` | Web, iOS, macOS | Android | Linux | Windows |
| --- | --- | --- | --- | --- |
| Font, weight, `color`, underline | Yes | Yes | Yes | Yes |
| `background-color` | Yes | Yes | Not drawn | Yes |
| `padding-left`, `padding-right` | Yes | No | No | No |
| `border` | Yes | No | No | No |
| `href`, or `press` with a `role` | Yes | Yes | No | No |

`exact check` does not report the missing ones yet. On iOS and macOS, a percentage and the padding above and below an inner `text` have no effect. They draw only `solid` and `inset` borders there, and `exact check` refuses the others. To open a card beside a word under the pointer, see [Place a card beside the hovered element](interactions.md#place-a-card-beside-the-hovered-element). Give marked words a weight or color as well, and on Linux and Windows put a `button` or `link` beside the paragraph.

### Put a symbol in front of a word

On the web, iOS and macOS, an `image` with a `symbol:` source can stand inside a `text`, or inside one of its inner `text`s:

```contract
component Status:
  view:
    text:
      text "The build is "
      text background-color="-exact-fill" border="1px solid -exact-separator" border-radius=6 padding="0 6px 0 4px":
        image "symbol:star" width=12 height=10 color="AccentColor" aria-label="Starred"
        text " ready"
      text "."
```

Write `width` and `height` in px. The symbol stands on the baseline of its line and wraps with the word behind it. A symbol taller than the letters does not make the line taller on iOS and macOS. Screen readers say its `aria-label`, and copied text leaves it out.

On iOS and macOS, `exact check` refuses any other image there, and a margin or an action on the symbol. Android, Linux and Windows refuse every `image` inside a `text`. Put those images beside the `text`.

## Font sizes

A plain number, such as `font-size=14`, is the same size on every host and ignores the reader's text size. A size in `rem` follows it, where the host has one. `1rem` is the platform's body size: 16 on the web and Android, 17 on iOS and 13 on macOS, before the reader changes it. The same `rem` text is therefore smaller on a Mac, like the text of other Mac apps. To set a floor, write `font-size="max(14px, 0.875rem)"`.

## Font smoothing on a Mac

macOS thickens the strokes of text as it smooths them. To draw text without that, set `-webkit-font-smoothing="antialiased"` on the text or on a box around it. Set `"auto"` on a box inside to bring the thicker strokes back.

```contract
component App:
  state note = ""
  view:
    column -webkit-font-smoothing="antialiased" padding=20 gap=12:
      text "Thinner strokes"
      input bind=note placeholder="Thinner too" aria-label="Note"
      column -webkit-font-smoothing="auto":
        text "As the system draws it"
```

On the web and in a macOS app this covers text, inputs, text areas and their placeholders. The titles of native macOS buttons and selects keep the system's drawing. iOS, Android, Linux and Windows accept the property and draw text the same with or without it.

## Bundled fonts

A `font` declaration, outside any component, bundles a font file with the app. Name the family in `font-family`, in a style or on an element, with a fallback after it, such as a generic family: `system-ui`, `ui-sans-serif`, `sans-serif`, `ui-serif`, `serif`, `ui-monospace`, `monospace` or `ui-rounded`.

```contract
font "Inter" = "assets/fonts/InterVariable.ttf"

style Body:
  font-family="Inter, system-ui"  font-size=16

component App:
  view:
    column gap=8 padding=16:
      text "Chapter one" font-family="Inter, system-ui" font-weight=700
      text "The text of the chapter, in Inter." class=Body
```

This app passes `exact check` on the web, iOS, Android, macOS and Linux.

- The one-line form reads the weights from a variable font's `wght` axis. A font without that axis is weight 400.
- The block form, `font "Inter":`, gives one file per line for a weight or a range of weights, with `italic` for an italic face: `400 = "assets/fonts/Inter-Regular.ttf"`, `700 italic = "assets/fonts/Inter-BoldItalic.ttf"` or `100 900 = "assets/fonts/InterVariable.ttf"`.
- `app.json` needs no entry. A Forma `family` token can name the bundled family: `family.text = "Inter", system-ui`.

`exact check` refuses a path that is absolute, uses `..` or is outside `assets/` (`lower-font-path`), a file that is not TTF or OTF, such as WOFF2 (`lower-font-format`), a missing file (`lower-font-unreadable`), a family that repeats a generic or declared family (`lower-font-duplicate`), and a weight outside 1 to 1000 or a range that runs backwards (`syntax-font-weight`).

Declare the TTF or OTF file even if you have a WOFF2 copy. The web build encodes each face as WOFF2 and loads it with `@font-face` and `font-display: swap`. iOS and macOS register the files with Core Text. Keep font files in `assets/fonts/` so macOS (`ATSApplicationFontsPath`) and Android bundle them. Android takes up to 32 MiB a face and 128 MiB in all. Linux accepts the declaration, but does not load bundled font files yet.

## Reserve space for changing text

### Show a loading placeholder

Keep the title visible. Give each sample its final font and put the fill on the surrounding column. Hiding the column would hide the fill too.

```text
row align-items="baseline" gap=6:
  text "Distance"
  if loading:
    column background-color="-exact-tertiary-fill" border-radius=4:
      text "888" font="-exact-large-title" visibility="hidden"
    column background-color="-exact-tertiary-fill" border-radius=4:
      text "km" font="-exact-body" visibility="hidden"
  else:
    text value font="-exact-large-title"
    text "km" font="-exact-body"
```

On the web, iOS, Android and macOS, each sample keeps its width and baseline while staying out of the accessibility tree. The [numeric readout](../../@main/contract/reference/docs/recipes/numeric-readout.md#show-a-loading-placeholder) replaces both samples with readable text. On Linux and Windows, use `progress aria-label="Loading distance"` in the loading branch.

### Keep a button as wide as its longest title

Name the titles a button can show in `-exact-sizing-titles`. It takes a list of one-line strings, written or computed.

```text
button (revealed ? "Hide" : "Reveal character") press=toggle
  -exact-sizing-titles=["Hide", "Reveal character"]
```

The button is as wide as the longest of these titles and its own, in its current font, style and control size. On iOS, macOS, Android and Windows its height comes from the tallest. On the web, every space in a named title counts. An authored `width` wins. `text-align` places the shown title, except on Windows, which centers it. VoiceOver, copy and Find read only the shown title. The button must show one `text`, itself or in an `if`. It can show one symbol beside the text, and the width holds the symbol and the `gap` you write once. The symbol has to stay the same: write the `image` outside every `if`, with one literal source. A Linux button already has one size for every title, and iOS sizes a button in a native bar itself. See the [exercise row](../../@main/contract/reference/docs/recipes/content-design.md#keep-the-next-button-in-place). If the button can take all the remaining space in a full-width row, use `flex=1 min-width=0`.

## Icons and symbols

`image "symbol:<name>"` draws an icon. `color` paints it, and `font` sets its natural size: `font="-exact-title1"` follows the reader's text size. `width` and `height` size its box. A symbol comes from one of three sources:

- `symbol:<role>` names an icon that each host draws from its own set, such as `add`, `search` or `heart-fill`. Run `contract vocab symbol` for the full list. An unknown role on an `image` is refused with `lower-attr-value`. In data that an image may read, such as a record's field, it warns with `lower-symbol-unknown`. Another name for a role, such as `gearshape`, warns with `lower-symbol-alias` in either place.
- `symbol:sf/<name>` names an SF Symbol. If the name matches a Forma icon or a role, the compiler uses that icon or role and warns with `lower-symbol-alias`. For example, `symbol:sf/gearshape` becomes `symbol:settings`. For other SF Symbols, `exact check` warns with `lower-symbol-platform` about hosts listed under `host` in `app.json` that leave the image blank. `exact check <host>`, such as `exact check web`, limits this warning to that host.
- `symbol:icon.<name>` is an icon token from the `icons` block of `app.forma` (see [Design tokens with Forma](forma.md)), such as `icon.split = icon(sf "rectangle.split.2x1", svg "icons/split.svg")`. `sf` names an SF Symbol, and `svg` names a file under `assets/` by its path there.

On iOS and macOS, a symbol that points along the line, such as `symbol:forward-chevron`, points left under `direction="rtl"`, in a native button and in a pill too. On Linux, `symbol:back` and `symbol:forward` turn around there too.

To change a symbol, write each one in the image's source, as in `image (liked ? "symbol:heart-fill" : "symbol:heart") alt=""`. On the web, the name can also come from [a state, a record](../../@main/web/ELEMENTS-AND-STYLES.md#text-dates-images-and-lists) or a function call. To choose between a symbol and a file, use two images and an `if`, because the web can refuse a source that lists both.

This `app.forma` declares the icon for the app below:

```forma
forma icons

icons
  icon.split = icon(sf "rectangle.split.2x1", svg "icons/split.svg")
```

```contract
component App:
  view:
    row gap=16 padding=16 align-items="center":
      image "symbol:add" aria-label="Add"
      image "symbol:icon.split" aria-label="Split view" font="-exact-title1"
      image "symbol:icon.split" aria-label="Split view" width=24 height=24 color="AccentColor"
```

With a template SVG at `assets/icons/split.svg`, this app passes `exact check` on the web, iOS, Android, macOS, Linux and Windows. A template SVG holds filled `<path>` elements in one opaque colour under the `<svg>`'s `viewBox`, all with one `fill-rule` (`nonzero` or `evenodd`), and no stroke, transform, opacity or other element. It is at most 64 KiB. When `app.json` lists hosts under `host`, `exact check` refuses an icon that one of them cannot draw (`forma-icon-missing`): an icon with `sf` alone needs an `svg` for the web, Android, Linux and Windows.

| Source | Web | iOS | macOS | Android | Linux | Windows |
| --- | --- | --- | --- | --- | --- | --- |
| `symbol:<role>` | Yes | Yes | Yes | Yes | Yes | Yes |
| `symbol:icon.<name>` with an `svg` | Yes | Yes | Yes | Yes | Yes | Yes |
| `symbol:sf/<name>` with no matching icon or role | Refused | Yes | Yes | Not yet | Refused | Refused |

### Scale a symbol and badge with Dynamic Type

Set `font` on the `row` because a font on `text` alone leaves its siblings unchanged. Leave `width` and `height` off the symbol so it takes its natural size from the row’s font size and weight.

```contract
component App:
  view:
    row font="-exact-headline" gap=8 align-items="center":
      image "symbol:mail" aria-hidden=true
      text "Unread mail"
      view width="1em" height="1em" border-radius="0.5em" background-color="AccentColor"
```

From the default to the largest text size on iOS 27.3, the `1em` badge grows from 17 to 53 points with `-exact-headline` and from 12 to 43 with `-exact-caption1`.

## Spacing that follows text direction

Use `padding-inline` and `margin-inline` to give both sides one value or to set the start and end separately. Start is left in `ltr` and right in `rtl`. Each element inherits `direction` unless it sets its own.

```contract
component App:
  view:
    column direction="rtl":
      column padding-inline="12px 4px" margin-inline-start=8:
        text "Account"
```

The inner column has 12px of padding and 8px of margin on the right, with 4px of padding on the left. Changing the outer column to `direction="ltr"` swaps the sides.

An app can compute the value, as in `direction=(arabic ? "rtl" : "ltr")`. An open page then turns when `arabic` changes. On iOS and macOS the page keeps its scroll position, and a field that a person is editing keeps the focus and the text.

On the web, iOS, macOS, Android, Linux and Windows, `direction="rtl"` also mirrors sliders, progress bars and switches. A slider then has its lowest value at the right, and a drag to the left raises the value. On iOS, macOS, Linux and Windows it mirrors selects too, and from iOS 17 on the two buttons of a stepper.

To set one side, use `padding-inline-start`, `padding-inline-end`, `margin-inline-start` or `margin-inline-end`. For a positioned element, use `inset-inline-start` or `inset-inline-end`. Keep each pair in one coordinate system. For example, `margin-inline-start` can share an element with `margin-top`, but either `margin-left` or `margin-right` could address the same edge.

## Size a box to its content

Use `min-width="max-content"` to keep a row at least as wide as its unwrapped contents. A short row can still fill the available space. In a narrow window, the row below scrolls sideways.

```contract
component App:
  view:
    scroll overflow-x="auto" overflow-y="hidden":
      row min-width="max-content" gap=12:
        text "Overview"
        text "Recent activity"
        text "Account settings"
```

On every host, `width`, `min-width` and `max-width` take three [CSS sizing keywords](https://www.w3.org/TR/css-sizing-3/#sizing-values).

- `min-content` measures the width with every allowed soft wrap.
- `max-content` measures the width without soft wraps.
- `fit-content` takes the available width, bounded by those two measurements.

A flex item with `width="max-content"` can shrink. Set `min-width="max-content"` to keep it from shrinking below that width. To switch a bound from state, choose between literal values, as in `max-width=(capped ? "max-content" : "none")`.

For `height`, `min-height` and `max-height`, all three keywords use the content height after wrapping at the chosen width. A scroller sized by one of them, in `height` or `max-height`, can still grow as tall as its contents. Give it a limit such as `max-height=400` to make longer content scroll.

### Center a box in a wide window

Give the box a `max-width` and two automatic margins. This works in a `scroll`, a `view`, a `row` and a `column`:

```contract
component App:
  view:
    scroll height="100%":
      column max-width=860 margin-left="auto" margin-right="auto" padding=16 gap=8:
        text "Overview" role="heading"
        text "Recent activity"
```

`align-self="center"` centers a child of a `column` or a grid. A `scroll` and a `view` are `display: block`, where [CSS gives `align-self` no effect](https://www.w3.org/TR/css-align-3/#align-self-property), so the box stays at the start. `exact check` warns about that with `lower-align-self-on-block`.

## Calculated sizes, padding and offsets

On iOS, macOS and Android, use one changing number in a `calc()`, `min()` or `max()` template. The number can carry `px`, `%`, `rem`, a viewport unit or a container unit, or it can multiply or divide a length. This works for width, height, their minimum and maximum values, `flex-basis`, padding, margins and the four offsets. You can pass the result through a component prop, return it from a helper, or place it inside another calculation.

```contract
component App:
  state gap = 2
  view:
    column width=320:
      view width=`calc(50% - ${gap}px)` height=12
```

The view is 158px wide. For a lower bound of zero, write `` width=`max(0px, ${gap}px)` ``. A bare `0` inside the comparison needs a unit.

To leave a changing gap below the safe area, write `` padding-top=`calc(env(safe-area-inset-top) + ${gap}px)` ``. With a 34px inset and a 7px gap, the scroll view has 41px of top padding. Only 34px counts toward safe-area clearance.

**Limits.** A calculation holds one changing number. If two pixel values change, combine them inside one slot, as in `` width=`calc(50% - ${gap + inset}px)` ``. Return the template directly. A string operation such as `.trim()` on the result, or a copy kept in a record or a list, can hide the calculation from the native linker. The app can then pass `exact check` and fail to open.

## SwiftUI's spacing

In an iOS or macOS app, `gap="-exact-system"` stands the boxes of a `column` or a `row` as far apart as SwiftUI's stacks do, and `padding="-exact-system"` is what SwiftUI's `.padding()` adds on a side.

```contract
component App:
  view:
    column gap="-exact-system" padding="-exact-system":
      view height=96 background-color="AccentColor"
      text "Tonight" font="-exact-headline"
      text "Doors open at eight" font="-exact-caption1"
      button "Buy a ticket"
```

In a column, the distance depends on the two boxes that meet. It follows the size of the text next to it, also when the reader changes the text size:

| Above | Below | iPhone, default text size | Mac, Retina display |
| --- | --- | --- | --- |
| A box that is not text | A box that is not text | 8 | 8 |
| A box that is not text | `-exact-headline` | 6.4 | 4.7 |
| `-exact-headline` | `-exact-caption1` | 2 | 1.5 |
| `-exact-caption1` | A box that is not text | 7.5 | 6.2 |

SwiftUI measures from the letters, so these points do not include the space that a text style's line height leaves above and below them. In a `row`, any two boxes are 8 points apart. The padding is 16 points.

Exact has these numbers in a table, read from iOS 27.0 and macOS 27.2. They change with a release of Exact, not with the user's system.

- Text without a text style, or with a `line-height` of its own, stands 0 points below other text. A SwiftUI `Text` without a font has the body style, so write `font="-exact-body"` for the same distance.
- Text with a height counts as a box that is not text. Text with padding or a border counts as one on the side that has it.
- A nested `column` or `row` shows its neighbors what it contains, as SwiftUI's stacks do. A `column` shows its first box above and its last box below. A `row` of only text counts as its largest text. A `row` with text beside another box stands from a box as its text does, and from text as a box does. A stack counts as a box too when it has a height, wraps, grows in its column or has nothing in it. With padding or a border it counts as one on that side.
- The distance adds to the margins of the two boxes. A box with `display="none"` or `position="absolute"` takes none.
- The value belongs to a `column` or a `row` that does not wrap, not to a grid. Write it in the attribute or in a style. The compiler does not check it in a state or a `derive`.
- On any other host, `exact check` refuses both values. Use the design tokens there: `gap="space.sm" padding="space.md"`.

## Pin a header or button on the web

Use `position="fixed"` to keep a box in view while the document scrolls. The header takes no space in the page, so give `main` enough top padding to show the first line below it.

```contract
component App:
  view:
    column:
      header position="fixed" top=0 left=0 right=0 height=56 z-index=10 background-color="Canvas":
        text "Header"
      main padding-top=56:
        column height=3000
      button "Add" position="fixed" bottom=16 right=16 width=48 height=48
```

A fixed box creates a stacking context. Set `z-index` on the box to place it above other content. Use `inset=0` to fill the viewport or `inset-inline-end=16` to follow the reading direction.

A transform, perspective, filter, backdrop filter or a transition of a transform or filter on an ancestor pins the box to that ancestor. A dialog, popover or sheet also pins its fixed descendants. To pin a button to the window, put it outside these containers and beside any virtualized `list`.

Native hosts refuse `position="fixed"`. Use `position="absolute"` directly inside a viewport-sized root and put the scrolling content in a `scroll` beside the pinned box.

## Safe areas and layout regions

`env()` reads an inset that the host reports. Use it alone, or inside `calc()` or `max()`. `<edge>` is `top`, `right`, `bottom` or `left`.

| Name | Inset |
| --- | --- |
| `safe-area-inset-<edge>` | The safe area. |
| `-exact-layout-margins-inset-<edge>` | The platform's layout margins, at least the safe area. |
| `-exact-readable-content-inset-<edge>` | A width comfortable for reading, inside the margins. |
| `-exact-safe-area-corners-inset-<edge>`, `-exact-layout-margins-corners-inset-<edge>`, `-exact-readable-content-corners-inset-<edge>` | The same region, also clear of the display's or window's corners. |
| `titlebar-area-x`, `-y`, `-width`, `-height` | The title bar's area beside the window's controls. |

An unknown name is refused with `lower-attr-value`, which lists the names. There is no `env(keyboard-inset-height)`: `exactViewport()` reports the keyboard's height as `keyboardHeight`, and the safe area as `safeAreaTop`, `safeAreaRight`, `safeAreaBottom` and `safeAreaLeft`. On an iPhone these are 0 without `viewport-fit="cover"`, because the page and its dialogs already start inside the safe area.

Do not add `keyboardHeight` to an iOS page as padding. The page already ends at the keyboard, and `keyboardHeight` still counts the whole keyboard, so the space would be there twice. Only a `modal` route needs it: in an app that reads `keyboardHeight`, that page keeps its height. To make the room yourself, write `interactive-widget="resizes-visual"` on the app's root. The page then keeps its height on iOS and Android, as in a browser, and `padding-bottom=viewport.keyboardHeight` lifts what stands at its end. Linux refuses that value. On an iPhone without `viewport-fit="cover"` that leaves 34 points more than needed, because the page ends above the home indicator.

```contract
style Screen:
  padding-top="env(-exact-safe-area-corners-inset-top)"
  padding-bottom="calc(env(safe-area-inset-bottom) + 16px)"
  padding-left="max(env(safe-area-inset-left), env(-exact-readable-content-inset-left))"
  padding-right="max(env(safe-area-inset-right), env(-exact-readable-content-inset-right))"

component App:
  view:
    column class=Screen gap=8:
      text "Each line keeps to a width that is comfortable to read."
```

This app passes `exact check` on the web, iOS, Android, macOS and Linux. iOS 26 and later report each region (earlier iOS versions fall back to the safe area). Android reports the window's insets as the safe area. On a host that reports no regions, every region is the safe area.

On the web, set `background-color` on the app's full-width root to extend it behind the iPhone status bar, below a short page and into the area revealed by overscrolling. Use an opaque color in both light and dark mode. If the color is dark in both modes, also set `color-scheme="dark"` there: colors that you leave unset, such as a link's, follow the scheme and not the background. A background on an inset or rounded panel or on an individual route stays inside it. If a media query controls the root’s background or width, the background also stays inside the root.

An iPhone or iPad app also continues the root's opaque, square-cornered background behind the status bar and the home indicator. Without one, those strips show the system's background, white or black.

## Foldables

`exactViewport()` reports how a foldable device is held. `devicePosture` is `"folded"` or `"continuous"`, and `horizontalViewportSegments` and `verticalViewportSegments` count the screen's segments on each axis. `env(viewport-segment-<side> x y)` reads an edge of the segment in column `x` and row `y`, counted from 0. `<side>` is `top`, `right`, `bottom`, `left`, `width` or `height`. For the numbers in Contract, declare `segments` as a list of records with `x`, `y`, `width` and `height`. The list is empty while the display is undivided. This app places its pane on the second of two side-by-side segments:

```contract
type Viewport = {
  devicePosture: string,
  horizontalViewportSegments: number,
}

component App:
  resource viewport = exactViewport() as shape Viewport
  derive book = viewport.horizontalViewportSegments == 2
  view:
    main width="100%" height="100%" position="relative":
      column position="absolute" top=0 bottom=0 padding=16:
        left=(book ? "env(viewport-segment-left 1 0)" : "0px")
        width=(book ? "env(viewport-segment-width 1 0)" : "100%")
        text `Posture: ${viewport.devicePosture}`
```

This app passes `exact check` on the web, iOS, Android, macOS and Linux. iOS and Android report a fold, and on the web the browser reports it. macOS and Linux report one segment and a `continuous` posture.
