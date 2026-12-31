extension ExactMacAppDelegate {
  @MainActor func exerciseWindow() {
    applicationDidFinishLaunching(Notification(name: NSApplication.didFinishLaunchingNotification))
    guard let window, let host = sessionView, let menu = NSApp.mainMenu else {
      fatalError("wrong session")
    }
    func id(_ name: String) -> UInt32? { host.testIds.first { $0.value == name }?.key }
    func text(_ name: String) -> String? { id(name).flatMap { host.snapshot?.text($0) } }
    func until(_ step: String, _ ready: () -> Bool) {
      let limit = Date().addingTimeInterval(8)
      repeat {
        if Date() > limit {
          fatalError(
            "\(step), \(String(describing: window.firstResponder)), \(text("count") ?? "-"), \(text("note") ?? "-")"
          )
        }
        _ = RunLoop.main.run(mode: .default, before: Date().addingTimeInterval(0.05))
      } while !ready()
    }
    until("mount") { id("note") != nil && macEditsSettled(host) }
    if !window.isKeyWindow { window.becomeKey() }
    let scroll = host.views[id("note")!] as! SceneTextAreaScroll
    let area = scroll.textArea
    var target: NSWindow = window
    func key(_ value: String, _ code: UInt16, _ flags: NSEvent.ModifierFlags = .command) {
      let event = NSEvent.keyEvent(
        with: .keyDown, location: .zero, modifierFlags: flags,
        timestamp: ProcessInfo.processInfo.systemUptime, windowNumber: target.windowNumber,
        context: nil, characters: value, charactersIgnoringModifiers: value, isARepeat: false,
        keyCode: code)!
      guard host.monitorInput(event) != nil else { return }
      // The offscreen window has no app-wide Undo target. Send Undo to the window directly.
      if value != "z" && flags.contains(.command) && menu.performKeyEquivalent(with: event) {
        return
      }
      if !target.performKeyEquivalent(with: event) { target.sendEvent(event) }
    }
    precondition(window.makeFirstResponder(area))
    let note = area.string
    area.insertText("x", replacementRange: NSRange(location: 0, length: 0))
    until("edit") { text("note") == "x" + note && macEditsSettled(host) }
    area.moveToEndOfDocument(nil)
    until("end") { area.visibleRect.minY > 0 }
    let other = host.views[id("other")!] as! SceneTextAreaScroll
    precondition(window.makeFirstResponder(other.textArea))
    precondition(host.performAccessiblePress(id("find")!))
    until("open") { scroll.isFindBarVisible && window.firstResponder !== area }
    precondition(!other.isFindBarVisible)
    let query = window.firstResponder as! NSTextView
    query.selectAll(nil)
    query.insertText("needle", replacementRange: query.selectedRange())
    let last = NSRange(location: note.utf16.count - 5, length: 6)
    until("first") { query.string == "needle" && area.visibleRect.minY <= 0 }
    precondition(host.performAccessiblePress(id("find")!))
    until("reselect query") {
      window.firstResponder === query && query.selectedRange() == NSRange(location: 0, length: 6)
    }
    key("G", 5)
    until("second") { area.visibleRect.minY > 0 }
    key("G", 5, [.command, .shift])
    until("previous") { area.visibleRect.minY <= 0 }
    key("g", 5)
    until("next") { area.visibleRect.minY > 0 }
    key("\u{1B}", 53, [])
    until("dismiss") { !scroll.isFindBarVisible && window.firstResponder === area }
    precondition(area.selectedRange() == last && text("note") == "x" + note)
    area.insertText("q", replacementRange: area.selectedRange())
    until("replace") { text("note") == "x" + note.dropLast(6) + "q" }
    key("z", 6)
    until("undo replacement") { text("note") == "x" + note }
    key("z", 6)
    until("undo typing") { text("note") == note }
    area.setMarkedText(
      "ni", selectedRange: NSRange(location: 2, length: 0), replacementRange: area.selectedRange())
    key("f", 3)
    precondition(area.hasMarkedText() && !scroll.isFindBarVisible)
    area.unmarkText()
    precondition(window.makeFirstResponder(host))
    key("f", 3)
    until("collection") { text("count") == "Searches 1" }

    let dialogs = MacDialogHost(background: false)
    dialogs.host = host
    host.dialogHostStorage = dialogs
    for (button, field, returning) in [
      ("ask", "dialog", false), ("route", "sheet", true), ("route", "sheet", false),
    ] {
      precondition(host.performAccessiblePress(id(button)!))
      until(field) {
        guard let node = id(field), let owner = host.views[node]?.window else { return false }
        return owner !== window && owner === macInputWindow(host) && macHearsKeys(host, owner)
          && !host.routeSheets.probePending
      }
      target = macInputWindow(host)!
      let draft = host.views[id(field)!] as! SceneTextAreaScroll
      let editor = draft.textArea
      precondition(target.makeFirstResponder(editor))
      key("F", 3)
      until("open in " + field) { draft.isFindBarVisible && target.firstResponder !== editor }
      let search = target.firstResponder as! NSTextView
      search.selectAll(nil)
      search.insertText("needle", replacementRange: search.selectedRange())
      search.setMarkedText(
        "ni", selectedRange: NSRange(location: 2, length: 0),
        replacementRange: NSRange(location: 6, length: 0))
      key("\u{1B}", 53, [])
      precondition(
        !search.hasMarkedText() && search.string == "needle" && draft.isFindBarVisible
          && target.firstResponder === search)
      key("\u{1B}", 53, [])
      until("dismiss in " + field) { !draft.isFindBarVisible && target.firstResponder === editor }
      precondition(macInputWindow(host) === target && text("count") == "Searches 1")
      if field == "dialog" {
        precondition(host.performAccessiblePress(id("close")!))
        until("dialog closed") { macInputWindow(host) === window && window.attachedSheet == nil }
      } else if returning {
        precondition(host.performAccessiblePress(id("return")!))
        until("find on return") { macInputWindow(host) === window && scroll.isFindBarVisible }
        target = window
        key("\u{1B}", 53, [])
        until("dismiss on return") { !scroll.isFindBarVisible }
      } else {
        key("f", 3)
        until("reopen") { draft.isFindBarVisible }
        host.views.removeValue(forKey: editor.nodeId)
        draft.removeFromSuperview()
        let (fresh, reused) = SceneTextAreaScroll.mount(editor.nodeId, in: host)
        precondition(reused && fresh === draft && !draft.textArea.usesFindBar)
        precondition(!draft.isFindBarVisible && draft.findBarView == nil)
      }
    }
  }
}
