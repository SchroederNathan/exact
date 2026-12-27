# Motion and gestures

A style value is the target, and motion says how the view reaches it. `transition` animates a change from one value to the next, `keyframes` play a sequence of values, and `gesture` lets a finger move a view directly.

In the host tables (which leave out Windows, where `exact check` refuses all motion), "Yes" means the host plays it, "Refused" means `exact check` refuses it, and "Not yet" means that `exact check` accepts it but the host does not play it yet. [Contract elements and styles on the web](../../@main/web/ELEMENTS-AND-STYLES.md) lists what the web prints for each style.

## Animate a change with `transition`

`transition` takes the CSS shorthand: a property, a duration, an easing and an optional delay, with a comma between entries. When `picked` changes, the box fades and grows to its new values over 200 ms.

```contract
component Card:
  state picked = false
  action toggle:
    picked = !picked
  view:
    column padding=16 gap=12:
      button "Pick" press=toggle
      box width=80 height=80 border-radius=12 background-color="AccentColor"
        opacity=(picked ? 1 : 0.4)
        scale=(picked ? 1.2 : 1)
        transition="opacity 200ms ease, scale 200ms ease"
```

- **Properties:** `translate`, `scale`, `rotate`, `opacity`, `color`, `background-color`, `border-color` and each side, `-exact-tint-color`, `box-shadow`, a numeric `height`, and the SVG properties `fill`, `stroke`, `stroke-dashoffset`, `r`, `cx`, `cy`, `x`, `y`, `rx`, `ry` and `d`. Layout properties such as `width`, `margin` and `gap` are refused with `lower-attr-value`: use `-exact-layout-transition` for them.
- **Easings:** `linear`, `ease`, `ease-in`, `ease-out`, `ease-in-out`, `step-start`, `step-end`, `cubic-bezier()`, `steps()`, `linear()` and `-exact-spring()`.
- A node takes at most 8 transitions, each with its own duration, easing and delay. Interrupting and reversing one follow the CSS Transitions rules.
- A bound value, such as `transition=(still ? "none" : "opacity 200ms ease")`, turns a transition on and off. If `exact check android` reports `style-binding.computed`, use a literal transition list.
- Duration and easing tokens from `app.forma` can stand in for durations and easings here and in `animation` (see [Design tokens with Forma](forma.md)).

