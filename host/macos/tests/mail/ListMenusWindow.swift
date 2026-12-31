extension ExactMacAppDelegate {
  @MainActor func exerciseWindow() {
    applicationDidFinishLaunching(Notification(name: NSApplication.didFinishLaunchingNotification))
    guard let window, let host = sessionView, macCoreOffMain == expectsWorker else {
      fatalError("missing window or wrong engine")
    }
    func find(_ name: String) -> UInt32? { host.testIds.first { $0.value == name }?.key }
    func text(_ name: String) -> String { find(name).flatMap { host.snapshot?.text($0) } ?? "" }
    func fail(_ label: String) -> Never {
      let state = "selected \(text("selected")), log\(text("log"))"
      FileHandle.standardError.write(Data("\(label): \(state)\n".utf8))
      fatalError(label)
    }
    func check(_ ok: Bool, _ label: String) { if !ok { fail(label) } }
    func until(_ label: String, _ ready: () -> Bool) {
      let deadline = Date().addingTimeInterval(10)
      while !ready() {
        if Date() > deadline { fail(label) }
        RunLoop.main.run(until: Date().addingTimeInterval(0.01))
      }
    }
    func click(_ name: String, _ selected: String, _ flags: NSEvent.ModifierFlags = []) {
      let row = host.views[find(name)!] as! SceneControlView
      let point = row.convert(NSPoint(x: row.bounds.midX, y: row.bounds.midY), to: nil)
      for type in [NSEvent.EventType.leftMouseDown, .leftMouseUp] {
        let event = NSEvent.mouseEvent(
          with: type, location: point, modifierFlags: flags,
          timestamp: ProcessInfo.processInfo.systemUptime,
          windowNumber: row.window!.windowNumber, context: nil, eventNumber: 1, clickCount: 1,
          pressure: 0)!
        if type == .leftMouseDown { row.mouseDown(with: event) } else { row.mouseUp(with: event) }
      }
      until("select \(selected)") { text("selected") == selected }
    }
    func key(
      _ text: String, _ code: UInt16, _ flags: NSEvent.ModifierFlags = [], in owner: NSWindow
    )
      -> NSEvent
    {
      NSEvent.keyEvent(
        with: .keyDown, location: .zero, modifierFlags: flags,
        timestamp: ProcessInfo.processInfo.systemUptime, windowNumber: owner.windowNumber,
        context: nil, characters: text, charactersIgnoringModifiers: text, isARepeat: false,
        keyCode: code)!
    }
    var log = ""
    func expect(_ added: String, _ label: String) {
      log += added
      until(label) { text("log") == log }
    }
    // A press that has to do nothing gets the time that it would need.
    func quiet(_ label: String) {
      RunLoop.main.run(until: Date().addingTimeInterval(0.2))
      check(text("log") == log, label)
    }

    until("the rows") { find("A") != nil && find("X") != nil }
    func offered(_ key: String) -> [String] {
      let row = host.views[find(key)!]!
      let element = NSAccessibility.unignoredDescendant(of: row) as? NSAccessibilityProtocol
      return element?.accessibilityCustomActions()?.map(\.name) ?? []
    }
    let shared = ["File", "Copy Cards", "Cut Cards"]
    check(offered("B") == shared, "row B offers \(offered("B"))")
    window.becomeKey()
    let menus = host.menuHostStorage as! MacMenuHost
    let edit = NSApp.mainMenu!.items.compactMap(\.submenu).first {
      $0.item(withTitle: "File") != nil
    }!
    let archive = edit.item(withTitle: "File")!
    let remove = edit.item(withTitle: "Remove")!
    func open() { edit.delegate!.menuWillOpen!(edit) }
    func close() { edit.delegate!.menuDidClose!(edit) }
    // AppKit closes the menu before it sends the choice.
    func choose(_ item: NSMenuItem) {
      close()
      NSApp.sendAction(item.action!, to: item.target, from: item)
    }
    func shortcut() { _ = window.performKeyEquivalent(with: key("e", 14, .command, in: window)) }

    let copy = #selector(NSText.copy(_:))
    let cut = #selector(NSText.cut(_:))
    let copyItem = edit.items.first { $0.action == copy }!
    let cutItem = edit.items.first { $0.action == cut }!
    func checkEdit(_ canCopy: Bool, _ canCut: Bool, _ label: String) {
      // AppKit cannot resolve a nil target in an offscreen window.
      let target = macInputWindow(host)?.firstResponder
      copyItem.target = target
      cutItem.target = target
      edit.update()
      copyItem.target = nil
      cutItem.target = nil
      check(copyItem.isEnabled == canCopy && cutItem.isEnabled == canCut, label)
    }
    func editCommand(_ item: NSMenuItem) {
      check(
        macInputWindow(host)!.firstResponder!.tryToPerform(item.action!, with: item), item.title)
    }

    // Without a focused list, and then without a selection in it.
    check(!menus.validateMenuItem(archive) && !menus.validateMenuItem(remove), "no focused list")
    check(!host.performAccessiblePress(find("archive")!), "a press without a list")
    click("A", "A//")
    open()
    checkEdit(true, true, "Edit with a selection")
    check(host.performAccessiblePress(find("clear")!), "clear")
    until("no selection") { text("selected") == "//" }
    checkEdit(false, false, "selection cleared while Edit was open")
    check(menus.validateMenuItem(archive), "Archive keeps the opening selection")
    close()
    open()
    check(!archive.isEnabled && !remove.isEnabled, "enabled without a selection")
    choose(archive)
    shortcut()
    quiet("a command without a selection")

    // Standard Edit commands take the current keys even when Archive captured different ones.
    click("A", "A//")
    open()
    check(archive.isEnabled && !remove.isEnabled, "the menu of the focused list")
    checkEdit(true, true, "standard Edit commands")
    click("B", "B//")
    click("C", "B,C//", .command)
    close()
    editCommand(copyItem)
    expect(" copy B+C", "copy the selection")
    editCommand(cutItem)
    expect(" take B+C", "cut by menu")
    _ = window.performKeyEquivalent(with: key("x", 7, .command, in: window))
    expect(" take B+C", "cut the selection")
    _ = window.performKeyEquivalent(with: key("c", 8, .command, in: window))
    expect(" copy B+C", "copy by keyboard")
    let list = window.firstResponder
    let title = macFocusTargetView(host.views[find("title")!]!)
    check(window.makeFirstResponder(title) && window.firstResponder is NSTextView, "edit title")
    check(list?.responds(to: copy) == false && list?.responds(to: cut) == false, "editor owns keys")
    check(!menus.dispatchShortcut(MacKeyChord.parse("Meta+C")!), "editor keeps Copy")
    check(!menus.dispatchShortcut(MacKeyChord.parse("Meta+X")!), "editor keeps Cut")
    check(window.makeFirstResponder(list), "return to list")
    shortcut()
    expect(" archive B+C", "a shortcut after a closed menu")
    open()
    close()
    // A person's next event comes after a turn of the run loop.
    quiet("a closed menu")
    click("D", "D//")
    NSApp.sendAction(archive.action!, to: archive.target, from: archive)
    expect(" archive D", "an item pressed after a closed menu")

    // An open menu keeps its keys.
    open()
    click("A", "A//")
    choose(archive)
    expect(" archive D", "the choice of an open menu")

    // Two lists put a command into one menu and share its shortcut.
    click("Y", "A/Y/")
    check(offered("Y") == ["Remove"], "disabled Copy on row Y")
    checkEdit(false, false, "disabled Copy and no Cut on the second list")
    open()
    check(!archive.isEnabled && remove.isEnabled, "the menu of the second list")
    choose(remove)
    expect(" remove Y", "the second list's item")
    shortcut()
    expect(" remove Y", "the second list's shortcut")
    edit.update()
    check(!archive.isEnabled, "AppKit dimmed the first list’s command")
    click("B", "B/Y/")
    shortcut()
    expect(" archive B", "the first list's shortcut")

    // The menu bar can show a list's menu as a submenu.
    let more = NSApp.mainMenu!.items.compactMap { $0.submenu?.item(withTitle: "More") }[0].submenu!
    let sort = NSApp.mainMenu!.items.compactMap { $0.submenu?.item(withTitle: "Sort By") }.first
    check(sort?.submenu?.items.map(\.title) == ["Date"], "another component’s menu")
    let below = more.item(withTitle: "Remove")!
    more.delegate!.menuWillOpen!(more)
    check(!below.isEnabled, "a submenu without its list")
    more.delegate!.menuDidClose!(more)
    click("Y", "B/Y/")
    more.delegate!.menuWillOpen!(more)
    check(below.isEnabled, "the submenu of the focused list")
    click("X", "B/X/")
    more.delegate!.menuDidClose!(more)
    NSApp.sendAction(below.action!, to: below.target, from: below)
    expect(" remove Y", "the choice of an open submenu")
    checkEdit(true, false, "enabled Copy in a submenu")
    let note = more.item(withTitle: "Copy Note")!
    let index = more.index(of: note)
    more.removeItem(note)
    checkEdit(false, false, "detached submenu command")
    more.insertItem(note, at: index)
    click("Y", "B/Y/")
    checkEdit(false, false, "Copy disabled again")
    click("B", "B/Y/")

    // The letter of a closed popover belongs to the list.
    window.sendEvent(key("f", 3, in: window))
    expect(" f", "a letter")
    quiet("the letter of a closed popover")

    // A shortcut takes the keys that an earlier key selected.
    window.sendEvent(key("\u{F701}", 125, in: window))
    shortcut()
    expect(" ArrowDown archive C", "a shortcut behind a key")

    // A context click beside the rows takes the selection.
    func contextMenu(_ target: String = "cards") -> NSMenu {
      check(host.triggerContextMenu(for: find(target)!, at: .zero), "no context menu")
      until("the context menu") { menus.activeContextMenu != nil }
      return menus.activeContextMenu!
    }
    for name in ["Right", "Left"] {
      let file = contextMenu(name)
      check(file.items.first?.title == "File row", "menu of \(name)")
      file.performActionForItem(at: 0)
      until("file in \(name)") { text("saved-\(name)") == "\(name) saved A" }
    }
    var menu = contextMenu()
    check(
      menu.items.map(\.title) == ["Archive", "File", "Copy Cards", "Cut Cards", "Rename", "Flag"],
      "\(menu.items.map(\.title))")
    check(menu.items.allSatisfy(\.isEnabled), "a context menu with a selection")
    menu.performActionForItem(at: 5)
    expect(" archive C", "the context menu of the list")
    click("A", "A/Y/")
    click("B", "A,B/Y/", .command)
    click("C", "A,B,C/Y/", .command)
    menu = contextMenu("D")
    check(menu.items.first?.title == "Archive" && menu.item(withTitle: "Rename") != nil, "D alone")
    check(menu.item(withTitle: "Flag")?.isEnabled == true, "Flag D")
    check(offered("B") == shared, "D’s Rename cannot become an action on B")
    menus.menuDidClose(menu)
    check(text("selected") == "A,B,C/Y/", "dismissing preserves the selection")
    menu = contextMenu("B")
    check(menu.items.first?.title == "Archive 3 Items", "the opening count")
    check(menu.item(withTitle: "Rename") == nil, "no group rename")
    check(menu.item(withTitle: "Flag")?.isEnabled == false, "no group flag")
    check(offered("D") == shared, "D cannot inherit the selection’s title")
    menu.performActionForItem(at: 0)
    expect(" archive A+B+C", "the keys shown in the menu")
    menu = contextMenu("D")
    menu.performActionForItem(at: 0)
    expect(" archive D", "the unselected row")
    check(host.performAccessiblePress(find("clear")!), "clear")
    until("no selection") { text("selected") == "/Y/" }
    menu = contextMenu()
    check(!menu.items.contains(where: \.isEnabled), "a context menu without a selection")

    // A list in a sheet has the keys while the sheet is open.
    check(host.performAccessiblePress(find("open")!), "open")
    until("the sheet") { find("M").flatMap { host.views[$0]?.window } != nil }
    guard let sheet = macInputWindow(host) else { fail("no input window") }
    click("N", "/Y/N")
    _ = dispatchAppMenuKeyEquivalent(host, key("k", 40, .command, in: sheet))
    expect(" take N", "a list in a sheet")
    checkEdit(true, true, "Edit in a sheet")
    editCommand(copyItem)
    expect(" copy N", "copy in a sheet")
    editCommand(cutItem)
    expect(" take N", "cut in a sheet")
  }
}
