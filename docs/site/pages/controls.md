# Controls on each host

Write a control in Contract with its HTML name, such as `button`, `select` or `input type="range"`. Add an ARIA role where needed, such as `role="tablist"`. A host can accept a control before it can draw it. The table shows both results for the six hosts that `exact check <host>` supports. [Web elements and styles](../../@main/web/ELEMENTS-AND-STYLES.md) covers the HTML and CSS that the web host writes for each element.

## Which control each host draws

| Control | Web | iOS | macOS | Android | Linux | Windows |
| --- | --- | --- | --- | --- | --- | --- |
| Button (`button`) | Yes | Yes | Yes | Yes | Yes | Yes |
| Text field (`input`) | Yes | Yes | Yes | Yes | Yes | Yes |
| Text area (`textarea`) | Yes | Yes | Yes | Yes | Yes | Yes |
| Switch (`input type="checkbox" switch`) | Yes | Yes | Yes | Yes | Yes | Yes |
| Checkbox (`input type="checkbox"`) | Yes | Refused | Yes | Yes | Yes | Yes |
| Radio button (`input type="radio"`) | Refused | Refused | Refused | Refused | Refused | Refused |
| Picker (`select`) | Yes | Yes | Yes | Yes | Yes | Yes |
| Slider (`input type="range"`) | Yes | Yes | Yes | Yes | Yes | Yes |
| Stepper (`input type="range" appearance="-exact-stepper"`) | Refused | Yes | Yes | Refused | Refused | Refused |
| Date (`input type="date"`) | Yes | Yes | Yes | Yes | Yes | Refused |
| Time (`input type="time"`) | Yes | Yes | Yes | Yes | Yes | Refused |
| Date and time (`input type="datetime-local"`) | Yes | Yes | Yes | Yes | Refused | Refused |
| Colour (`input type="color"`) | Yes | Yes | Yes | Refused | Not yet | Refused |
| File (`input type="file"`) | Refused | Yes | Yes | Refused | Yes | Refused |
| Progress bar (`progress value=…`) | Yes | Yes | Yes | Yes | Yes | Yes |
| Spinner (`progress`) | Yes | Yes | Yes | Yes | Yes | Yes |

"Refused" means `exact check` refuses the control, and "Not yet" means `exact check` accepts it without drawing a native widget yet. Each host draws these controls where the table says "Yes":

