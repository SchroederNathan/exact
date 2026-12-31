extension SceneTextAreaView {
  func configureFind(_ snapshot: Snapshot, enabled: Bool) {
    let hints: ExactSceneFieldHints? = snapshot.row(nodeId, .fieldhints)
    let find = enabled && (hints?.editor_events ?? 0) & 128 != 0
    guard usesFindBar != find else { return }
    if !find, let scroll = enclosingScrollView { macReleaseFindBar(scroll) }
    usesFindBar = find
    isIncrementalSearchingEnabled = find
  }
}

@MainActor func macOpenEditorFind(_ host: SessionView, _ id: UInt32) -> Bool {
  guard !host.retired, let scroll = host.views[id] as? SceneTextAreaScroll else { return false }
  let area = scroll.textArea
  guard area.usesFindBar, !area.hasMarkedText() else { return false }
  if host.routeSheets.holdFocus(host, id, kind: 103) { return true }
  guard host.focusMacNodeById(id, notifyEngine: true), !host.retired,
    host.views[id] === scroll, scroll.documentView === area, area.usesFindBar,
    !area.hasMarkedText(),
    let focus = area.window?.firstResponder as? NSView,
    scroll.ownsFindFocus(focus),
    (focus as? NSTextView)?.hasMarkedText() != true
  else { return false }
  let item = NSMenuItem()
  item.tag = NSTextFinder.Action.showFindInterface.rawValue
  area.performTextFinderAction(item)
  return true
}

@MainActor func macReleaseFindBar(_ scroll: NSScrollView) {
  guard scroll.findBarView != nil else { return }
  scroll.isFindBarVisible = false
  scroll.findBarView = nil
}

@MainActor func macFindAction(_ event: NSEvent, in window: NSWindow?)
  -> (NSTextFinder.Action, SceneTextAreaView, NSView)?
{
  let modifiers = event.modifierFlags.intersection([.command, .shift, .control, .option])
  let action: NSTextFinder.Action
  switch (event.charactersIgnoringModifiers?.lowercased(), modifiers) {
  case ("f", .command): action = .showFindInterface
  case ("g", .command): action = .nextMatch
  case ("g", [.command, .shift]): action = .previousMatch
  case ("\u{1B}", []): action = .hideFindInterface
  default: return nil
  }
  guard let focus = window?.firstResponder as? NSView,
    let scroll = focus.ancestorArea, let area = scroll.documentView as? SceneTextAreaView,
    area.usesFindBar, action != .hideFindInterface || scroll.isFindBarVisible,
    scroll.ownsFindFocus(focus)
  else { return nil }
  return (action, area, focus)
}

@MainActor func macEditorFind(_ host: SessionView, _ event: NSEvent) -> Bool {
  guard let window = event.window ?? host.window,
    let (action, area, focus) = macFindAction(event, in: window), area.host === host
  else { return false }
  if let editor = focus as? NSTextView, editor.hasMarkedText() {
    if action == .hideFindInterface && editor !== area {
      editor.inputContext?.discardMarkedText()
      if editor.hasMarkedText() { editor.insertText("", replacementRange: editor.markedRange()) }
    }
    return true
  }
  let item = NSMenuItem()
  item.tag = action.rawValue
  area.performTextFinderAction(item)
  if action == .hideFindInterface { window.makeFirstResponder(area) }
  return true
}

extension SceneTextAreaScroll {
  fileprivate func ownsFindFocus(_ focus: NSView) -> Bool {
    focus === documentView || findBarView.map { focus.isDescendant(of: $0) } == true
  }
}

extension NSView {
  fileprivate var ancestorArea: SceneTextAreaScroll? {
    var view: NSView? = self
    while let current = view {
      if let area = current as? SceneTextAreaScroll { return area }
      view = current.superview
    }
    return nil
  }
}
