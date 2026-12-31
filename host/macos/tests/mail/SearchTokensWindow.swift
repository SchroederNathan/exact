extension ExactMacAppDelegate {
  @MainActor func exerciseWindow() {
    applicationDidFinishLaunching(Notification(name: NSApplication.didFinishLaunchingNotification))
    guard let window, let host = sessionView, macCoreOffMain == expectsWorker else { fatalError() }
    func find(_ name: String) -> UInt32? { host.testIds.first { $0.value == name }?.key }
    func log() -> String { find("log").flatMap { host.snapshot?.text($0) } ?? "" }
    func until(_ label: String, _ ready: () -> Bool) {
      let deadline = Date().addingTimeInterval(8)
      while !ready() {
        if Date() > deadline { fatalError("\(label): \(log())") }
        RunLoop.main.run(mode: .default, before: Date().addingTimeInterval(0.05))
      }
    }
    until("search") { find("toolbar") != nil && find("inline") != nil }
    if !window.isKeyWindow { window.becomeKey() }
    var failures = [String]()
    func check(_ holds: Bool, _ label: String) {
      if !holds { failures.append(label) }
    }
    func field(_ name: String) -> MacTokenSearch {
      let id = find(name)!
      return (host.views[id] ?? appSearchField(host, id)) as! MacTokenSearch
    }
    func press(_ name: String) {
      let before = host.snapshot!.header.revision
      precondition(host.performAccessiblePress(find(name)!))
      until(name) { host.snapshot!.header.revision != before && macEditsSettled(host) }
    }
    func buttons(_ field: NSSearchField) -> [NSButtonCell] {
      field.cell?.accessibilityChildren()?.compactMap { $0 as? NSButtonCell } ?? []
    }
    let scene = host.snapshot!
    let old = ["inline", "toolbar"].map { name in
      let before = field(name)
      return (name, before, scene.node(scene.tokenOwner(before.nodeId)!)!)
    }
    press("mount")
    for (name, before, _) in old {
      check(find(name) == nil && before.host == nil, "retired \(name)")
    }
    press("mount")
    for (name, before, owner) in old {
      let after = field(name)
      let current = scene.node(scene.tokenOwner(after.nodeId)!)!
      check(current.node != owner.node || current.generation != owner.generation, "owner \(name)")
      check(after !== before && buttons(after).count == 3, "new \(name)")
    }
    let inline = field("inline")
    let toolbar = field("toolbar")
    for field in [inline, toolbar] {
      let id = field.nodeId
      let owner = scene.tokenOwner(id)!
      check(macTokenFields(scene, [owner]) == [id], "token owner")
      let node = scene.node(id)!
      let hints = snapshotFieldHints(scene, id)
      let plain = MacHeaderSearch(host, node)
      check(!matchesMacSearch(plain, scene, id), "retained plain toolbar")
      let text = SceneTextField(nodeId: id)
      check(
        !matchesMacFieldView(text, node, scene, multiline: false, hints: hints),
        "retained plain line")
      var replacement = node
      replacement.generation += 1
      check(
        !matchesMacFieldView(field, replacement, scene, multiline: false, hints: hints),
        "generation")
    }
    let ink = inline.attributedStringValue.attribute(.foregroundColor, at: 0, effectiveRange: nil)
    check(ink as? NSColor == packedNSColor(0xd520_52ff), "inactive decoration")
    inline.layoutSubtreeIfNeeded()
    let strip = inline.subviews.compactMap { $0 as? NSScrollView }.first!
    let room = (inline.cell as! NSSearchFieldCell).searchTextRect(forBounds: inline.bounds)
    check(strip.frame.minX >= room.maxX, "RTL strip \(strip.frame) editor \(room)")
    check(
      strip.hasHorizontalScroller && strip.documentView!.frame.width > strip.bounds.width,
      "overflow")
    let row = strip.documentView!
    let leading = row.subviews.first!
    let trailing = row.subviews.last!
    check(
      leading.frame.minX > trailing.frame.minX
        && strip.documentVisibleRect.intersects(leading.frame), "leading token")
    trailing.scrollToVisible(trailing.bounds)
    check(strip.documentVisibleRect.intersects(trailing.frame), "last token")
    let stale = buttons(inline).last!
    press("toggle")
    _ = stale.accessibilityPerformPress()
    for field in [inline, toolbar] {
      check(buttons(field).isEmpty, "hidden tokens \(field.nodeId)")
    }
    check(
      scene.choices(for: inline.nodeId, draft: "", includingDisabled: true).map(\.value)
        == ["text"],
      "hidden select offered filters")
    press("toggle")
    for field in [inline, toolbar] {
      check(buttons(field).count == 3, "restored tokens")
    }
    var expected = ""
    for name in ["toolbar", "inline"] {
      let id = find(name)!
      guard host.focusMacNodeById(id, notifyEngine: true),
        let field = (host.views[id] ?? appSearchField(host, id)) as? NSSearchField,
        let editor = field.currentEditor() as? NSTextView
      else { fatalError("focus \(name)") }
      func expect(_ event: String, _ count: Int) {
        expected += event + ";"
        until("\(name) \(expected) \(buttons(field).count)") {
          log() == expected && buttons(field).count == count
        }
        precondition(field.currentEditor() === editor && window.firstResponder === editor)
      }
      let toolbar = name == "toolbar"
      let labels =
        toolbar ? ["Remove Study", "Remove Study", "Remove Tag"] : ["Remove Study", "Remove Tag"]
      let decks = toolbar ? "deck-1,deck-2" : "deck-2"
      let query = toolbar ? "海辺" : "海辺仮名"
      precondition(buttons(field).map { $0.accessibilityLabel() } == labels)
      func scopes() -> NSSegmentedControl? {
        window.toolbar?.items.compactMap { $0.view as? NSSegmentedControl }.first
      }
      func choose(_ index: Int, _ value: String) {
        let selector = scopes()!
        let selection = editor.selectedRange()
        selector.selectedSegment = index
        precondition(selector.sendAction(selector.action, to: selector.target))
        until("scope \(value)") {
          scene.text(find("scope")!) == value && scopes()?.selectedSegment == index
        }
        precondition(field.currentEditor() === editor && editor.selectedRange() == selection)
      }
      if toolbar {
        precondition(scopes()?.accessibilityLabel() == "Search in")
        precondition(scopes()?.label(forSegment: 1) == "All Decks")
        editor.setSelectedRange(NSRange(location: 1, length: 0))
        choose(1, "all")
        precondition(
          editor.string == query && buttons(field).map { $0.accessibilityLabel() } == labels)
      }
      editor.setSelectedRange(NSRange(location: 0, length: 0))
      editor.doCommand(by: #selector(NSResponder.deleteBackward(_:)))
      expect(decks, labels.count - 1)
      if toolbar {
        editor.undoManager!.removeAllActions()
        let list = MacSuggestions.attached(to: field)!
        list.refresh()
        precondition(list.rows.map(\.value) == ["tag"], "missing filter suggestion")
        editor.doCommand(by: #selector(NSResponder.moveDown(_:)))
        editor.doCommand(by: #selector(NSResponder.insertNewline(_:)))
        expect(decks + ",tag", labels.count)
        list.refresh()
        precondition(list.rows.isEmpty && editor.string == query)
        editor.undoManager!.undo()
        expect(decks, labels.count - 1)
        list.refresh()
        precondition(list.rows.map(\.value) == ["tag"])
        precondition(scene.text(find("scope")!) == "all" && scopes()?.selectedSegment == 1)
        let panel = list.window!
        panel.contentView!.layoutSubtreeIfNeeded()
        let rect = list.rect(ofRow: 0)
        let point = list.convert(NSPoint(x: rect.midX, y: rect.midY), to: nil)
        let click = NSEvent.mouseEvent(
          with: .leftMouseDown, location: point, modifierFlags: [], timestamp: 0,
          windowNumber: panel.windowNumber, context: nil, eventNumber: 1, clickCount: 1, pressure: 1
        )!
        panel.contentView!.hitTest(point)!.mouseDown(with: click)
      } else {
        let list = MacSuggestions.attached(to: field)!
        list.refresh()
        check(list.rows.map(\.value) == ["locked", "tag", "decline", "text"], "mixed list")
        check(list.rows.first?.disabled == true && list.rows.last?.token == nil, "row kinds")
        editor.doCommand(by: #selector(NSResponder.moveDown(_:)))
        editor.doCommand(by: #selector(NSResponder.insertNewline(_:)))
      }
      expect(decks + ",tag", labels.count)
      precondition(editor.string == query)
      editor.setMarkedText(
        "かな", selectedRange: NSRange(location: 2, length: 0),
        replacementRange: NSRange(location: 2, length: query.utf16.count - 2))
      let mark = editor.markedRange()
      precondition(mark.length == 2)
      expect("海辺かな", labels.count)
      if toolbar {
        choose(0, "deck")
        precondition(editor.markedRange() == mark && buttons(field).count == labels.count)
      }
      _ = buttons(field)[toolbar ? 0 : 1].accessibilityPerformPress()
      expect(toolbar ? "deck-2,tag" : "deck-2", labels.count - 1)
      field.layoutSubtreeIfNeeded()
      precondition(editor.markedRange() == mark)
      editor.insertText("仮名", replacementRange: mark)
      expect("海辺仮名", labels.count - 1)
      precondition(editor.string == "海辺仮名")
    }
    check(inline.activeEditor?.typingAttributes[.kern] as? CGFloat == 2, "letter spacing")
    saveMacFieldEdit(inline)
    check(inline.interruptedSelection != nil, "interrupted edit")
    let editor = inline.activeEditor!
    let undo = editor.undoManager!
    let delete = #selector(NSResponder.deleteBackward(_:))
    press("reset")
    let first = buttons(inline)[0].controlView as! NSButton
    first.tag = buttons(inline).count
    _ = first.cell!.accessibilityPerformPress()
    first.tag = 0
    check(log().isEmpty, "invalid index")
    undo.removeAllActions()
    editor.setSelectedRange(NSRange(location: 0, length: 0))
    _ = buttons(inline).last!.accessibilityPerformPress()
    until("declined") { !log().isEmpty && macEditsSettled(host) }
    check(!undo.canUndo && buttons(inline).count == 3, "declined undo")
    let suggestions = MacSuggestions.attached(to: inline)!
    suggestions.refresh()
    check(suggestions.handle(#selector(NSResponder.moveDown(_:))), "highlight decline")
    check(suggestions.handle(#selector(NSResponder.insertNewline(_:))), "post decline")
    until("declined suggestion") { log().contains("decline") && macEditsSettled(host) }
    suggestions.refresh()
    check(suggestions.window == nil && !undo.canUndo, "declined suggestion reopened")
    editor.isEditable = false
    check(!inline.control(inline, textView: editor, doCommandBy: delete), "read-only delete")
    editor.isEditable = true
    let visit = scene.node(inline.nodeId)!
    host.fieldFocus = (visit.node, visit.generation, true)
    check(inline.host === host && host.fieldFocus == nil, "pending blur")
    until("read only") { macEditsSettled(host) }
    press("reset")
    suggestions.refresh()
    check(suggestions.rows.isEmpty, "declined suggestion reopened after reset")
    _ = buttons(inline).last!.accessibilityPerformPress()
    until("removed") { buttons(inline).count == 2 && macEditsSettled(host) }
    suggestions.refresh()
    check(suggestions.rows.contains { $0.value == "tag" }, "removed filter not offered")
    undo.undo()
    until("restored") { buttons(inline).count == 3 && macEditsSettled(host) }
    undo.removeAllActions()
    let before = log()
    editor.setSelectedRange(NSRange(location: 0, length: 0))
    editor.doCommand(by: delete)
    editor.doCommand(by: delete)
    until("rapid") { log() != before && macEditsSettled(host) }
    check(log() == before + "deck-1,deck-2;deck-1;", "rapid \(log())")
    undo.undo()
    until("undo both") { macEditsSettled(host) }
    check(buttons(inline).count == 3 && editor.string == "海辺仮名", "undo both \(log())")
    check(!undo.canUndo && undo.canRedo, "undo direction")
    let drop = host.dragDropHostStorage as! MacDragDropHost
    let point = inline.convert(NSPoint(x: room.midX, y: room.midY), to: nil)
    check(drop.insert(in: host, location: { point }, read: { "a" }), "text drop")
    if !failures.isEmpty { fatalError("search checks \(failures)") }
    window.orderOut(nil)
  }
}