| Transition | Web | iOS | macOS | Android | Linux |
| --- | --- | --- | --- | --- | --- |
| `scale` | Yes | Yes | Yes | Yes | Yes |
| `opacity` | Yes | Yes | Yes | Yes | Yes |
| `background-color` | Yes | Yes | Yes | Not yet | Yes |
| `translate` | Yes | Yes | Yes | Yes | Yes |
| `transform` | Yes | Refused | Refused | Refused | Refused |
| `height` | Yes | Yes | Yes | Not yet | On a [sheet](#resize-a-sheet) |
| A bound `rotate` | Yes | Yes | Yes | Yes | Yes |
| `color`, `box-shadow` | Yes | Refused | Refused | Not yet | Refused |
| SVG `fill`, `stroke`, `stroke-dashoffset`, `r`, `cx`, `cy`, `x`, `y`, `rx`, `ry` and the `height` of a `rect` | Yes | Yes | Refused | Refused | Refused |
| SVG `d` | Refused | Yes | Refused | Refused | Refused |
| `steps()` or `linear()` easing | Yes | Refused | Refused | Not yet | Yes |

- `scale` takes one factor for both axes, or one for each: `scale="1 0.5"` halves the height. A template computes them, as in ``scale=`${progress} 1` ``. Use one number on a box with a `gesture` and in an `:active` block. A factor of zero hides the box, and it takes no press.
- `transform` takes CSS's list of 2D functions, for a shear or for functions in another order: `transform="skewX(-3deg) scaleY(1.06)"`. A box takes up to 8 of `translate()`, `translateX()`, `translateY()`, `scale()`, `scaleX()`, `scaleY()`, `rotate()`, `skew()`, `skewX()`, `skewY()` and `matrix()`, as a literal or a choice between literals. They apply after the box's own `translate`, `rotate` and `scale`, around `transform-origin`. A press lands where the box is drawn. Give both ends of a transition the same functions in the same order, or `none`. For a percentage, use the `translate` property. Every host draws a list that is only `translate()`, `rotate()` and `scale()`, each at most once and in that order, when it stands alone on a box that does not animate `transform`. The web alone draws the others, and `exact check` refuses them for other hosts. There, use the three properties by name.
- macOS animates `scale` when the box keeps its size, or when the same list names `rotate` or `height`. It hides the box at once when a factor becomes 0. `exact check macos` refuses a literal pair with opposite signs, such as `scale="-1 1"`, because AppKit cannot mirror a view.
- macOS turns a box about its center, also while the box moves, scales or changes size. Each property keeps its own timing, and any of them can be a spring.
- During a `height` transition on macOS, the boxes and texts around the box move with it, and a box around it grows with it. On iOS only the box itself changes over time, and what stands below takes its new place at once.
- Android plays `opacity`, `rotate`, `scale` and `translate` transitions. A property such as `color` or an easing such as `steps()` prevents the whole list from playing. On a box with a `gesture`, `translate`, `scale` and `rotate` take the timing that their `transition` gives, both when the app writes a value and when the finger lets go. So do `translate` and `scale` of a photo moved by `transformDragFor`. A property that the list does not name moves on the gesture's spring, and a bound `"none"` moves all three at once if another choice times one of them.
- Android moves native text fields with a sliding or scaling panel. You can keep typing during the transition.
- On Android, a box fading to zero stops accepting new touches at once. Video and native views take their final opacity immediately, even inside a fading box. They appear or disappear as soon as the value changes, including during a delay. A separate panel fading in over a video hides it only when the panel becomes opaque.
- `exact check android` refuses a transition that names `opacity`, `rotate` or `translate` but cannot play (`host.android.transition.<property>`). The last entry that matches each property wins, including `all`. On a box with a `gesture` it refuses `opacity`, and on a photo moved by `transformDragFor` also `rotate`. For example, `transition="opacity 1s, opacity 0s"` passes there because the change is immediate. On both it also refuses `translate` when the value has a percentage.
- Linux draws a moving box where it is, and a press lands on it there. `exact check linux` refuses a transition of any other property by name, and a `rotate` about another axis than z. It also refuses motion on a `dialog`, a popover, a sticky box, a row that a drag reorders, an `svg` and its shapes, text inside a paragraph and a box with a `gesture`: put it on a box inside or around that one.
- On Linux, an app with a collection, an account, Rust packages or queries, live activities or a game cannot move its boxes yet.

### Skip the transitions of one update

`motion(transition="none")` in an action shows every change that the action makes at once, in every element that it changes. Here Pick and Reset animate and Restore does not. Reset animates after either of them, because Restore leaves nothing behind.

```contract
component Card:
  state picked = false
  action pick:
    picked = true
  action restore:
    motion(transition="none")
    picked = true
  action reset:
    picked = false
  view:
    column gap=12:
      button "Pick" press=pick
      button "Restore" press=restore
      button "Reset" press=reset
      box width=48 height=48 background-color="AccentColor"
        scale=(picked ? 1.2 : 1)
        transition="scale 200ms ease"
```

The web and Android run it. For the other hosts `exact check` refuses it (`command.motion`): bind `transition` to a state that each action sets, as in `transition=(still ? "none" : "scale 200ms ease")`.

- It covers `transition` and `-exact-layout-transition`. On Android it also covers the spring of a box with a `gesture`, and a [shared element](#move-an-element-to-the-next-screen), which appears in its place.
- A transition on its way to a value that the action changes ends at the new value. Any other transition goes on, and so does a drag.
- Its place in the action does not matter. An action that changes nothing, or whose update is refused, has no effect on the next one.
- It covers what the action changes itself. A reply that arrives later is another update.
- On Android, updates that come before the screen has shown the last one are shown together. If one of them skips its transitions, all of them do.
- `keyframes`, `-exact-exit-animation`, the change from one page to another and the switch of a `checkbox` still play.

### Run an action when a motion ends

`motion("card", then=advance)` in an action runs `advance` once the element with `id="card"` has finished the motion that the action starts. Here the next card takes the focus after the graded one has slid away:

```contract
component Deck:
  state graded = false
  action advance:
    focus("next")
  action grade:
    graded = true
    motion("card", then=advance)
  action undo:
    graded = false
  view:
    column gap=12:
      box id="card" width=200 height=80 background-color="AccentColor"
        opacity=(graded ? 0 : 1)
        translate=(graded ? "240px 0px" : "0px 0px")
        transition="opacity 200ms ease, translate -exact-spring(200, 20, 1)"
      button "Good" press=grade
      button "Undo" press=undo
      button "Next card" id="next" press=grade
```

The web runs it. For the other hosts `exact check` refuses it (`command.motion.then`). There, run the action from a [timer](contract.md#timers) of the length that the motion declares.

- It waits for every `transition`, finite `animation`, layout change and exit animation that the action starts or redirects on that element, and for a spring until it rests.
- It does not wait for an animation without an end, for a motion that was already under way, or for another element.
- If nothing plays, `advance` runs right after the action. That is so when no value changes, when no element or more than one has the `id`, after `motion(transition="none")`, and for a motion that Reduce Motion leaves out.
- If a later action turns the motion around or replaces it, `advance` never runs. Above, that is a press of Undo before the card is gone.
- If the action opens a page that has an element with the `id`, it waits for that one and not for the one on the page it came from.
- `then=` can give the action values, as in `then=advance(card.id)`. They are the values at the time of the call.
- An action cannot name itself. To repeat a motion, use `keyframes` with `infinite`.

### Animate a drawing

A `transition` on an SVG element animates the values that the same element binds. This ring for iOS follows `done`, and a change during the 400 ms goes on from what the ring shows.

```contract
component Ring:
  state done = 0.2
  action more:
    done = (done < 1 ? done + 0.2 : 0)
  view:
    column padding=16 gap=12:
      button "More" press=more
      svg width=100 height=100 viewBox="0 0 100 100" aria-label="Progress":
        circle cx=50 cy=50 r=40 fill="none" stroke="#1f6feb" stroke-width=8
          stroke-dasharray="251.3" stroke-dashoffset=(251.3 - 251.3 * done)
          transform="rotate(-90 50 50)"
          transition="stroke-dashoffset 400ms ease-out"
```

- iOS, macOS, Android, Linux and Windows draw a computed `stroke-dashoffset`, and iOS alone moves it with a transition. They also draw a computed `stroke-dasharray`, which changes at once. The web takes a choice between literals for both, such as `stroke-dashoffset=(done ? 0 : 251.3)`.
- On other hosts `exact check` names the property and the element, as in `a transition of r on <circle>`. Android accepts these names in the list of the `svg` itself and shows the change at once. Linux refuses every `transition` on an `svg`.
- A `fill` or `stroke` that several shapes inherit moves as the nearest element says that has a transition for it, up to the element that binds it.
- On iOS a list on an SVG element is one literal that names its properties. `all` and `color` are refused, and a change of `currentColor` or of the theme shows at once. Reduce Motion shows every change at once.
- On iOS the bound geometry of one shape moves as one outline, so its properties share one duration, easing and delay. A bound `width` cannot move, so it is refused beside geometry that does. A height or radius of 0 hides the shape, and a transition can start or end there.
- On iOS `d` moves between two paths with the same kinds of segments in the same order. Any other change shows at once. The handles of a curve turn on their way instead of moving in a line.
- On iOS a shape with both dashes and `pathLength` changes its geometry at once. `exact check ios` refuses a transition of it, because the length of a dash would change in every frame.

`pathLength` states how long the outline is in the unit of its dashes. With a length of 1, one dash of 1 covers any outline, also one that comes from data, and the offset says how much of it is still missing. This line is drawn up to `progress` on iOS, macOS, Android, Linux and Windows:

```contract
component Line:
  state line = "M10 60C10 10 50 10 50 60S90 110 90 60"
  state progress = 0.25
  action more:
    progress = (progress < 1 ? progress + 0.25 : 0)
  view:
    column padding=16 gap=12:
      button "More" press=more
      svg width=100 height=100 viewBox="0 0 100 100" aria-label="Line":
        path d=line fill="none" stroke="#1f6feb" stroke-width=6 stroke-linecap="round"
          pathLength=1 stroke-dasharray="1" stroke-dashoffset=(1 - progress)
```

With a length of 100, the first number of the dash list is a percentage. The same hosts draw this ring of a timer:

```contract
component Timer:
  state percent = 25
  action more:
    percent = (percent < 100 ? percent + 25 : 0)
  view:
    column padding=16 gap=12:
      button "More" press=more
      svg width=120 height=120 viewBox="0 0 120 120" fill="none" stroke-width=8 aria-label=`${percent} percent`:
        circle cx=60 cy=60 r=54 stroke="#d0d7de"
        circle cx=60 cy=60 r=54 stroke="#1f6feb"
          pathLength=100 stroke-dasharray=`${percent} 100`
          transform="rotate(-90 60 60)"
```

- A circle starts at 3 o'clock and runs clockwise. The `transform` moves the start to the top.
- A dash of length 0 draws nothing with `stroke-linecap="butt"`, the default. With `round` or `square` it draws a dot.
- A list with an odd number of lengths repeats itself. `none`, lengths that add up to 0 and a list that CSS refuses, such as one with a negative length, draw a solid stroke.

## Springs

`-exact-spring(stiffness, damping, mass)` is an easing for `transition`, as in `transition="scale -exact-spring(180, 12, 1)"`. With no arguments it uses `100, 10, 1`. Otherwise, give all three: stiffness and mass above 0, and damping of 0 or more.

- A spring takes no duration: its stiffness, damping and mass decide how long it runs, until its displacement and speed are both below 0.001 or 10 seconds pass. `scale 300ms -exact-spring()` is refused with `lower-attr-value`. To delay a spring, write `0s` and then the delay: `opacity 0s -exact-spring() 200ms`.
- `animation` refuses a spring (`lower-attr-value`), and `-exact-layout-transition` takes one.
- The web turns a spring into CSS `linear()` stops, and refuses a curve that needs more than 8,192 segments. iOS and macOS run a `CASpringAnimation`. Android runs springs on `opacity`, `rotate`, `scale`, `translate` and layout transitions. Linux runs them on every property that it animates.

## Play a sequence with `keyframes`

A `keyframes` block lists steps: `from`, `to`, a percentage, or a list such as `0%, 100%`, each followed by styles and an optional `animation-timing-function`. `animation` plays it with the CSS shorthand, such as `pulse 1.6s ease-in-out 200ms 3 alternate both`. A bound choice with `"none"` starts and stops it.

```contract
keyframes breathe:
  0%, 100% opacity=1
  50% opacity=0.4

component Save:
  state saving = true
  action toggle:
    saving = !saving
  view:
    column padding=16 gap=12:
      button "Save" press=toggle
      text "Saving" animation=(saving ? "breathe 1.6s ease-in-out infinite" : "none")
```

On the web, a keyframe also takes a `transform` list. Give each stop the same functions in the same order, or `none`. This awning hangs from its top edge and settles with a shear:

```contract
keyframes awningSway:
  0% transform="skewX(-3deg) scaleY(1.06)"
  35% transform="skewX(2deg) scaleY(1)"
  65% transform="skewX(-1deg) scaleY(1)"
  100% transform="skewX(0deg) scaleY(1)"

component App:
  view:
    box width=200 height=80 background-color="AccentColor" transform-origin="50% 0" animation="awningSway 1500ms ease-out"
```

- In a keyframe, `scale="0.4 0.55"` scales width to 40% and height to 55% on the web, iOS, macOS, Android and Linux. One number scales both axes. A `rotate` in the same animation turns the scaled box, as in CSS. Use one number for every other target.
- A node takes at most 8 animations, and a rule at most 32 keyframes. A computed value, such as a delay worked out from a row's index, is refused on every host.
- Android plays `opacity`, `translate`, `scale` and `rotate` tracks. A box keeps its resting `background-color`, and a box that a `gesture` or `transformDragFor` moves plays no `animation`. `exact check android` warns at each of these, except with `--strict`. An animation on a covered page starts when the page shows. An endless one stops drawing while its page is covered or the app is hidden, and its clock goes on. A box that keyframes hold at zero opacity takes no press, and TalkBack skips it. Video and native views take no `opacity` from keyframes.
- The web prints CSS `@keyframes` that the browser runs, so a page with only constant animations can ship no JavaScript. iOS animates `opacity`, `translate`, `scale`, `rotate` and `background-color` tracks. macOS plays `opacity`, `translate`, `scale` and planar `rotate` tracks. Scale keyframes on macOS use the layer center. A view with a static scale of zero stays hidden. On macOS, do not run a `scale` transition or a layout transition on a view while its `scale` keyframes play: both move the layer, and the view can leave its center. A `rotate` transition there hides the `translate`, `scale` and `rotate` keyframes that already play on the same view until the turn ends. Linux plays `opacity`, `translate`, `scale`, `rotate` and `background-color` tracks, and refuses an `animation` or `-exact-exit-animation` whose `keyframes` have any other.

Android check and build point to `animation` or `-exact-exit-animation` if the product cannot read every possible value. For a fixed delay, write `animation="wiggle 5000ms ease-in-out 1200ms infinite"`. To vary the delay, choose between complete strings as in the Save example.

### Animation clocks

An animation runs on the document's clock. On the web, `animation-timeline="scroll()"` ties it to the scroll position instead. iOS can follow a [named scroller](#follow-one-scroller-or-one-element). Both can follow [a drag](#follow-a-drag), as can Android. macOS and Linux refuse `animation-timeline`.

```contract
keyframes slide:
  from translate="-100% 0"
  to translate="0 0"

component App:
  view:
    column(height=2000):
      text(
        "Slides in as you scroll",
        position="sticky",
        top=16,
        animation="slide 1s linear both",
        animation-timeline="scroll()"
      )
```

Write a duration, such as `1s`, even though the scroll position sets the pace. Without one the animation has no length, so the text shows its final position and never moves.

### Follow one scroller or one element

`scroll()` follows the nearest scroller around the animated element. To follow another one, give that scroller a name with `scroll-timeline` and use the name as the `animation-timeline`. This bar fills as the article scrolls:

```contract
keyframes fill:
  from translate="-100% 0"
  to translate="0 0"

style Progress:
  animation="fill 1s linear both"
  animation-timeline="--article"
  @media (prefers-reduced-motion: reduce):
    animation="none"

component App:
  view:
    column height=400 timeline-scope="--article":
      view height=4 overflow="hidden":
        view class=Progress height=4 background-color="AccentColor"
      scroll flex=1 min-height=0 scroll-timeline="--article block":
        for n in range(40) key=n.toString():
          text `Paragraph ${n}` padding=12
```

| Attribute | Goes on | Meaning |
| --- | --- | --- |
| `scroll-timeline="--name block"` | A scroller | Names its scroll position. `block` is the direction that text flows down the page, and `inline` the other one. |
| `view-timeline="--name block 20px"` | An element inside a scroller | Names its trip through the visible area. The optional inset shrinks that area at both ends. |
| `timeline-scope="--name"` | A parent of both | Lets an element outside the scroller use the name |
| `animation-timeline` | The animated element | `scroll()`, `view()`, a `--name`, or `auto` for the document's clock |
| `animation-range` | The animated element | The part of the trip to play over, such as `entry` or `0% 50%` |

`animation-timeline="view()"` follows the element itself as it crosses the visible area, with no name.

- iOS accepts `scroll-timeline`, `timeline-scope`, `animation-timeline="--name"` and an `animation-range` in pixels or percentages, such as `0px 16px`. It ignores a range name such as `entry`, and refuses `view-timeline`, `scroll()` and `view()`. Android accepts `timeline-scope`, `animation-timeline="--name"` and `animation-range` to follow [a drag](#follow-a-drag), and refuses `scroll-timeline`. macOS and Linux refuse all of them.
- A name that nothing declares passes the check, and the animation never moves.
- Keyframes on a timeline can change `opacity`, `translate`, `scale`, `rotate`, colours and `box-shadow`, but not a size (`lower-timeline-row`). That is why the bar slides into view rather than growing wider.
- An `infinite` animation cannot follow a timeline (`lower-timeline-endless`).
- The browser does not stop the motion for a person who asks for less. Turn it off as `Progress` does. With Reduce Motion on, iOS finishes the animation at once: the element keeps the last keyframe with `forwards` or `both`, and its own style otherwise.

On the other hosts, store the offset from a [`scroll` event](interactions.md#scrolling) in state and style from it, or keep a header in view with `position="sticky"`. Both work on every host. The web needs a choice between fixed values there, such as `opacity=(stuck ? 1 : 0)`.

### Follow a drag

On iOS, Android and the web, an animation can follow an element that a [gesture](#gestures) moves. Name the drag with `-exact-drag-timeline` on that element. As this card moves right, "Good" fades in with it, half visible at 32 points and fully visible at 64:

```contract
keyframes fade:
  from opacity=0
  to opacity=1

style Mark:
  animation="fade 1s linear both"
  animation-timeline="--grade"

component App:
  state result = ""
  action good:
    result = "Good"
  action again:
    result = "Again"
  view:
    column:
      box width="100%" height=160 gesture="swipe(both, knee=64)" swiperight=good swipeleft=again -exact-drag-timeline="--grade x":
        text "Good" class=Mark animation-range="0px 64px"
        text "Again" class=Mark animation-range="0px -64px"
      text result
```

- The value is a name and an axis, `x` or `y`. Without an axis it is `y`. The timeline reads how far the element has moved on screen, during the drag and while it springs back. No action runs until the swipe commits.
- Write `animation-range` as two lengths. A drag to the left or up is negative, so its range descends. A drag has no length to take a percentage of, and the check refuses one.
- Put the style on the element that its own `gesture` moves along the named axis. A `swipe` moves along `x`, `detents(translate, ...)` along `y` and `photo-transform` along both. The check refuses the style on any other element, such as one that only takes a `tap` or `long-press`, on a drag handle for another element and beside `scroll-timeline`.
- Animate an element inside or outside the dragged one, not the dragged one itself, because its gesture already sets its `translate`, `scale`, `rotate` and `opacity`. To fade the whole card, put its look and the animation on a `box` inside it.
- Give a drag and a scroller different names. The check refuses a name that both use, anywhere in the app.
- An element outside the card can use the name if a parent of both has `timeline-scope="--grade"`.
- With Reduce Motion on, the animation still follows the finger, as the card does.
- macOS and Linux refuse `-exact-drag-timeline`.

### Clocks that no host plays yet

Contract has two ways to name a clock of your own. `contract build` accepts both, and no host plays them:

- `use Activity from "exact:motion"` brings in a shared clock for loading indicators, so that they keep the same beat.
- `timeline Beat` at the top of a file declares your own.

`exact check` refuses `animation-timeline=Activity` and `animation-timeline=Beat` on every host. Leave out `animation-timeline` to play the animation on the document's clock.

## Exit and layout animations

`-exact-exit-animation` names a `keyframes` rule to play when an `if` branch or a `for` row is removed. The element leaves the layout at once and takes no more input. The animation must end: `infinite` or `paused` is refused with `lower-exit-endless`. `-exact-layout-transition` takes a duration and an easing, or a spring. When a state change moves a box or changes its size, the box animates to its new place and size, and its children take their final layout at once.

```contract
keyframes leave:
  to opacity=0

component Banner:
  state shown = true
  action toggle:
    shown = !shown
  view:
    column padding=16 gap=8:
      button "Toggle" press=toggle
      if shown:
        text "Update ready" -exact-exit-animation="leave 200ms ease-in both"
      box width=48 height=48 background-color="AccentColor"
        margin-left=(shown ? 0 : 100)
        -exact-layout-transition="320ms ease"
```

| Style | Web | iOS | macOS | Android | Linux |
| --- | --- | --- | --- | --- | --- |
| `-exact-exit-animation` | Yes | Yes | Yes | Yes | Yes |
| `-exact-layout-transition` | Yes | Yes | Yes | Yes | Refused |

- On the web, a box also plays a size that its content gives it, such as a `textarea` with `field-sizing="content"` that gains a line. Put the style on each box that should move, including the ones below or beside the box that grows. A box moves at once when the window changes size, when an image inside it loads, with reduced motion on, and when it is a row of a virtualized list. For a `dialog` or a popover, put the style on a box inside it. On the element itself, `exact check web` warns with `web.motion-ignored`.
- macOS supports the same tracks on entry and exit. iOS skips an exit animation under Reduce Motion, when the view is not in a window, and when the element is in a screen that is closing or under an alert.
- On Linux, the departing box stays in its container, over its siblings, until the animation ends. It plays the keyframe properties that `animation` plays there, and `exact check linux` refuses the others by name. The box leaves at once with GTK animations off, when its page changes, when a box around it leaves, and when it is scrolled out of view.
- On Android, the departing element stays as it looked, in its container and over its siblings, until the animation ends. It plays `opacity`, `translate`, `scale` and `rotate`. It keeps its background, and `exact check android` warns at a `background-color` in its keyframes. A video or a native view inside it disappears at once, and the exit of a `dialog` or a popover itself does not play. The element leaves at once with Remove animations on, when its page changes, when a box around it leaves, and when it is scrolled out of view.
- Android plays a layout transition on a `view`, `box`, `row` or `column`, and on a `text`, `image` or `button` with no children. It refuses it elsewhere, such as on a `scroll`, a box with `overflow="auto"` or `"scroll"`, an `input` or a `dialog`, with `value.style.layout_transition`. For an element that scrolls or an `input`, put it on a `view` around the element.

### Move an element to the next screen

Give a small picture and its large version the same `sharedElement` name. When you open the detail screen, the picture grows from its place in the list to its place at the top. On Back it returns. On iOS it travels with the screen that slides, so a Back swipe carries it. On Android the page around it changes at once.

```contract
routes nav:
  home "/":
    photo "/photo/:id"

type Photo = {
  id: string,
  title: string,
  shade: string,
}

fn photos() -> Photo[] = [
  Photo(id="1", title="Dunes", shade="#e0a060"),
  Photo(id="2", title="Lake", shade="#4a90c0"),
]

component App:
  action follow(url: string):
    nav = go(nav, url)
  view:
    main navigationKey=`${top(nav).id}` navigate=follow width="100%" height="100%":
      for e in stack(nav) key=e.id:
        if e.name == "home":
          column navigationKey=`${e.id}` position="absolute" inset=0 padding=16 gap=12 background-color="Canvas":
            for p in photos() key=p.id:
              link href=path("photo", p.id) aria-label=p.title:
                box sharedElement=`photo-${p.id}` width=96 height=96 border-radius=16 background-color=p.shade
        if e.name == "photo":
          column navigationKey=`${e.id}` position="absolute" inset=0 background-color="Canvas":
            for p in photos().filter(x => x.id == e.params.id) key=p.id:
              box sharedElement=`photo-${p.id}` width="100%" height=280 background-color=p.shade
              text p.title padding=16
```

| Attribute | Web | iOS | macOS | Android | Linux |
| --- | --- | --- | --- | --- | --- |
| `sharedElement` | Refused | Between screens | Not yet | Yes | Refused |

- On macOS `exact check` warns, and the element shows in its new place at once.
- iOS moves an element between a screen and the one beneath it in the same stack, for as long as the screen slides. Cancelling a Back swipe returns the element to its place. A sheet never pairs with the screen that presents it. Two screens in the same sheet can pair. If either element has a transform, it stays on its own screen.
- In an app that is also for a host that refuses the attribute, write the element twice, with the attribute in the arm of `if page.platform == "android" || page.platform == "ios":`, where `page` comes from `exactPage()`.
- A name must belong to one element on each screen. While two elements of a screen have it, neither moves. In a list, put the row's id in the name.
- On Android the names can also be in the two arms of an `if` on one screen. iOS shows the new arm at once.
- On Android the screens change at once while the element moves. The element, its corners and its background change over 250 ms with the `ease` curve, and what is inside grows with it. An `-exact-layout-transition` on the element in the new place sets another time and curve. A new tap or Back turns it around from where it is. After a Back gesture it starts from where the finger left the page.
- An image shows the last picture of its name until its own is decoded.
- With [`navigationSource`](navigation.md#grow-a-screen-out-of-what-was-pressed) on the same screen, Android moves the element and iOS grows the screen out of its card.
- The element appears in its new place at once when its old place is scrolled out of view, when the new one is, and when animations are off in the settings of the device. This is also so for an element in a dialog, and for one that is or holds a field, a video, a frame or another platform view.

### Move a label between two layouts

On Android, a `text` with a `sharedElement` name and an `-exact-layout-transition` moves without growing. Below, the centered label of a search bar moves to the start of the row when editing starts, and back. Give both texts the same name and a transition: the one that appears sets the time.

```contract
style Move:
  -exact-layout-transition="300ms ease"

component Search:
  state editing = false
  state query = ""
  action toggle:
    editing = !editing
  action edit(value: string):
    query = value
  view:
    column padding=16 gap=12:
      button "Toggle" press=toggle
      if editing:
        row gap=8 align-items="center":
          text "Find" sharedElement="label" class=Move
          input aria-label="Query" flex=1 value=query input=edit
      else:
        row justify-content="center":
          text "Find" sharedElement="label" class=Move
```

- With `-exact-layout-transition="none"` or a duration of `0ms` on the text that appears, the label does not animate: it stands in its new place at once.
- The label has its new font size and color from the start. The middle of its left edge travels, or of its right edge in a right-to-left layout.
- The row places the label. In a `text` as wide as its row, `text-align="center"` moves the letters inside the box, and they jump.
- The field is in its place at once and can take the focus while the label moves.
- For an app on iOS, macOS or the web, keep one `text` with `-exact-layout-transition` in one `row justify-content="center"`, and put only the `input flex=1` in the `if`. That also works on Android.

### Shrink a departing box

The call pill takes the place of the composer immediately. The composer, including its text and button, shrinks from 300 × 80 to 120 × 44 as it fades. With reduced motion enabled, it goes without the fade and scale.

```contract
keyframes shrink:
  from scale=1 opacity=1
  to scale="0.4 0.55" opacity=0

component App:
  state calling = false
  action start:
    calling = true
  view:
    column:
      button "Call" press=start
      if calling:
        box width=120 height=44:
          text "In call"
      else:
        row width=300 height=80 -exact-exit-animation="shrink 200ms linear both":
          text "Draft"
          button "Send" press=start
```

On the web, use a finite `-exact-exit-animation` inside a nested `if`, on a keyed `for` row, on a routed page or in an embedded view. The browser plays the same keyframe properties on entry and exit, including `opacity`, `translate`, `rotate`, `scale`, `background-color` and `box-shadow`.

If a parent and child leave together, the browser plays only the outermost exit. A page transition takes precedence over exits on the departing page.

In the browser an inert copy stays at the old position in the same parent, outside the accessibility tree. The parent's clip, rounded corners, opacity, filter, mask, material and transform apply to the copy. Inside a `scroll` or `list`, it scrolls with the content and clips at the edges. If the row returns before the exit finishes, the copy disappears.

A parent that clips cuts the copy at its edge. If the parent takes its height from the departing element, it shrinks at once and hides the copy. Give the parent a size of its own, as this card does:

```contract
keyframes leave:
  to opacity=0

component App:
  state open = true
  action close:
    open = false
  view:
    column height=240 overflow="hidden" border-radius=12:
      button "Close" press=close
      if open:
        text "The page" -exact-exit-animation="leave 200ms ease-in both"
```

For the web, put video, canvas, embedded frames and custom views outside the departing box. A copy cannot show them, so `exact check web` flags the exit with `web.motion-ignored` and the browser removes the element immediately.

### Close a dialog or a popover on the web

Put `-exact-exit-animation` on the `dialog` or the `popover` itself. No `if` is needed.

```contract
keyframes panel-out:
  to opacity=0 translate="0 12px"

component App:
  action open:
    showModal("panel")
  action dismiss:
    close("panel")
  view:
    column:
      button "Open" press=open
      dialog id="panel" aria-label="Details" closedby="any" -exact-exit-animation="panel-out 160ms ease-in both":
        text "Details"
        button "Done" press=dismiss
```

The exit plays after `close()`, Escape, an outside click and a button with `command="close"`. Until it ends, the dialog stays modal and takes no input. Then the browser closes it, sends one `close` and returns focus to the button that opened it. The backdrop fades with the dialog. `preventDefault()` in a `cancel` handler keeps the dialog open, and `showModal` during the exit keeps it too.

A popover closes at once: the app hears it, and input goes to the page below. Only its picture stays for the exit.

With reduced motion, both disappear immediately.

## Press feedback

An `:active` block with `scale` and a `transition` shrinks a button while it is held. `-exact-press-haptic` plays `selection`, `impact-light`, `impact-medium`, `impact-heavy`, `impact-soft` or `impact-rigid` as the press starts: iOS on touch-down, macOS on the trackpad as the button goes down, and the web with `navigator.vibrate`. The button uses `appearance="none"`, a bare box (see [controls](controls.md)). A `:hover` block on a native button is refused with `lower-state-target`.

```contract
component Counter:
  state n = 0
  action add:
    n = n + 1
  view:
    button appearance="none" press=add -exact-press-haptic="impact-light":
      transition="scale 120ms ease-out"
      :active:
        scale=0.97
      text `Added ${n}`
```

| Feedback | Web | iOS | macOS | Android | Linux |
| --- | --- | --- | --- | --- | --- |
| `:active` with `scale` | Yes | Yes | Yes | Yes | Refused |
| `-exact-press-haptic` | Yes | Yes | Yes | Refused | Refused |
| `:hover` with `scale` | Yes | Not yet | Not yet | Yes | Yes |
| `:focus-visible` with `scale` | Yes | Not yet | Not yet | Not yet | Not yet |

- iOS, macOS and Android play a press over 120 ms with an ease-out curve in each direction, whatever the `transition` says. The control keeps its resting touch area. On a Mac, a press shows while the mouse button is down, not for a key.
- On iOS, a link dims while it is held, unless it has `:active` rows of its own.
- A Mac plays cues on a trackpad with haptic feedback, and other hardware does nothing. macOS has three patterns: `selection`, `impact-light` and `impact-soft` play [`alignment`](https://developer.apple.com/documentation/appkit/nshapticfeedbackmanager/feedbackpattern), the other impacts play `generic`, and `success`, `warning` and `error` play `levelChange`. The same holds for the `haptic` action.
- On Android, a control with `:active` paint, on itself or on [a child that it names](styles.md#a-child-in-its-parents-state), or with `-exact-press-opacity` plays that in place of the default ripple. Inside a `scroll` or `list`, the press waits a moment so that a scroll does not set it off. A quick tap still reaches the full effect. A link inside a paragraph keeps the ripple, and so does a control with glass or an opaque gradient whose `:active` changes only the fill. A native view that draws on its own surface, such as a camera preview, neither scales nor fades with a pressed control around it. A `video` or `iframe` scales with the control and does not fade.

## Respect reduced motion

Read the person's preference from the `exactViewport()` resource and choose values from it. This view skips its entrance when the person asks for less motion.

```contract
keyframes rise:
  from opacity=0

type Media = {
  prefersReducedMotion: bool,
}

component Welcome:
  resource media = exactViewport() as shape Media
  derive still = media.prefersReducedMotion
  view:
    column padding=16 gap=8 animation=(still ? "none" : "rise 320ms ease-out both"):
      text "Welcome"
```

- **Web** reports the preference. Transitions and animations keep their timing, so switch them with the resource. `when env.reducedMotion:` in a `style` block also works on the web, and the other hosts refuse it with `resources.transient`.
- **iOS** reports Reduce Motion. With it on, transitions jump to their end, keyframes and exit animations are skipped, and press feedback is instant.
- **macOS** reports Reduce motion, before the first frame and after each change. With it on, transitions jump to their end, the host skips keyframe and exit playback, and press feedback is instant. A finite animation with `forwards` or `both` fill keeps its final value.
- **Android** reports `true` when system animators are disabled. It checks at launch and on resume. On Android 13 and later, it also reports changes while the app is active. With Remove animations on, `opacity`, `scale`, `translate` and layout transitions jump to their end, a finite animation goes straight to its end, an endless one waits until the setting is off again, an exit animation is skipped, and press feedback is instant. Before Android 13 it then starts when the app shows again or its scene changes.
- **Windows** always reports `false`, and refuses this example for its `keyframes`.
- **Linux** reports `true` when GTK animations are off, and follows changes while the app runs. Transitions then jump to their end, a finite animation goes straight to its last frame, an endless one does not play, an exit animation is skipped, and a sheet skips its settle.

## Locate a press

On the web, iOS, Android, macOS, Linux and Windows, a button's `press` action can read the release point and click count.

```contract
component Chart:
  state x = 0
  state y = 0
  action place(e: MouseEvent):
    if e.detail > 0:
      x = e.offsetX
      y = e.offsetY
  view:
    column:
      button press=place aria-label="Reading activity" width="15rem" height="8rem":
        text "Chart"
      text `${x}, ${y}`
```

The origin is the top left of the handler's padding box, just inside the border. Pressing the label still gives the button's point. On macOS, an inline link uses the box enclosing its visible text. The offsets are logical pixels before scrolling, translation, rotation and scale, including transforms on ancestors. For the viewport point use `clientX` and `clientY`.

The first mouse click gives `detail` 1 and a double click gives 2 on the second release. On Linux, a touch tap gives 1 and ends any mouse click sequence. A key or assistive activation such as TalkBack gives zero for both points and for `detail`. A tap at the origin has a positive count. A scroll that cancels the press sends nothing.

Use a button in the page for position-sensitive actions. On iOS and Android, `exact check` refuses reads of the offsets and `detail` on native alert buttons. On iOS this also applies to controls such as switches and toolbar items. On macOS, native toolbar, menu and status items and native alert buttons send no pointer sample. Without a sample, both points and `detail` are zero.

## Gestures

`gesture="..."` declares how a finger moves an element. The value is a literal string of clauses separated by `;`, and a combinator joins two clauses by their index, counting from 0. On an element with children, write `gesture` and its handlers as indented lines inside its block, as the [sheet](#resize-a-sheet) does. Release actions take numbers. A `dblclick` action can also take a `TapEvent`, and a `panrelease` action a `PanEvent`.

```contract
component Photo:
  state x = 0
  state y = 0
  state zoom = 1
  action place(nx: number, ny: number, scale: number, vx: number, vy: number, vscale: number):
    x = nx
    y = ny
    zoom = scale
  action toggleZoom(e: TapEvent):
    if zoom == 1:
      x = x + (100 - e.offsetX) * 1.6
      y = y + (60 - e.offsetY) * 1.6
      zoom = 2.6
    else:
      x = 0
      y = 0
      zoom = 1
  view:
    column padding=16 overflow="hidden":
      box width=200 height=120 background-color="AccentColor"
        gesture="photo-transform(min-scale=1, max-scale=4); tap(taps=2); simultaneous(0, 1)"
        transformrelease=place
        dblclick=toggleZoom
        translate=`${x}px ${y}px`
        scale=zoom
```

On iOS, Android and the web, `e.offsetX` and `e.offsetY` give the final lift in logical pixels from the top left of the padding box of the element with `dblclick`, even when the finger lands on a child. The offsets account for scrolling and undo translation, rotation and scale. Linux reports the GTK widget coordinates, including the border. A lift just outside the box can give a negative offset. Use a literal `gesture` that includes `tap(taps=2)` so the compiler can check the pairing.

To keep the tapped point under the finger when zooming from 1× to 2.6×, add 1.6 times the distance from the tap to the centre to the current translation on each axis. On a 400-pixel-wide photo, `(200 - e.offsetX) * 1.6` moves the photo right by 160 at x = 100 and left by 160 at x = 300.

| Clause, with its defaults (times in seconds) | Handler | The action receives |
| --- | --- | --- |
| `swipe(right\|left\|both, knee=64, resistance=0.2, commit=…, cancel-press=…, haptic=…, scroll=directional)` | `swiperight`, `swipeleft` | Nothing |
| `detents(translate, d0, d1, ..., resistance=0.2, scroll=directional)` | `detentrelease` | Target, velocity |
| `detents(height, d0, d1, ...)`, `height-drag(min=0, max=600, detents=a b c, scroll=block)` | `heightrelease` | Height, velocity |
| `photo-transform(min-scale=1, max-scale=4, cx=0, cy=0, scroll=block)` | `transformrelease` | x, y, scale, and their three velocities |
| `tap(taps=1, slop=4, max-duration=0.35, gap=0.30)` | `dblclick`, with `taps` of 2 to 5 | An optional `TapEvent` |
| `long-press(duration=0.4, slop=10, scroll=block)` | `longpress` | Nothing |
| `pan(x\|y\|any, slop=4, cross-slop=…, pointers=1)` | `panrelease` | Horizontal and vertical velocity, then an optional [`PanEvent`](#tell-one-pan-from-another) |
| `pinch(min-delta=0.05)`, `rotate(min-deg=5)` | None yet | |

On iOS and the web, a `long-press` on a button, or on an element inside one, takes the hold: `longpress` runs and the button's `press` does not. A shorter touch still presses the button. On the web, a gesture inside a button does not run when the button has a `gesture` of its own, so put the `long-press` on the button.

On Linux, put a sequence such as `gesture="long-press(duration=0.3); pan; sequence(0, 1)"` and the `longpress` handler on a container inside the button, such as a `column`. A hold there runs `longpress` without pressing the button, and a tap still presses it. Linux refuses a `gesture` on the button itself, and a `long-press` without the `pan` and `sequence(0, 1)`.

With `swipe(both, knee=64)`, the matching handler runs if you release the element at least 64 logical pixels to either side of its original position. On iOS, macOS, Android and the web, add `commit=110` to leave the element 110 logical pixels from that position in the direction of the swipe.

To let the distance follow the width of the element, write it as a percentage: with `swipe(both, knee=25%)`, it is 80 on a card 320 wide and 150 on a card 600 wide. The share is over 0% and at most 100% of the element's laid-out width with its padding and border, before any `scale`. The width at the start of the drag counts for the whole drag. `commit` stays a number. Write the percentage in the app's source: a gesture whose text arrives with data takes a number.

Omit `commit` to return to the starting position. On iOS, macOS, Android and the web, the element follows your finger or the mouse. With reduced motion on, it jumps directly to its target on release or cancellation. Turning on reduced motion during a return finishes it immediately. The threshold stays the same. A 40-point swipe calls neither handler and a 90-point swipe calls one. Linux restores the starting position on release regardless of `commit`.

On iOS, Android and the web, a released `pan(...)` returns the element to its `translate`. To leave it where the finger let go, add the `dx` and `dy` of the [`PanEvent`](#tell-one-pan-from-another) to that position in `panrelease`.

A drag that starts on a button moves the element without pressing the button. The button can be inside the element or around it. On iOS and the web, a finger or mouse that moves less than 10 pixels can still press the button, and the release action also runs once the drag has begun (after 4 pixels, or the clause's `slop`). On iOS, a short flick that sends the element 10 points or more away does not press it, and a `swipe(...)` that does not commit does. On Android, a finger that moves past the system's touch slop presses nothing. On macOS, neither does a mouse that moves more than 4 pixels. On Linux, a drag or a swipe takes the press as soon as it begins.

On iOS, macOS and the web, `cancel-press=knee` in a `swipe(...)` lets the press of a button last until the drag reaches the knee. With this flashcard, a drag that turns back after 40 pixels still shows the answer. One that goes past 64 and returns does nothing, and a release past 64 only grades:

```contract
component Card:
  state result = "Question"
  action show:
    result = "Answer"
  action grade(value: string):
    result = value
  view:
    column:
      box width="100%" height=160 gesture="swipe(both, knee=64, cancel-press=knee)" swipeleft=grade("Again") swiperight=grade("Good"):
        button "Show answer" press=show width="100%" height=160
      text result
```

A finger that drags 40 pixels presses nothing on the web, with or without the option, because the browser sends no click after it. `cancel-press` has no default. Android and Linux refuse it with `prop.gesture.cancel-press`: leave it out there. Write it in the app's source, not in text that arrives with data.

On Android and the web, `haptic=` in a `swipe(...)` chooses the feedback at the knee. With `haptic=both`, a light tap says that a release now runs the handler, and a second one says that it no longer does. Choose the value from state to follow a setting:

```contract
component Card:
  state haptics = true
  state result = ""
  action toggle:
    haptics = !haptics
  action grade(value: string):
    result = value
  view:
    column:
      box width="100%" height=180 gesture=(haptics ? "swipe(both, knee=64, haptic=both)" : "swipe(both, knee=64, haptic=none)") swipeleft=grade("Retry") swiperight=grade("Done"):
        text "Drag either way"
      button "Haptics" press=toggle aria-pressed=haptics
      text result
```

| Value | Feedback |
| --- | --- |
| `haptic=outward` | One cue each time the element passes the knee. It is the default on Android. |
| `haptic=both` | A light tap each time the element passes the knee, and another when it comes back. |
| `haptic=none` | None. The swipe still calls its handler. |

Small movements around the knee play nothing more: the next cue waits until the element has moved 4 logical pixels away from it. A change of `haptic` during a drag counts from the next crossing and leaves the drag as it is. Any other change of `gesture` ends the drag.

A page vibrates only if you write `haptic=outward` or `haptic=both`, in a browser that has [`navigator.vibrate`](https://developer.mozilla.org/en-US/docs/Web/API/Navigator/vibrate). Chrome on Android allows it after the first tap on the page. Safari has no vibration. The settings of an Android device can turn the feedback off.

iOS, macOS and Linux refuse `haptic` with `prop.gesture.haptic`. macOS and Linux play no cue for a swipe and take `haptic=none`. iOS plays the outward cue. Write the option in the app's source, not in text that arrives with data.

On macOS, hold the button of the mouse or trackpad to swipe. A two-finger swipe scrolls instead, or shows the actions of a list row or Delete on a [card with `delete`](interactions.md#let-people-swipe-a-card-to-delete-it).

On the web, iOS and Android, `swipe(...)` yields to system Back if the drag starts 20 logical pixels or less from the viewport's leading edge (left in left-to-right layouts, right in right-to-left layouts). Even on a left-to-right web page with no navigation stack, a drag from `x = 20` yields and one from `x = 21` can trigger the handler. Extend narrow swipe targets beyond that strip.

On a pushed iOS page, a horizontal drag that starts on the element beyond that strip swipes the element, even in a direction without a handler. From iOS 26, the same drag elsewhere on the page can go Back.

- **Combinators:** `simultaneous(i, j)`, `exclusive(i, j)`, `sequence(i, j)` (or `sequence(i, j, gap=0.25)`) and `require-failure(i, j)`. Without `gap`, `sequence(i, j)` unlocks `j` as soon as `i` begins, so `long-press(duration=0.35); pan; sequence(0, 1)` is a hold and then a drag without lifting. With `gap`, `j` unlocks after `i` ends and must start within `gap` seconds.
- **Scroll:** `scroll=` takes `yield`, `block`, `simultaneous`, `directional` or `handoff`, and sets how the gesture shares a touch with an enclosing scroll view.
- **Limits:** 16 detents in a clause, 16 touches at once, and `sequence` and `require-failure` chains at most 8 deep. On release, the host settles the element with its own spring (stiffness, damping, mass): 300, 32, 1 on iOS and macOS, 320, 34, 1 on Android and 280, 30, 1 on the web.

The web runs gestures in a WebAssembly runtime, `motion.wasm`. A release can supply the `web-motion` part. In a checkout, `exact check web` and web builds reuse a compatible runtime or build it offline with Cargo for `wasm32-unknown-unknown`. You can also set `EXACT_WEB_MOTION_WASM` to a matching `exact_web_motion.wasm`. See [Publish gestures](../../@main/web/AUTHORING.md#publish-gestures).

On iOS, gestures require a standalone app build. The shared Simulator host omits them. Android runs every clause with the system's touch slop. macOS runs a gesture that has a `swipe(...)` clause and calls only `swipeleft` and `swiperight`. It sends [`dblclick`](interactions.md#gestures-and-pointer-events) on the second click and needs no `gesture` for it. If the element has a `gesture`, such as a `swipe(...)`, add `tap(taps=2)` to it. macOS refuses a `dblclick` action that takes a `TapEvent`. To read where the click was, take a `MouseEvent` in `press`. Its `detail` is 2 on the second click.

Linux accepts five literal shapes on a container, and refuses others with "Linux needs a supported literal gesture on each target": `photo-transform(...); tap(taps=2); simultaneous(0, 1)`, `long-press(...); pan; sequence(0, 1)`, a single `swipe(...)`, `height-drag(...)` with block scrolling, and `detents(translate, ..., scroll=handoff)`.

### Tell one pan from another

End a `panrelease` action's parameters with a `PanEvent` to learn which pan ended and how far it went. `e.clause` is the index of the `pan(...)` in the declaration, counting from 0 as combinators do. `e.dx` and `e.dy` are the logical pixels from the point where the pan began to the lift, without the `slop` before it. In this viewer a horizontal drag turns the page and a downward drag of more than 100 closes the photo:

```contract
component Viewer:
  state page = 5
  state open = true
  action choose(vx: number, vy: number, e: PanEvent):
    if e.clause == 1:
      open = e.dy <= 100
    else:
      page = e.dx < 0 ? page + 1 : page - 1
  view:
    column padding=16:
      text (open ? `Photo ${page}` : "Closed")
      if open:
        box width=200 height=300 background-color="AccentColor"
          gesture="pan(x, slop=12, cross-slop=30); pan(y, slop=30, cross-slop=12)"
          panrelease=choose
```

The first pan to begin keeps the drag, whatever direction the finger takes next. Without `cross-slop`, a pan along `x` or `y` begins once the finger has moved `slop` pixels, if it moved at least as far along that axis as across it. With `cross-slop`, it begins `slop` pixels along its axis and fails if the finger first moves `cross-slop` pixels across it. Neither limit goes below the platform's own touch slop. The two clauses above split every drag between them. `pan(any)` has no axis and refuses `cross-slop`.

To let the photo zoom as well, track the drag with `photo-transform` and let a second finger end both pans:

```text
pan(x, slop=12, cross-slop=30, pointers=1..2); pan(y, slop=30, cross-slop=12, pointers=1..2);
photo-transform(min-scale=1, max-scale=4); pinch(min-delta=0);
simultaneous(0, 2); simultaneous(1, 2); simultaneous(2, 3); exclusive(3, 0); exclusive(3, 1)
```

A one-finger drag then runs `panrelease` before `transformrelease`. A pinch runs only `transformrelease`, even if it ends at the original scale.

A `PanEvent` needs a literal `gesture` and no `pan` handler on the element. Linux accepts it only with `long-press(...); pan; sequence(0, 1)`. macOS and Windows refuse it.

## Drag handles

### Resize a sheet

A handle is an element that drags an ancestor, the target, which has a literal `id` that the handle names. For a sheet, the target has a numeric `height` bound to state and `box-sizing="border-box"`. The handle has `heightDragFor` and `heightrelease`, whose action receives the height and its velocity.

```contract
component Sheet:
  state sheetPx = 200
  action release(height: number, velocity: number):
    sheetPx = height
  view:
    column padding=16:
      column id="sheet" height=sheetPx box-sizing="border-box" background-color="AccentColor":
        transition="height 250ms ease-out"
        column heightDragFor="sheet" heightrelease=release touch-action="none" aria-label="Resize the sheet":
          text "Drag to resize"
```

- **Web:** the drag starts after more than 4 px of mostly vertical movement, and a cancelled drag sends no release. The height settles with the target's own `transition`, timed or spring.
- **iOS:** a downward drag that starts in a list resizes the sheet once the list is at its top. `detents(..., scroll=handoff)` passes one touch between a list and a sheet.
- **Android** blocks scrolling during the drag. **macOS** plays the `height` transition but does not deliver the drag yet. On **Linux**, the handle needs `touch-action="none"`, and the sheet takes at most one literal `height` transition, which plays on release.

### Move and zoom a photo

Put the moving element inside a clipping box, and a handle with `transformDragFor` inside the moving element. Both the clipping parent and the moving target must be plain views (`column` or `box`) with zero padding and zero border: the clipping parent sets `overflow="hidden"`, and the target sets `width="100%"`, `height="100%"` and `box-sizing="border-box"` (`lower-transform-drag-ineligible` warns when any of these are missing). The handle needs two actions: `transformgeometry` receives the clip's and the photo's width and height, on mount and on resize, and `transformrelease` receives x, y, scale and their three velocities. Without both, it is refused with `lower-transform-drag-handlers`.

```contract
component PhotoZoom:
  state x = 0
  state y = 0
  state zoom = 1
  state clipW = 0
  action measure(cw: number, ch: number, pw: number, ph: number):
    clipW = cw
  action place(nx: number, ny: number, scale: number, vx: number, vy: number, vscale: number):
    x = nx
    y = ny
    zoom = scale
  view:
    column width="100%" height=240 overflow="hidden" padding=0 border-width=0:
      column id="photo" width="100%" height="100%" box-sizing="border-box" padding=0 border-width=0:
        translate=`${x}px ${y}px`
        scale=zoom
        column transformDragFor="photo" transformgeometry=measure transformrelease=place touch-action="none" width="100%" height="100%" aria-label="Drag photo":
          box width="100%" height="100%" background-color="AccentColor"
```

On the web, omit `gesture` on the `transformDragFor` handle. Its drag recognizer ignores touches on elements with their own gestures.

For the release alone, put `gesture="photo-transform(...)"` on the moving element, as in [Gestures](#gestures). The web, iOS and Android deliver the drag, macOS does not deliver it yet, and Linux refuses it.

`touch-action` differs by host:

- **Web:** prints every CSS value. On an element with `gesture`, the page replaces your value with the one that the gesture needs. A `heightDragFor` or `transformDragFor` handle has a default value, and yours takes its place.
- **iOS:** takes literal `auto`, `none`, `pan-x` and `pan-y`, which choose the pans an enclosing scroll view can take. It refuses computed values and every other value, such as `manipulation`, `pinch-zoom` and `pan-left`, with `host.ios.node.N.style.touch_action`.
- **Android:** `none`, `pan-x` and `pan-y` narrow the axes an enclosing scroll view can take from a finger, but not from a mouse wheel.
- **macOS:** uses it to pick the axis of a `pan=` mouse drag.
- **Linux:** takes only `none`, and only on a `heightDragFor` or `reorderFor` handle. The canvases below take more.
- **Windows:** refuses it.

On iOS, macOS, Linux and the web, a `canvas` declared under [`surfaces` in `app.json`](../../@main/contract/reference/docs/recipes/gpu-module.md) keeps every scroll that starts on it by default. Write a literal `touch-action` to leave some scrolls to the page around it:

- `touch-action="pan-y"` leaves scrolls up and down.
- `touch-action="pan-x"` leaves scrolls to the sides.
- `touch-action="auto"` leaves both.

## Haptic patterns on iOS

On iOS, `apple.haptics` in `app.json` binds a cue to a [Core Haptics pattern](ios-haptics.md), an AHAP file under `haptics/`. The pattern plays wherever its cue plays: a `haptic` action, a press haptic, a gesture or a game. The other hosts ignore `apple.haptics`.

```json
{
  "name": "snap",
  "app": { "id": "org.example.snap", "name": "snap" },
  "apple": { "haptics": { "impact-rigid": "haptics/snap.ahap" } }
}
```

Gestures play cues on iOS: a swipe plays `impact-rigid` when it passes its knee, a drag plays `selection` at each detent, and a long press plays `impact-medium` as it begins. So this binding plays `snap.ahap` each time a `swipe(...)` gesture passes its knee. Android plays its own system haptics at these moments. The web plays none, unless a swipe [asks with `haptic=`](#gestures).

The cue keys are `selection`, `impact`, `impact-light`, `impact-medium`, `impact-heavy`, `impact-soft`, `impact-rigid`, `success`, `warning` and `error`. `impact` means `impact-medium`, so bind only one of the two. `exact check ios` reports these problems under `apple.haptics`: a key that is not a cue, a path that is not a relative `.ahap` path under `haptics/` or that is a symlink, an app with no haptic action, press haptic, gesture or game to play its cues, and a malformed pattern.

A pattern is `Version` 1.0 with at least one event. Event types are `HapticTransient`, `HapticContinuous`, `AudioContinuous` and `AudioCustom`. A `HapticContinuous` event lasts more than 0 and at most 30 seconds, and `ParameterCurve` points are in time order. Trailing commas are allowed. iOS plays the UIKit feedback instead of the pattern on the Simulator, on hardware without haptics, when playback fails, and when 32 cues are already waiting. Patterns stop when the scene goes inactive.

## Refusals

| Id | Hosts | When |
| --- | --- | --- |
| `lower-attr-value` | All | A `transition` names a layout property, has more than 8 entries or gives a spring a duration, or an `animation` uses a spring. |
| `lower-gesture-spec` | All | A `gesture` string, or one of the strings it chooses from, does not parse. |
| `lower-gesture-handler` | All | A gesture handler has no matching clause, such as `swiperight` on `swipe(left)`, or `pan=` sits beside `detents(...)`. |
| `web.static-required` | Web | An `animation-timeline` with a custom clock. A `dblclick`, `longpress`, `swipeleft`, `swiperight` or `detentrelease` handler without `gesture` on the same element. A `transformgeometry` handler without `transformDragFor` or with `gesture` on the handle. |
| `style.animation_timeline` | macOS, Linux | `animation-timeline` with any value. |
| `value.style.animation_timeline` | iOS, Android | `animation-timeline` with `scroll()` or `view()`. |
| `value.style.transition` | iOS, macOS | A transition property or easing the host does not animate. |
| `command.motion` | All but the web and Android | `motion(transition="none")`. |
| `command.motion.then` | All but the web | `motion("card", then=advance)`. |
| `value.style.layout_transition` | Android | A layout transition on a `scroll`, a box whose `overflow` scrolls, a field, a video, a native view, a `dialog`, a popover or a `button` with children. |
| `host.android.animation` | Android | An animation needs a literal or a choice between complete literal strings. |
| `host.android.transition.<property>` | Android | A transition names `opacity`, `rotate` or `translate` but cannot play. |
| `prop.gesture.haptic` | iOS, macOS, Linux | A swipe with `haptic=`. macOS and Linux take `haptic=none`. |
| `value.style.press_haptic` | Android, Linux | `-exact-press-haptic`. |
| `style-binding.computed` | iOS, macOS, Android, Linux | A computed `animation` value on iOS, a bound `transition` on Android, or a computed `touch-action` on macOS, Android or Linux. |
| `resources.transient` | iOS, macOS, Android, Linux | `when env.reducedMotion:` in a `style` block. |
| `host.macos.keyframe-animations` | macOS | An entry or exit animation uses an unsupported track, such as `background-color`. |

An id appears in the finding's message or in its `actual` field. Linux reports some refusals as plain messages, such as "unsupported Linux style PressScale".
