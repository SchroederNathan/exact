// Dynamic lengths and owner insets paired with their simpler alternatives.
pub(super) const CASES: &[super::Case] = &[
    (
        "row-length",
        r#"component App:
  state amount = 100
  action change:
    amount = amount + 1
  view:
    column:
      button "Go" press=change
      for i in range(4) key=i:
        view width=`${amount}px` height=6
"#,
        "`${amount}px`",
        "amount",
    ),
    (
        "card-width",
        r#"component App:
  state shown = false
  state cards = [1, 2]
  action show:
    shown = true
  action shrink:
    cards = [1]
  view:
    column:
      button "Show" press=show testId="show"
      button "Keep one" press=shrink testId="shrink"
      column testId="cards":
        if shown:
          for n in cards key=n:
            row width=(cards.length > 1 ? "calc(100vw - 96px)" : "calc(100vw - 48px)") height=32
"#,
        "cards.length > 1",
        "n > 0",
    ),
    (
        "fractional-percent",
        r#"component App:
  state amount = 100
  state count = 0
  action change:
    amount = 73.4 / 74.1 * 100
    count = 4
  view:
    column width=300:
      view width=`${amount}%` height=6 testId="bar"
      button "Go" press=change testId="go"
      for i in range(count) key=i:
        view width=`${amount}%` height=6 testId=`row-${i}`
"#,
        "width=`${amount}%` height=6 testId=`row-",
        "width=\"100%\" height=6 testId=`row-",
    ),
    (
        "fractional-percent-conditional",
        r##"component App:
  state done = 0
  action setDone(n: number):
    done = n
  view:
    column width=300 padding=48 gap=12:
      button "Half" press=setDone(3) testId="half"
      button "Two thirds" press=setDone(4) testId="thirds"
      button "Five sixths" press=setDone(5) testId="five"
      text `Done: ${done} of 6` testId="status"
      for k in [1, 2] key=k:
        row width=(k == 1 ? 2 : 1) height=4
      for id in [1] key=id:
        Meter(done=done)
component Meter:
  props:
    done: number
  view:
    row width=300 background-color="#CCCCCC":
      row width=`${done / 6 * 100}%` height=12 background-color="#0000FF" testId="bar"
"##,
        "width=`${done / 6 * 100}%`",
        "width=\"100%\"",
    ),
    (
        "notice-inset",
        r#"fn phone(gap: number) -> string = `calc(env(safe-area-inset-top) + ${gap}px)`
fn tablet(gap: number) -> string = `max(${gap}px, env(safe-area-inset-top))`
fn right(added: bool, gap: number) -> string = (added ? `calc(env(safe-area-inset-right) + 4px + ${gap}px)` : `max(env(safe-area-inset-right) + ${gap}px)`)
fn edge(choice: string?, gap: number) -> string:
  match choice { case some(v) => v, case none => `max(${gap}px, var(--exact-safe-area-inset-top, 0px))` }
component App:
  state seen = false
  state pane = false
  state fixed = some("calc(var(--exact-safe-area-inset-top, 0px) + 24px)")
  state gap = 16
  derive noticeEdge = fixed
  action show:
    seen = true
  action switchPane:
    pane = !pane
  action shift:
    gap = -7.375
  action refine:
    gap = 7.3
  state added = false
  action zero:
    gap = 0
  action near:
    gap = 16.0000001
  action combine:
    added = true
    gap = 12
  action cancel:
    gap = -4
    fixed = some("calc(var(--exact-safe-area-inset-top, 0px) + 12px)")
  view:
    main viewport-fit="cover" position="relative" width="100%" height="100%":
      button "Show" testId="show" press=show
      button "Switch" testId="switch" press=switchPane
      button "Shift" testId="shift" press=shift
      button "Refine" testId="refine" press=refine
      button "Zero" testId="zero" press=zero
      button "Near" testId="near" press=near
      button "Combine" testId="combine" press=combine
      button "Cancel" testId="cancel" press=cancel
      if seen:
        view testId="notice" position="absolute" top=(pane ? tablet(gap) : phone(gap)) left=`calc(env(safe-area-inset-left) - ${gap}px)` width=`min(65% + ${gap}px)` height=44
        scroll testId="port" position="absolute" top=0 left=0 width=220 height=160 padding-top=edge((pane ? none : noticeEdge), gap) padding-left=`calc(var(--exact-safe-area-inset-left, 0px) + ${gap}px)` padding-right=right(added, gap) padding-bottom=`calc(env(safe-area-inset-bottom) - ${gap}px)`:
          view testId="child" width=40 height=20
        scroll testId="fallback-port" position="absolute" top=170 left=0 width=220 height=100 padding-right=`calc(env(safe-area-inset-right, 0px) + ${gap}px)`:
          view width=40 height=20
"#,
        "${gap}",
        "10",
    ),
    (
        "comparison-inset",
        r#"fn edge(useInset: bool, gap: number) -> string = (useInset ? `max(env(safe-area-inset-top, 0px), ${gap}px, 4px)` : "calc(var(--exact-safe-area-inset-top, 0px) + 2px)")
fn bounded(useInset: bool, gap: number) -> string = (useInset ? `max(${gap}px, env(safe-area-inset-top))` : "calc(10% - 250px)")
fn folded(mode: number, gap: number) -> string:
  mode == 1 ? "calc(8px + 4px)" : mode == 2 ? "calc(10% + 4px)" : mode == 3 ? "unset" : `max(${gap}px, env(safe-area-inset-top))`
fn fixed(a: number, b: number) -> string = `calc(${a}px + ${b}px)`
fn bottom(mode: number, delta: number) -> string = (mode == 1 ? `calc(env(safe-area-inset-bottom, 0px) + 0.1px + ${delta}px)` : (mode == 2 ? `calc(env(safe-area-inset-bottom) + 0.3px + ${delta}px)` : (mode == 3 ? `calc(env(safe-area-inset-bottom)  +  9007199254740992px + ${delta}px + 4px - 4px)` : `calc(env(safe-area-inset-bottom) + 0.1px + ${delta}px)`)))
component App:
  state gap = 16
  state mode = 0
  state delta = 7.9
  state active = false
  action enable:
    active = true
  action shift:
    gap = 3
    delta = -0.1
  action fractional:
    delta = 2.0145801544189403
  action fallback:
    mode = 1
  action credit:
    mode = 2
    delta = -0.9666698455810561
  action cancel:
    mode = 3
    delta = -9007199254740992
  view:
    main viewport-fit="cover" width="100%" height="100%":
      button "Enable" testId="enable" press=enable
      button "Shift" testId="shift" press=shift
      button "Fractional" testId="fractional" press=fractional
      button "Fallback" testId="fallback" press=fallback
      button "Credit" testId="credit" press=credit
      button "Cancel" testId="cancel" press=cancel
      if active:
        scroll testId="sum" position="absolute" top=0 left=0 width=220 height=160 padding-top=`max(0px, env(safe-area-inset-top) + ${gap}px)` padding-left=`min(env(safe-area-inset-left) + 14px - ${gap}px + 1px, 15px)` padding-right=`max(0px, 9px - ${gap}px)`:
          view width=12 height=12
        scroll testId="clamp-first" position="absolute" top=0 left="calc(10% - 250px)" width=220 height=160 padding-top=bounded(mode == 1, gap):
          view width=12 height=12
        scroll testId="clamp-last" position="absolute" top=0 left=0 width=220 height=160 padding-top=bounded(mode != 1, gap):
          view width=12 height=12
        scroll testId="mixed" position="absolute" top=0 left=0 width=220 height=160 padding-top=`calc(env(safe-area-inset-top) + ${gap}px - 1e308px - 1e308px + 1e308vw)` padding-left=`calc(env(safe-area-inset-left) + ${gap}px - 1e308px - 1e308px + 1e308rem)` padding-bottom=`calc(env(safe-area-inset-bottom) + 1e308px + 1e308px + ${gap}px)` padding-right=`calc(env(safe-area-inset-right) + ${gap}px + (1e308px + 1e308px))`:
          view width=12 height=12
        scroll testId="indeterminate" position="absolute" top=0 left=0 width=220 height=160 padding-left=`calc(10% + ${gap}px + (1e308px + 1e308px) - (1e308px + 1e308px))` padding-top=`max(17px, 10% + ${gap}px + (1e308px + 1e308px) - (1e308px + 1e308px))`:
          view width=12 height=12 testId="indeterminate-child"
        scroll testId="folded" position="absolute" top=0 left=0 width=220 height=160 padding-top=folded(mode, gap) padding-left=fixed(8, 4) padding-bottom=`calc(env(safe-area-inset-bottom) + ${gap}px + 1e308px + 1e308px - 1e308px)`:
          view width=12 height=12
      scroll testId="port" position="absolute" top=0 left=0 width=220 height=160 padding-top=edge(active, gap) padding-left=`max(${gap}px, env(safe-area-inset-left, 0px) + var(--exact-safe-area-inset-left, 0px) + 4px)` padding-right=`min(env(safe-area-inset-right) + 4px, ${gap}px)` padding-bottom=bottom(mode, delta):
        view width=12 height=12 testId="child"
"#,
        "${gap}",
        "16",
    ),
    (
        "returned-inset",
        r#"type Measure = { value: number, word: string }
fn topEdge(on: bool, gap: number) -> string:
  let live = `calc(env(safe-area-inset-top) + ${gap}px)`
  match (on ? some(live) : none) { case some(x) => x, case none => "calc(10% + 4px)" }
fn leftEdge(on: bool, gap: number) -> string:
  let fixed = "calc(10% + 6px)"
  match (on ? some(fixed) : none) { case some(x) => x, case none => `max(${gap}px, env(safe-area-inset-left))` }
component App:
  state shown = false
  state on = false
  state gap = 1.5
  derive measure = Measure(value=gap, word=`max(${gap}px, env(safe-area-inset-right))`)
  derive rightEdge = on ? measure.word : "2rem"
  derive active = shown ? some(measure.value) : none
  action show:
    shown = true
  action swap:
    on = !on
  action shift:
    gap = 3
  view:
    main viewport-fit="cover" width="100%" height="100%" font-size=20:
      button "Show" testId="show" press=show
      button "Swap" testId="swap" press=swap
      button "Shift" testId="shift" press=shift
      view testId="direct" height=` ${gap}rem`
      scroll testId="zero" width=120 height=60 padding-top=`calc(0% + ${gap}px)` padding-bottom=`calc(10% + ${gap}px - 10%)`:
        view width=12 height=12
      if shown:
        scroll testId="port" position="absolute" top=0 left=0 width=220 height=160 padding-top=(match active { case some(n) => topEdge(on, n), case none => "0px" }) padding-left=leftEdge(on, gap) padding-right=rightEdge padding-bottom=`${gap}rem `:
          view width=12 height=12
"#,
        "rem",
        "px",
    ),
    (
        "copied-inset",
        r#"type Entry = { word: string }
component App:
  state gap = 12
  state current = Entry(word="6px")
  state words = ["7px"]
  state top = "4px"
  state left = "5px"
  action enable:
    current = Entry(word="calc(env(safe-area-inset-top) + 12px)")
    words = [`calc(env(safe-area-inset-left) + ${gap}px)`]
  action shift:
    top = current.word
    left = match first(words) { case some(v) => v, case none => "0px" }
  view:
    main viewport-fit="cover" width="100%" height="100%":
      button "Enable" testId="enable" press=enable
      button "Shift" testId="shift" press=shift
      scroll testId="port" position="absolute" top=0 left=0 width=220 height=160 padding-top=top padding-left=left:
        view testId="child" width=12 height=12
"#,
        "${gap}",
        "12",
    ),
    (
        "forwarded-inset",
        r#"type Entry = { word: string }
component App:
  state gap = 12
  state saved = "4px"
  state current = Entry(word="6px")
  action choose(value: string):
    saved = value
  action stage:
    current = Entry(word=`calc(env(safe-area-inset-top) + ${gap}px + 5px)`)
  action copy:
    saved = current.word + ""
  view:
    column width="100%" height="100%":
      Choice(id="enable", edge=`calc(env(safe-area-inset-top) + ${gap}px)`, pick=choose, reset=choose("4px"))
      Choice(id="alt", edge="6px", pick=choose, reset=choose(`calc(env(safe-area-inset-top) + ${gap}px + 2px)`))
      button "Stage" testId="stage" press=stage
      button "Copy" testId="copy" press=copy
      scroll testId="port" position="absolute" top=0 left=0 width=220 height=160 padding-top=saved:
        view width=12 height=12 testId="child"
component Choice(id: string, edge: string, pick: action(string), reset: action()):
  view:
    column:
      button "Pick" appearance="none" press=pick(edge) testId=id
      button "Reset" appearance="none" press=reset testId=`reset-${id}`
"#,
        "${gap}",
        "12",
    ),
    (
        "component-inset",
        r#"component App:
  state gap = 16
  state on = false
  action enable:
    on = true
  action shift:
    gap = 3
  view:
    column width="100%" height="100%":
      button "Enable" testId="enable" press=enable
      button "Shift" testId="shift" press=shift
      if on:
        Panel(edge=`calc(env(safe-area-inset-top) + ${gap}px)`)
      if !on:
        Panel(edge="8px")
component Panel(edge: string):
  state saved = edge
  view:
    view position="absolute" top=0 left=0 width=220 height=160 padding-left=saved padding-top=(match some(edge) { case some(v) => v, case none => "4px" }):
      view testId="child" width=12 height=12
"#,
        "${gap}",
        "12",
    ),
    (
        "option-inset",
        r#"component App:
  state gap = 16
  state on = false
  state choice = some(" 2rEM ")
  derive word = match choice { case some(v) => v, case none => "4px" }
  action toggle:
    on = !on
  view:
    main width="100%" height="100%" font-size=20:
      button "Go" press=toggle testId="toggle"
      scroll height=160 width=220 testId="port" padding-top=(on ? word : `max(${gap}px, env(safe-area-inset-top))`):
        view width=12 height=12
"#,
        "on ? word",
        "on ? `${gap}px`",
    ),
    (
        "owner-inset",
        r#"component App
  state gap = 16
  action shift
    gap = 7.375
  view
    main navigationKey="home" navigationBack="back" width="100%" height="100%"
      column navigationKey="home" position="absolute" inset=0 testId="page"
        button "Shift" testId="shift" press=shift position="absolute" bottom=0
        column position="absolute" top=0 width=120 height=200
          scroll testId="port" height=120 box-sizing="border-box" flex-shrink=1 -exact-safe-area-ignore="container top" padding-top=`max(${gap}px, var(--exact-safe-area-inset-top, 0px))`
            view width=32 height=16 testId="child"
          column height=120 flex-shrink=1 testId="peer"
        column position="absolute" top=0 left=140 width=120 height=200
          scroll height=120 box-sizing="border-box" flex-shrink=1 padding-top=gap
            view width=32 height=16
          column height=120 flex-shrink=1 testId="control"
"#,
        "${gap}",
        "16",
    ),
];