- **Web:** `<button>`, `<input>`, `<textarea>`, `<input role="switch">`, `<select>`, and `<progress>`.
- **iOS:** `UIButton`, `UITextField`, `UITextView`, `UISwitch`, `UIButton` with `UIMenu` (picker), `UISlider`, `UIStepper`, `UIDatePicker`, `UIColorWell` with `UIColorPickerViewController`, `UIDocumentPickerViewController`, `UIProgressView`, and `UIActivityIndicatorView`.
- **macOS:** `NSButtonCell`, `NSTextField`, `NSTextView`, `NSSwitch`, `NSButton` checkbox, `NSPopUpButton`, `NSSlider`, `NSStepper`, `NSDatePicker` (date, time or both), `NSColorWell`, `NSOpenPanel` behind an `NSButton` (file), a drawn bar (progress), and `NSProgressIndicator` (spinner).
- **Android:** `EditText` for text fields and text areas, a `PopupMenu` for a picker (a `ListPopupWindow` when an option has a second line), a `DatePickerDialog` for a date, a `TimePickerDialog` for a time, both in turn for a date with a time, and a canvas for buttons, switches, checkboxes, sliders, progress bars and spinners. [What Android shows](platforms/android.md#what-android-shows) covers the controls marked "Not yet".
- **Linux:** `GtkButton`, `GtkEntry`, `GtkTextView`, `GtkSwitch`, `GtkCheckButton`, `GtkDropDown`, `GtkScale`, `GtkProgressBar`, and `GtkSpinner`. A date or time button opens an editable field with a calendar or hour and minute lists. A file button opens a `GtkFileDialog`.
- **Windows:** drawn by Exact, with a system menu for a `select` and a native text editor over the focused field. A spinner is a still ring.

## Buttons

A `button` uses the host's default appearance. Styles such as `width`, `margin`, `opacity` or `flex-grow` keep that appearance. A `background-color`, a border or a corner radius turns it into a plain box that draws your styles. `appearance="none"` asks for the plain box even without those styles. `appearance="auto"` asks for the default appearance, and `exact check` refuses it with a background (`lower-button-style-attr`).

A default button that is wider than its caption centers it. On the web, iOS, macOS and Android, `text-align` on the button moves the caption to a side: `button "Continue" press=next width="100%" text-align="start"`. A symbol beside the caption moves with it, except on macOS, where it stays at the button's edge.

A plain box lays out its children as a CSS block does, on every host. Its text is centered on a line of its own, so an `svg` or `image` before it stands above it, at the left edge on the native hosts. To put an icon beside a label, make the button a flex container:

```contract
component App:
  state sent = false
  action send:
    sent = true
  view:
    button appearance="none" display="flex" align-items="center" justify-content="center" gap=8 press=send:
      svg width=20 height=20 viewBox="0 0 20 20" aria-hidden=true:
        circle cx=10 cy=10 r=8
      text (sent ? "Sent" : "Send times")
```

Add `flex-direction="column"` to center the icon over the label. Without `display="flex"`, `flex-direction`, `gap` and `align-items` do nothing, and `exact check` says so (`lower-flex-on-block`). It also warns about an icon and a label with no layout at all (`lower-button-stacks`).

A plain box fades to 45% while it is `disabled`. To draw your own disabled look, write an `opacity`, or read the same state in the button's `background-color`, `color`, border or `filter`, directly or through a `derive`. `opacity=1` keeps full strength. In a Windows contrast theme, the box keeps full strength and its text takes the theme's disabled color.

```contract
component App:
  state count = 0
  action add:
    count = count + 1
  action addFive:
    count = count + 5
  action reset:
    count = 0
  view:
    column gap=8 padding=16:
      text `Count: ${count}`
      button "Add one" press=add
      button "Add five" press=addFive background-color="-exact-secondary-background" border-radius=8 padding=12
      button "Reset" destructive=true press=reset
```

This app passes `exact check` on the web, iOS, Android, macOS and Linux. "Add one" and "Reset" use the host's buttons, and "Add five" is a plain box.

`destructive=true` marks a button that deletes or discards. The web draws its text in the system red, and Linux gives the button GTK's `destructive-action` style. An alert's action on iOS, macOS and Android, and a menu item on iOS, take the platform's destructive style. In a grouped list, the title of a `button` row is red. The value can change while the app runs: with `destructive=archived`, an enabled row turns red when `archived` becomes true.

Set `buttonStyle` to `plain`, `gray`, `tinted`, `filled`, `borderless`, `bordered`, `bordered-tinted`, `bordered-prominent`, `glass`, `prominent-glass`, `clear-glass` or `prominent-clear-glass`. iOS draws all twelve. Before iOS 26, the four glass styles draw as `bordered` or `bordered-prominent`.

The web accepts `buttonStyle` and ignores it: every style is the browser's plain button. To draw a prominent button there, give the button its own `background-color` in place of `buttonStyle`.

On macOS, `button "Review now" buttonStyle="bordered-prominent" press=review` is filled with the nearest `accent-color`, or else with the `AccentColor` of the app's Forma design, or else with the system's accent. So are `filled`, `prominent-glass` and `prominent-clear-glass`. AppKit draws a dark label on a light accent and a white one on the others, and leaves the accent out in a window that is not the key window. A disabled `filled` or `bordered-prominent` button is the system's grey. AppKit keeps the button’s natural size and draws its pressed and disabled states. If you lower `opacity` on a disabled prominent button, that value controls the dimming. The style leaves the window’s default action and Return key behavior unchanged.

On macOS, `plain` and `borderless` hide the bezel. AppKit also draws the four glass styles.

On Android, `filled` and `bordered-prominent` use the accent with a contrasting label. `tinted` and `bordered-tinted` use a lighter wash of the accent, `gray` uses a secondary fill and `bordered` draws an outline. The glass styles use a translucent fill. The other styles show just the caption. To use a parent’s font on a native button, write `appearance="auto" font-family="inherit"` on the button.

On the web, iOS and macOS, `flex-direction="column"` puts the second `text` of a native button under the first:

```contract
component App:
  state next = "10 minutes"
  action grade:
    next = "2 days"
  view:
    button press=grade buttonStyle="bordered-prominent" flex-direction="column":
      text "Good"
      text next
```

iOS shows the second line as the button's [subtitle](https://developer.apple.com/documentation/uikit/uibutton/configuration-swift.struct/subtitle), in UIKit's font for it, and VoiceOver reads one button, "Good 10 minutes". A `font-size`, `font-weight` or `color` on that `text` wins. UIKit starts both lines at the leading edge, and `text-align="center"` on the button centres them as the web does. macOS writes the second line in the size of AppKit's [footnote style](https://developer.apple.com/documentation/appkit/nsfont/textstyle-swift.struct/footnote) and centres both lines unless the button has a `text-align`. VoiceOver, and a style on that `text`, work as on iOS. Without the column, iOS and macOS show both texts as one title. The other hosts cannot stack them, and `exact check` refuses the column there (`lower-button-style-attr`): write one `text`, or a custom button.

On the web, iOS and macOS, a `progress` in a native button shows that the button is at work:

```contract
component App:
  state saving = false
  action save:
    saving = true
  view:
    button press=save buttonStyle="bordered-prominent" disabled=saving:
      if saving:
        progress aria-label="Saving"
      else:
        image "symbol:checkmark"
      text "Save"
```

- iOS shows [UIKit's own spinner](https://developer.apple.com/documentation/uikit/uibutton/configuration-swift.struct/showsactivityindicator) in the place of the symbol, and macOS a small `NSProgressIndicator`. The title stays, and the button is still one element with the system's disabled look.
- VoiceOver reads the title and then the `aria-label`. Without an `aria-label`, the system says that the button is in progress. In a browser, the words become part of the button's name.
- A native button holds one `progress` or one `image`. The `progress` takes only an `aria-label` and a `testId`, and a button without a title needs an `aria-label` of its own.
- In a navigation bar or a toolbar, the spinner stands alone, as a symbol does there, and the title names the button.
- Android, Linux and Windows refuse it. Put the `progress` beside the button there.

A native button without a width is as wide as its title. In a narrower one, the title takes more lines or ends with an ellipsis:

| Host | A title that is wider than the button |
| --- | --- |
| Web, iOS | It wraps, and the button grows to hold every line, at every text size. |
| macOS | It keeps one line, as an [AppKit push button](https://developer.apple.com/documentation/appkit/nsbutton/bezelstyle-swift.enum/push) does, and ends with an ellipsis. With `white-space="normal"` on the button, it wraps and the button grows. |
| Android, Linux, Windows | It keeps one line. Android and Linux end it with an ellipsis. |

A translation or a larger text size can make a title wider, so give a button a `width` only where a second line has room, and none on macOS, Android, Linux and Windows. For one line on iOS too, write `line-clamp=1` or `white-space="nowrap"`. A `height` of your own stays as it is and can cut the title off. For a title that wraps on every host, use `appearance="none"`.

A button whose title changes can keep one width: see [Keep a button as wide as its longest title](styles.md#keep-a-button-as-wide-as-its-longest-title).

Linux refuses `buttonStyle`. A `buttonStyle` with a `background-color` is refused on every host (`lower-button-style`).

## Text fields

An `input` or `textarea` uses the host's default appearance until you give it a background, a border or a corner radius. The web, macOS, Android, Linux and Windows draw a box or a fill. iOS draws nothing around the text, like a new [`UITextField`](https://developer.apple.com/documentation/uikit/uitextfield/borderstyle-swift.property), so an empty field needs a `placeholder` or something that shows where it is.

```contract
component App:
  state name = ""
  state code = ""
  action typeName(v: string):
    name = v
  action typeCode(v: string):
    code = v
  view:
    column gap=12 padding=16:
      input value=name input=typeName placeholder="Name" aria-label="Name"
      input value=code input=typeCode aria-label="Code" border="1px solid -exact-separator" border-radius=8 padding=12
```

`exact check ios` warns [`lower-field-invisible`](../../@main/diag/REFERENCE.md#lower-field-invisible) about a field that starts empty with neither. A field in a grouped list, a card or a bar gets no warning.

On macOS a field without a `height` is as tall as AppKit draws it, with its border: 24 points at the default size, and more with a larger font. A `textarea` has room for its `rows` inside its border. A `padding` above or below a field shares the room of the border, so a small one changes nothing. With a look of its own, a field is as tall as its line and its padding.

Put a form in a `scroll`. When the keyboard opens on iOS, the page ends at its top edge, also in a `modal` route, so a row of buttons below the `scroll` stands just above the keys. In an app that reads `keyboardHeight` from `exactViewport()`, a `modal` route keeps its height, and you make that room yourself. The `scroll` moves the focused field up to the middle of the space that is left, or until the form ends. The next field and the button after it then show above the keys, as they do in a phone's browser. In a sheet that grows when its keyboard opens, the field takes its place in the larger space. On Android the `scroll` moves only until the field itself shows, so give the field a `scroll-margin-bottom` as tall as what must stay in view below it. Outside a `scroll`, content that does not fit above the keyboard stays covered.

iOS and macOS can turn a typed straight quote into a curly one and two hyphens into a dash. Where the text must stay as typed, as in a tag, a code or a search, write `-exact-smart-quotes=false` or `-exact-smart-dashes=false` on the `input` or `textarea`. With `markup="markdown"` both are off unless you write `true`. On macOS, `-exact-text-replacement=false` also keeps the person's own text replacements out of the field. iOS cannot turn these off for one field and ignores that attribute. On the web, the browser decides.

A browser, iOS and macOS can offer to finish a sentence as a person types. Where the words must be their own, as in an answer to a question, write HTML's [`writingsuggestions=false`](https://html.spec.whatwg.org/multipage/interaction.html#writing-suggestions) on the `input` or `textarea`. It changes that field only and leaves spelling, correction and smart punctuation as they are. On the web, a field without it follows the page around it, and then the browser. On iOS and macOS it turns off inline predictions and Writing Tools, and the words above the iOS keyboard stay. `exact check` refuses it for Android, Linux and Windows.

### Show a long value on several lines

An `input` shows one line, so a long web address runs out of view. On Android, `-exact-text-axis="vertical"` wraps it. The field grows with its lines up to `max-height` and then scrolls. It is still an `input`: Return and the keyboard's action key run `submit`, and a pasted line break is dropped.

```contract
component App:
  state address = ""
  state applied = ""
  action apply:
    applied = address
  view:
    column gap=12 padding=16:
      input bind=address -exact-text-axis="vertical" field-sizing="content" width="100%" max-height="5rem" enterkeyhint="done" submit=apply placeholder="Feed address" aria-label="Feed address"
      text applied width="100%" overflow-wrap="break-word"
```

It needs `field-sizing="content"` and works with `type="text"`, `"url"` and `"email"`. `exact check` refuses it for the web, iOS, macOS, Linux and Windows so far. There, show the whole value below an ordinary field:

```contract
component App:
  state address = ""
  state applied = ""
  action apply:
    applied = address
  view:
    column gap=12 padding=16:
      input bind=address enterkeyhint="done" submit=apply placeholder="Feed address" aria-label="Feed address"
      text address width="100%" overflow-wrap="break-word"
      text applied width="100%" overflow-wrap="break-word"
```

For text that has line breaks of its own, use a `textarea`.

### Choose the keyboard type

Set `inputmode` on an `input` to choose the on-screen keyboard: `"numeric"` for a number pad, `"decimal"` for a number pad with a decimal separator, `"tel"`, `"email"`, `"url"` or `"search"`. The value stays text, as typed. `type="email"`, `type="tel"` and `type="url"` choose their keyboard themselves. See the [number field recipe](../../@main/contract/reference/docs/recipes/number-field.md) for a number pad with a **Done** button.

### Read an amount of money

Keep the text as the person typed it, and the amount as a whole number of cents. `parseNumber` gives nothing for text that is not a number, so say that and do not take it as 0. Many number pads have a comma and no point, so read "12,50" as 12.50. Removing the comma would make it 1,250. "1,250" can mean two amounts, so refuse it. Show the amount that you read, so that the person can check it before saving.

```contract
fn cents(typed: string) -> number?:
  let text = typed.trim().replaceAll(",", ".")
  let point = text.indexOf(".")
  let clear = (point < 0 || text.length - point <= 3) && !text.toLowerCase().includes("e")
  let n = clear ? parseNumber(text) ?? 0 : 0
  n > 0 ? some(round(n * 100)) : none

fn money(cents: number) -> string = formatNumber(cents / 100, "currency", "USD")

component App:
  state typed = ""
  state saved = 0
  derive amount = cents(typed)
  action type(v: string):
    typed = v
  action save:
    match amount:
      case some(n):
        saved = n
      case none:
        focus("amount")
  view:
    column gap=8 padding=16:
      input id="amount" value=typed input=type submit=save inputmode="decimal" placeholder="12.50" aria-label="Amount" aria-invalid=(typed != "" && amount == none) testId="amount"
      if typed != "":
        text (match amount { case some(n) => `Amount: ${money(n)}`, case none => "Write one amount, such as 12.50" }) role="status" testId="read"
      button "Save" press=save disabled=(amount == none) testId="save"
      text `Saved: ${money(saved)}` testId="saved"
```

This test types what a person might:

```contract-test
test "an amount is read as one sum or refused":
  type "amount" "12,50"
  expect text "read" == "Amount: $12.50"
  tap "save"
  expect text "saved" == "Saved: $12.50"
  type "amount" " 1250 "
  expect text "read" == "Amount: $1,250.00"
  type "amount" ".5"
  expect text "read" == "Amount: $0.50"
  type "amount" "1,250"
  expect text "read" == "Write one amount, such as 12.50"
  type "amount" "1.234,56"
  expect text "read" == "Write one amount, such as 12.50"
  type "amount" "abc"
  expect text "read" == "Write one amount, such as 12.50"
  type "amount" "-5"
  expect text "read" == "Write one amount, such as 12.50"
  type "amount" "1e3"
  expect text "read" == "Write one amount, such as 12.50"
```

- Send and store the cents. Sums of whole numbers stay exact, while `0.1 + 0.2` is not `0.3`.
- Change the text only when the person leaves the field, if at all. A change while they type moves the caret.
- For a budget that can be 0, write `n >= 0`. For a currency without cents, such as the yen, do not multiply by 100, and refuse a fraction.

### Offer suggestions under a field

On the web, a text field can offer suggestions while a person types. The field takes any other text too:

```contract
component App:
  state fruit = ""
  view:
    column gap=12 padding=16:
      input list="fruits" bind=fruit placeholder="Fruit" aria-label="Fruit" testId="fruit"
      datalist id="fruits":
        option "Apple"
        option "Pear"
        option "Plum"
      text `You chose ${fruit}`
```

The options can come from state or a `resource` through a `for`. Give an `option` a `value` when the field should hold something else than its text. A field with `type="password"` takes no `list`. The other hosts refuse `list` on a text field. Show a `button` for each suggestion below the field there.

## Edit a record field

Use `bind=draft.front` on an input to edit one field of a record in the current component's state. For a reusable control, declare which prop supplies its value and which action accepts an edit. Both inputs below update the same draft.

```contract
type Draft = { front: string, back: string }

component App:
  state draft = Draft(front="cat", back="猫")
  view:
    column:
      WordField(bind=draft.front)
      input bind=draft.back aria-label="Back"

component WordField(value: string, edit: action(string)):
  bind value = edit
  view:
    input value=value input=edit aria-label="Front"
```

`bind value = edit` pairs a prop of type `T` with an `action(T)`. The caller owns the state. Editing the front runs the equivalent of `draft = draft with { front: s }` in the caller, so an earlier edit to the back survives.

A component can declare one pair. To validate an edit or handle an optional record, pass the value and setter explicitly, as in `WordField(value=draft.front, edit=editFront)`.

## Switches, pickers and radio buttons

Use a switch for a setting that is on or off. iOS refuses a plain checkbox. For one choice among several, use a `select`. Every host refuses `input type="radio"`.

On iOS and macOS a switch takes the size that the system draws, which is wider than on the web: 63 by 28 on iOS 27 and 54 by 24 on macOS 27. Leave its `width` out, so the text beside it starts after it. On Android a switch is 52 by 32 and a checkbox 18 by 18, the sizes of Material 3, unless you give it a size of its own. When it is on, it is drawn in the nearest `accent-color`. A tap on the `label` around it, or in the 48 by 48 area around its middle, changes it as well. On Android 11 and later, TalkBack says its state in the same words as for a system control.

```contract
component App:
  state wifi = false
  state plan = "free"
  action setWifi(v: bool):
    wifi = v
  action choosePlan(v: string):
    plan = v
  view:
    column gap=8 padding=16:
      input type="checkbox" switch checked=wifi change=setWifi aria-label="Wi-Fi"
      select value=plan change=choosePlan aria-label="Plan":
        option "Free" value="free"
        option "Team" value="team"
      text `Plan: ${plan}`
```

This app passes `exact check` on the web, iOS, Android, macOS, Linux and Windows. A `select` holds only `option` and `optgroup` elements, and each `option` belongs in one of them or in a `datalist` (`lower-option-parent`).

On the web, iOS, macOS and Android, use `for`, `if` or `match` to change the list of options. Give each option a stable value so a choice survives a change in order. On these four hosts, the picker stays blank until an option matches the bound value.

```contract
component App:
  state plan = "team"
  state plans = ["free", "team"]
  action add:
    plans = ["business", "team", "free"]
  view:
    column gap=8 padding=16:
      select bind=plan aria-label="Plan":
        for id in plans key=id:
          option id value=id
      button "Show business plan" press=add
```

On Linux and Windows, use fixed options and bind a value that matches one of them. For a changing list on these two hosts, put a button for each choice in a column (`select.options`).

### Group options under headings

Put options in an `optgroup` to show them under a heading in the menu:

```contract
component App:
  state choice = "basic"
  state installed = ["basic", "cloze"]
  state offline = false
  action goOffline:
    offline = true
  view:
    column gap=8 padding=16:
      select bind=choice aria-label="Note type":
        optgroup label="Installed":
          for name in installed key=name:
            option name value=name
        optgroup label="Suggested" disabled=offline:
          option "Listening" value="listening"
      button "Go offline" press=goOffline
```

`label` is required, and it can change while the app runs. `disabled` disables every option in the group. A group holds options, directly or through `for`, `if` and `match`, and no other group. Options can also stand before, between and after the groups. The bound value finds its option in any group, so the choice stays when an option moves to another one. The platform draws the heading, which nobody can choose. A native menu leaves out the heading of a group without options.

This app passes `exact check` on the web, iOS, macOS and Android. Linux and Windows show the same headings and take no `for`, `if` or `match` among the options (`select.options`), so write each option out there.

### Explain an option under its title

A second `text` in an option explains it in the menu:

```contract
component App:
  state choice = "listening"
  view:
    column padding=16:
      select bind=choice aria-label="Note type":
        option "Basic" value="basic"
        option value="listening":
          text "Listening"
          text "Audio on front, transcript on back"
        option value="reading":
          text "Listening"
          text "Transcript on front, audio on back"
```

An option holds a string, one `text`, or two (`lower-option-text`). The menu draws both texts, so they take no attributes. An option with two needs a `value` (`lower-option-value`). The closed control shows the title only. A screen reader reads both in the menu.

The explanation stands under the title. Windows shows it in a column beside the titles, and macOS before 14.4 as the option's tooltip.

On the web, such a `select` is a [customizable select](https://developer.mozilla.org/en-US/docs/Learn_web_development/Extensions/Forms/Customizable_select): the page draws the menu, in its light or dark scheme, and a phone shows it in place of the system's picker. The closed control keeps the border, padding, font and colours that you write, and it is as wide as the chosen title unless you give it a `width`. A browser without customizable selects, such as Firefox 159, and a `select multiple` show both texts on one line with a space between them.

### Choose several values on the web

Write `select multiple` for a list in which a person can choose more than one option. Each `option` says with `selected` whether it is chosen, and `change` hands its action the values of all chosen options as a `string[]`, in the order they are written.

```contract
type Filter = { id: string, label: string, active: bool }

component App:
  state filters = [Filter(id="deck-1", label="Study", active=true), Filter(id="deck-2", label="Study", active=false), Filter(id="verbs", label="Verbs", active=false)]
  action choose(ids: string[]):
    filters = filters.map(f => f with { active: ids.includes(f.id) })
  view:
    column padding=16:
      select multiple change=choose aria-label="Filters":
        for f in filters key=f.id:
          option f.label value=f.id selected=f.active
```

Give each option its own `value`. Labels can repeat. If the action leaves the state as it was, the browser's selection goes back to it. `select multiple` takes no `value`, `input` or `bind`. For an `Id<T>`, write `value=formatId(id)`.

`exact check` refuses `select multiple` on every host but the web. There, write a switch (`input type="checkbox" switch`) for each choice, or a `select` of one value.

### Choose one entity by its ID

Give a `select` an `Id<T>` value to have the compiler hold every option and the change action to that entity. The host still receives strings.

```contract
type Deck = { id: Id<Deck>, name: string }

component App:
  state deck = parseId<Deck>("inbox")
  state inbox = Deck(id=parseId<Deck>("inbox"), name="Inbox")
  state travel = Deck(id=parseId<Deck>("travel"), name="Travel")
  action choose(value: Id<Deck>):
    deck = value
  view:
    column gap=8 padding=16:
      select value=deck change=choose aria-label="Deck":
        option inbox.name value=inbox.id
        option travel.name value=travel.id
      text `Deck: ${formatId(deck)}`
```

To omit the action, write `select bind=deck aria-label="Deck":`. An option with a card's ID is refused at that option (`type-id-mismatch`), as is one with a plain string or no `value` (`type-id-raw`). An action that takes another type is refused at `change` (`type-handler-payload`). The `value` of the action's optional `InputEvent` stays a string.

### Limit a time to an overnight range

On `input type="time"`, a `min` later than `max` sets a range that runs past midnight. This app keeps a time from 23:00 through 02:00:

```contract
component App:
  state start = "23:30"
  action setStart(v: string):
    if v >= "23:00" || (v != "" && v <= "02:00"):
      start = v
  view:
    input type="time" min="23:00" max="02:00" value=start change=setStart aria-label="Start"
```

The macOS and Linux pickers accept only times in the range. Android moves a time outside it to the nearer end. In a browser, a person can still type a time outside it, so check the value in the action as shown. The `v != ""` test ignores a cleared field.

iOS refuses a `min` later than `max` (`host.ios.time-precision`). For iOS, leave out `min` and `max` and keep the check in the action. Windows refuses time inputs.

### Ask for a date with a time

`input type="datetime-local"` picks a date and a time in one control. Its value is text such as `"2027-01-09T00:30"` with no time zone, so it names the same wall time wherever the app runs. This app offers the 90 minutes around midnight:

```contract
component App:
  state reminder = ""
  view:
    column gap=8 padding=16:
      input type="datetime-local" min="2027-01-08T23:30" max="2027-01-09T01:00" bind=reminder aria-label="Reminder"
      text (reminder == "" ? "No reminder" : reminder)
```

The iOS and macOS pickers offer 00:30 on the ninth and not on the eighth. They open at the current minute, moved into the limits, and write the state when you press Done. An empty value shows a calendar symbol with no date.

Android asks for the date and then for the time. Back in the second dialog returns to the date. The state changes once, when you confirm the time, and Cancel in either dialog leaves it as it was. The button shows the value in the reader's language, or a dash when it is empty.

`exact check ios` and `exact check macos` refuse a literal that is not written `YYYY-MM-DDTHH:mm` and a `min` later than `max` (`host.ios.time-precision`, `host.macos.time-precision`). Linux and Windows refuse the control. There, use `input type="date"` with a `select` for the time, or a text field on Windows.

### Offer a time in steps

`step` is a number of seconds on a time input, so `step="900"` offers a time every 15 minutes:

```contract
component App:
  state reminder = "08:00"
  view:
    column gap=8 padding=16:
      input type="time" min="08:00" max="18:00" step="900" bind=reminder aria-label="Reminder"
      text `Reminder at ${reminder}`
```

The iOS wheel shows 00, 15, 30 and 45. On macOS an arrow key goes to the next or the previous quarter, and a typed minute becomes the quarter before it. `datetime-local` takes the same `step`. A value the app sets between two steps opens at the step before it.

Android's clock shows every minute and has no limits. When you confirm a time outside `min` and `max` or between two steps, the state gets the nearest time they allow, or the later of two as near. A value between two steps opens at that time too. Steps count from `min`, or from midnight without one, and a `step` above one day (`86400`) on a time input is ignored. The clock has no seconds.

The iOS and macOS pickers count minutes from the hour, so a `step` has to divide the hour into whole minutes and a `min` has to be a literal on a step. Without `step`, the pickers offer every minute. They offer every day of a date input. `exact check` refuses any other step (`host.ios.time-step`, `host.ios.date-step` and the same keys for `macos`). For Mondays only, use a `select` with those days, or check the day in the action.

A browser accepts a typed time between two steps, so check the value in the action there. Linux offers every minute.

### Choose a colour

`input type="color"` shows a colour and opens the system's colour picker. Its value is text such as `"#336699"`: a `#`, six lower-case hex digits and no opacity. This app shows each colour in the preview while you try it, and saves the one you keep:

```contract
component App:
  state tint = "#336699"
  state saved = "#336699"
  action preview(value: string):
    tint = value
  action save(value: string):
    saved = value
  action reset:
    tint = saved
  view:
    column gap=12 padding=16 align-items="flex-start":
      input type="color" value=tint input=preview change=save aria-label="Highlight color"
      text "Highlighted text" background-color=tint
      button "Reset" press=reset
```

`input` runs for each colour that you try. `change` runs once, when the picker closes on another colour than it opened on. When the app writes another colour in between, the control and the open picker show it. As in a browser, a value that is not written `#rrggbb` shows black.

On iOS the picker is a sheet on an iPhone and a popover on an iPad. On macOS it is the system's colour panel, which closes the choice when you close the panel or open it for another control. VoiceOver reads the `aria-label` and the colour. Android and Windows refuse the control, and Linux shows a text field. There, offer the colours as buttons or in a `select`.

### State-bound attributes on the web

Bind the attribute to the state it follows. For example, `button "Minus" press=dec disabled=(count == 0)` starts disabled when the count is zero. A press on a second button that raises the count to one enables Minus.

The page updates the existing control. A text field can change its `placeholder` or `disabled` state while the browser keeps the text you typed. A button can change its `aria-label`, `title` or `aria-expanded`. For [routed tabs](navigation.md#tabs), use `aria-selected=(nav.tab == "mail")`.

## Tabs and segmented choices

A tab bar is a `row role="tablist"` of `button role="tab"` buttons, each with `aria-selected`, and a `role="tabpanel"` for the content. A segmented choice is a `role="radiogroup"` of `button role="radio"` buttons, each with `aria-checked`. Bind each button’s state to the current choice.

```contract
component App:
  state tab = "day"
  action pick(v: string):
    tab = v
  view:
    column gap=8 padding=16:
      row role="tablist" aria-label="Range":
        button "Day" role="tab" aria-selected=(tab == "day") aria-controls="panel" press=pick("day")
        button "Week" role="tab" aria-selected=(tab == "week") aria-controls="panel" press=pick("week")
      column id="panel" role="tabpanel":
        text (tab == "day" ? "Today" : "This week")
```

This app passes `exact check` on the web, iOS, Android, macOS and Linux.

- On the web, the arrow keys move focus between the tabs of a `tablist`: left and right, or up and down with `aria-orientation="vertical"`.
- On Linux, the arrow keys move to the next or previous `tab` or `radio` button in its group and press it.
- On iOS, a `row role="radiogroup"` of two or more plain native `radio` buttons is a segmented control. A tap on the selected segment runs its `press` again, for example to scroll the shown list back to its start.
- On macOS, a `tablist` or `radiogroup` is an `NSSegmentedControl` when it holds two or more native buttons with the matching role and only text inside, one of them is selected, and they stand in one row with no gap between them. A `radio` button can instead hold a single `symbol:` image, and its `aria-label` then names the segment. Neither the group nor its buttons have a background or border of their own, the buttons have no key or hover action, and a symbol has no tint. Each group counts for itself: one with a `tab` or `radio` button of your own drawing, or with `appearance="none"`, stays a row of single buttons beside others that are segmented controls.

Exact supplies no arrow keys for other group roles, such as `listbox` and `tree`. `exact check` warns `lower-role-keys` unless the group or its members have a `keydown` action.

## Toolbars and grids on the web

On the web, a `role="toolbar"` and a `role="grid"` are each one Tab stop, and the arrow keys move inside them. Your app writes no key handling.

```contract
component App:
  state bold = false
  state day = 2
  action embolden:
    bold = !bold
  action pick(n: number):
    day = n
  view:
    column gap=8 padding=16:
      row role="toolbar" aria-label="Format" gap=4:
        button "Bold" aria-pressed=bold press=embolden
        button "Plain" disabled=(!bold) press=embolden
        link "Help" href="#help"
      column role="grid" aria-label="Days":
        for week in [0, 1] key=week:
          row role="row":
            for n in [1, 2, 3] key=n:
              button `${week * 3 + n}` role="gridcell" aria-selected=(day == week * 3 + n) press=pick(week * 3 + n)
```

- In a toolbar, Left and Right move between its buttons, links and checkboxes, and go around at the ends. With `aria-orientation="vertical"`, Up and Down do. Home and End reach the first and the last.
- In a grid, put the cells of each line in a `role="row"`. A cell is a `gridcell`, `columnheader` or `rowheader`. The arrows move by one cell and stop at the edges. Home and End reach the ends of the row, and Control with Home or End the first and the last cell. In a virtualized list these are cells of the rows that are loaded.
- A cell with buttons or links gives the focus to them, one after another. A cell of plain text takes the focus itself.
- If a row leaves out a cell, give its other cells their `aria-colindex`, so that Up and Down stay in the column. They pass a row that has no cell there. A cell that fills several columns is a `td` or `th` with `colspan`.
- Tab returns to the control that had the focus last, or in a grid to the cell with `aria-selected=true`.
- Left and Right follow the writing direction. Disabled and hidden controls are passed over. If the focused control is removed or disabled, the nearest one takes the focus.
- A text field, a `select`, a slider, and a group inside with its own role each keep their keys and their own Tab stop.

A `keydown`, `keycapture` or `keyup` action on the group or on an element inside it, other than a text field, turns all of this off for that group, and your action supplies the keys. To hear other keys, such as Page Down for the next month, put the action on an element around the group. It hears the arrows too, after they have moved the focus.

macOS, Android, Linux and Windows do not supply these keys yet, so `exact check` warns `lower-role-keys` there unless you write the `keydown` action. iOS refuses the two roles in either case. A toolbar with [`toolbarPlacement`](navigation.md#put-actions-and-search-at-the-bottom) is a native bar and needs no keys. For an app that ships on the web and on another host, write `role=(page.platform == "web" ? "toolbar" : "group")`, with `resource page = exactPage() as shape Page`. In a group, each button is a Tab stop as elsewhere on that host.

## Press a widget on the web

Give a `row`, `column`, `box` or `text` the role it plays in its group. For example, a listbox can move focus with the arrows and select the focused fruit with Enter or Space.

```contract
component App:
  state active = "apple"
  state selected = "apple"
  action pick(fruit: string):
    selected = fruit
  action move(key: string, event: KeyboardEvent):
    if key == "ArrowDown" || key == "ArrowUp":
      preventDefault()
      let next = active == "apple" ? "banana" : "apple"
      active = next
      focus(next)
  view:
    column role="listbox" aria-label="Fruits" keydown=move:
      row id="apple" role="option" tabindex=(active == "apple" ? 0 : -1) aria-selected=(selected == "apple") press=pick("apple"):
        text "Apple"
      text "Banana" id="banana" role="option" tabindex=(active == "banana" ? 0 : -1) aria-selected=(selected == "banana") press=pick("banana")
```

Exact leaves [focus within the group](accessibility.md#focus) to you for `option`, `treeitem`, `gridcell`, `row`, `menuitem`, `menuitemcheckbox`, `menuitemradio`, `tab` and `radio` on these elements. A role can also vary by item, as in `role=(branch ? "treeitem" : "option")`.

In a list of fallback roles such as `role="custom link"`, the first recognized role determines the Tab stop and activation keys.

Enter clicks the focused widget after your `keydown` actions. Space does too unless its role is `link`. Call `preventDefault()` if your action already handles the key. The click has `detail` 0. Holding the key, composing text, or holding Control, Alt or Meta adds no click.

## Sliders and progress

`input type="range"` follows HTML's rules. `min` is 0 and `max` is 100 by default, and a `max` below `min` becomes `min`. `step` is 1 by default, and `step="any"` removes it. A value is held between `min` and `max` and moved to the nearest step from `min`. A range with no `value` shows the midpoint.

`progress` with a `value` is a bar, and without one a spinner. `max` is 1 unless it is a number above 0, and `value` is 0 unless you give one, held between 0 and `max`. Android uses the nearest `accent-color` for both indicators. With animations off, the spinner shows a still ring.

On iOS and macOS 26, a slider can fill from a value inside its range. `-exact-neutral-value=1` on a playback speed from 0.5 to 2 fills from 1 to the speed on either side, and shows no fill at 1. The bounds, the steps and what VoiceOver reads stay the same. Earlier versions of iOS and macOS fill from `min`. The web, Android, Linux and Windows refuse the attribute, so put such a slider in the app's iOS or macOS entry.

```contract
component App:
  state speed = 1
  view:
    row gap=12 padding=16 align-items="center":
      input type="range" min=0.5 max=2 step=0.25 bind=speed -exact-neutral-value=1 aria-label="Playback speed" flex-grow=1
      text `${speed}×`
```

On the web and in a GTK window on Linux, a slider can mark suggested values along its track. Put them in a `datalist` in the same component and name it with `list`:

```contract
component App:
  state goal = 15
  view:
    column gap=12 padding=16:
      input type="range" min=5 max=25 step=5 list="goals" bind=goal height=40 aria-label="Minutes" testId="goal"
      datalist id="goals":
        option "5" value="5"
        option "10" value="10"
        option "15" value="15"
        option "20" value="20"
        option "25" value="25"
      text `Daily goal: ${goal} min`
```

A mark changes no value: `min`, `max` and `step` decide what the slider can hold. An `option` that is `disabled`, is outside `min` and `max` or falls between two steps has no mark. Linux shows no marks while two of them would be closer than 8 pixels. A browser decides for itself what to draw, and draws none on a slider with your own track or thumb. iOS, macOS, Android and Windows refuse `list`. The slider moves by `step` there without it.

On the web, on Windows and in a GTK window on Linux, a drag sends `input` for each new value, and `change` once if it ends at another value. To show a preview only while the person holds the slider, use the pointer events of the range. They also run when the drag ends at the value it began from, which sends no `change`:

```contract
component App:
  state page = 2
  state saved = 2
  state previewing = false
  action begin:
    previewing = true
  action preview(n: number):
    page = n
  action commit(n: number):
    saved = n
  action finish:
    previewing = false
  action cancel:
    previewing = false
    page = saved
  view:
    column gap=12 padding=16:
      input type="range" min=1 max=5 value=page pointerdown=begin pointerup=finish pointercancel=cancel input=preview change=commit aria-label="Page"
      if previewing:
        text `Preview of page ${page}`
      text `Page ${saved}`
```

`pointerup` comes before `change`. `pointercancel` comes instead of `pointerup` when the system takes the pointer, and no `change` follows. A key sends `input` and `change` and no pointer event. The web, Linux and Windows accept all three events. On Linux and Windows, a slider that the app disables or hides with `display="none"` during a drag also sends `pointercancel`. A slider that an `if` removes sends nothing more, so end the preview in the action that removes it. For the other hosts, show the preview while `page != saved`.

`appearance="-exact-stepper"` draws a range as the platform's stepper on iOS and macOS: two buttons that move the value by `step` and repeat while held. The bounds, the value and the events are the slider's: the action hears `input` for each step and `change` once, when the button is let go. The stepper shows no number, so write it in the text beside. `contract vocab native-stepper` has an example. `contract vocab stepper` shows plus and minus buttons for every host.

On Android a slider is 48 px high in the nearest `accent-color`. A press on its track moves the thumb there. A drag along the slider moves the thumb, and a drag that starts across it scrolls the page. The action hears `input` for each new value and `change` when the finger lifts. If the system takes the touch back, the slider returns to the value it had, with one more `input` and no `change`.

```contract
component App:
  state volume = 50
  action setVolume(v: number):
    volume = v
  view:
    column gap=8 padding=16:
      input type="range" min=0 max=100 step=5 value=volume input=setVolume aria-label="Volume"
      progress value=0.4 aria-label="Upload"
      progress aria-label="Loading"
```

This app passes `exact check` on the web, iOS, macOS, Android and Linux. A range and a progress bar fill the width they are given. `width="auto"`, or a parent that shrinks to fit its content, gives them their own width instead. A `select` is no wider than the element that holds it.

## Accessible names and roles

`exact check` refuses a control with no name on every host. A control is a button, a link, a text field, a checkbox or switch, a radio button, a slider, a date or time picker, a file picker, a `select` and each of its `option`s, and any element with a widget role, such as `role="tab"`. Its name is the first of:

1. A non-empty `aria-labelledby`.
2. A non-empty `aria-label`.
3. For an `input`, `textarea` or `select`, the nonempty `text` title in a `label` that wraps the title and that one control.
4. For a button, link, option or role named from its content, the text inside it or an image with nonempty `alt`.

An `option` always needs text, because that is what the menu shows. Its `aria-label` replaces the text for a screen reader on the web, iOS and macOS, as in `option "Arc." value="deck-42" aria-label="Archived"`. On iOS and macOS the closed control has it as its value too. The menus of Android, Linux and Windows read the text.

On Android, a `label` can wrap a text field, a `textarea`, a checkbox, a switch or a slider. Put `aria-label` directly on any other control.

A `placeholder` is not a name, and neither is a symbol's own name, so a button that holds only `image "symbol:add"` needs an `aria-label`. A control with `aria-hidden` needs none. Neither does a button directly in a route's `header` with `-exact-button-role="close"`, `"cancel"` or `"confirm"`, because [iOS and macOS name it](navigation.md#close-cancel-and-done-with-the-systems-words). The other hosts need a title there, or an `-exact-fallback-title`. [`lower-control-unnamed`](../../@main/diag/REFERENCE.md#lower-control-unnamed) reports a control that nothing names, and [`lower-control-image-unnamed`](../../@main/diag/REFERENCE.md#lower-control-image-unnamed) a control that shows only an image.

Linux and Windows refuse `aria-labelledby`, so name a control with `aria-label` in an app that ships on either host. Both also refuse `aria-description`, `aria-current`, `aria-required`, `aria-disabled`, `aria-valuetext` and `aria-activedescendant`. Both accept `aria-describedby`, which describes a control with the text of the elements whose `id`s it lists. On Linux, that works on a button, link, checkbox, switch, slider or text field. [Accessibility and screen readers](accessibility.md#states) shows which states each host reads out.

A `role` must be an ARIA role: `exact check` refuses a misspelt one, such as `role="buton"` (`lower-unknown-role`). iOS and macOS refuse some roles:

| Roles | Refused on |
| --- | --- |
| `banner`, `combobox`, `contentinfo`, `figure`, `form`, `log`, `region`, `slider`, `timer`, `treegrid`, and `spinbutton` unless it [takes the arrow keys](accessibility.md#build-a-stepper) | iOS and macOS |
| `article`, `complementary`, `dialog`, `grid`, `gridcell`, `listbox`, `main`, `meter`, `navigation`, `note`, `row`, `search`, `table`, `toolbar`, `tooltip`, `tree`, and `option` or `treeitem` on a button | iOS |
| `menu` and `menuitem`, except in a [menu](interactions.md#dialogs-menus-and-sheets) | iOS |
| `img` | macOS |

These roles pass on every host: `alert`, `group`, `heading`, `list`, `listitem`, `progressbar`, `radiogroup`, `separator`, `status`, `tablist` and `tabpanel`, and on a button, `button`, `checkbox`, `link`, `radio`, `switch` and `tab`.

## Accent colour on controls

An `accent-color` on a control or on an element around it, or an `AccentColor` token in the app's [Forma design](forma.md), sets a control's accent colour. Some hosts keep the platform's accent on some controls, such as macOS on a switch or a slider. `exact check` warns `forma-unreachable` for each, but only for the hosts that the app ships: the keys under `host` in `app.json`. `exact check <host>`, such as `exact check macos`, limits this warning to that host.

Text, fills, borders, symbols and SVG shapes in the system colour `AccentColor` take the nearest `accent-color` too. `AccentColorText` is then black or white, whichever has more contrast with it.

```contract
component App:
  state on = false
  action setOn(v: bool):
    on = v
  view:
    column gap=8 padding=16 accent-color="-exact-system-green":
      input type="checkbox" switch checked=on change=setOn aria-label="Wi-Fi"
      input type="range" min=0 max=10 value=5 aria-label="Level"
```

With `"host": {"ios": {"minimumOS": "17.0"}, "macos": {"minimumOS": "14.0"}}` in `app.json`, this app passes `exact check` on the web, iOS, macOS, Android, Linux and Windows. Plain `exact check` and `exact check macos` warn that macOS draws the switch and the slider in the system accent. Without the `host` keys, `exact check` does not warn.

## Content helpers

`exact:content` is a library of Contract components for an app's content that comes with Exact. Import a part by name with `use`, and call it with parentheses. Pass every prop, with `none` for an option you don't need. Only `Badge`'s `ink` has a default, `none`, so you can leave it out.

```contract
use EmptyState from "exact:content"

component App:
  state count = 0
  action add:
    count = count + 1
  view:
    column flex=1:
      if count == 0:
        EmptyState(symbol="symbol:sparkles", title="No habits yet", message="Add one to start a streak."):
          button "Add a habit" press=add
      else:
        text (count == 1 ? "1 habit" : `${count} habits`)
```

This app passes `exact check` on the web, iOS, Android, macOS, Linux and Windows. `EmptyState` draws a centred symbol, a title and a message, with the `button` you indent under it.

### Props of the other parts

Wrap an optional value in `some`, as in `tint=some("AccentColor")`. The last column says on which hosts a call inside a `column` with every option set to `none` passes `exact check`. Keep `AnswerTile` and `RoundButton` inside a parent element. Both choose what to draw with a conditional, which cannot be the root of a view.

| Part | Props | Passes `exact check` on |
| --- | --- | --- |
| `Badge` | `label: string`, `tint: string?`, `ink: string? = none` | All six |
| `Count` | `value: number` | Web, Android; [only in a `link` of a grouped list](interactions.md#show-a-count-on-a-link) |
| `RowText` | `title: string`, `detail: string`, `value: string?` | Web, Android, macOS, Linux, Windows |
| `StatBar` | `label: string`, `value: string`, `fraction: number`, `tint: string?` | Web, Android, macOS |
| `AnswerTile` | `label: string`, `status: string`, `press: action`, `testId: string` | Web, iOS, Android, macOS, Windows |
| `RoundButton` | `label: string`, `tint: string?`, `press: action`, `disabled: bool`, `testId: string` | iOS, Android, macOS |
| `SummaryCard` | `label: string`, `value: string`, `detail: string`, `progress: number?`, `symbol: string?` | Web, iOS, Android, macOS, Windows |
| `RingProgress` | `label: string`, `value: string`, `fraction: number`, `tint: string?` | iOS |
| `DoneMark` | `caption: string`, `done: bool` | Web, iOS, Android, Linux, Windows |

- **`fraction` and `progress`** run from 0 to 1.
- **`status`** is `"idle"`, `"selected"`, `"correct"`, `"wrong"`, `"dimmed"` or `"chosen"`.
- **`ink`** sets the label colour of a `Badge`.
