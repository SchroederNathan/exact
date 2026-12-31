extension ExactMacAppDelegate {
  @MainActor func exerciseWindow() {
    applicationDidFinishLaunching(Notification(name: NSApplication.didFinishLaunchingNotification))
    guard let window, let host = sessionView else { fatalError("Missing mail window") }
    func find(_ name: String) -> UInt32? { host.testIds.first { $0.value == name }?.key }
    func text(_ name: String) -> String { find(name).flatMap { host.snapshot?.text($0) } ?? "" }
    func waitFor(_ name: String, _ value: String) {
      let deadline = Date().addingTimeInterval(15)
      while text(name) != value {
        if Date() > deadline { fatalError("Expected \(value), got \(text(name))") }
        RunLoop.main.run(mode: .default, before: deadline)
      }
      window.layoutIfNeeded()
    }
    waitFor("count", "200 loaded")
    window.becomeKey()
    func click(_ id: Int, _ flags: NSEvent.ModifierFlags, _ count: Int, clicks: Int = 1) {
      let row = host.views[find("thread-\(id)")!] as! SceneControlView
      let point = row.convert(NSPoint(x: row.bounds.midX, y: row.bounds.midY), to: nil)
      for type in [NSEvent.EventType.leftMouseDown, .leftMouseUp] {
        let event = NSEvent.mouseEvent(
          with: type, location: point, modifierFlags: flags,
          timestamp: ProcessInfo.processInfo.systemUptime,
          windowNumber: window.windowNumber, context: nil, eventNumber: 1, clickCount: clicks,
          pressure: 0)!
        if type == .leftMouseDown { row.mouseDown(with: event) } else { row.mouseUp(with: event) }
      }
      waitFor("checked", "\(count) selected")
    }
    click(4, [], 1)
    click(1, .shift, 4)
    click(2, .command, 3)
    for i in 0...5 {
      let row = host.views[find("thread-\(i)")!] as! SceneControlView
      precondition(row.isAccessibilitySelected() == [1, 3, 4].contains(i))
    }
    // The list has the focus now, and the app still gets the keys that a table has no use for.
    guard window.firstResponder is FlippedDocumentView else {
      fatalError("the focus is on \(String(describing: window.firstResponder))")
    }
    let menus = host.menuHostStorage as! MacMenuHost
    func open(_ id: Int) -> NSMenu {
      precondition(host.triggerContextMenu(for: find("thread-\(id)")!, at: .zero))
      let deadline = Date().addingTimeInterval(10)
      while menus.activeContextMenu == nil {
        if Date() > deadline { fatalError("No menu for thread \(id)") }
        RunLoop.main.run(mode: .default, before: deadline)
      }
      let menu = menus.activeContextMenu!
      precondition(menu.items.map(\.title) == ["Archive"])
      return menu
    }
    open(5).performActionForItem(at: 0)
    waitFor("count", "199 loaded")
    precondition(find("thread-5") == nil && text("checked") == "3 selected")
    let inside = open(3)
    click(0, [], 1)
    inside.performActionForItem(at: 0)
    waitFor("count", "196 loaded")
    for i in 0...5 {
      precondition((find("thread-\(i)") == nil) == [1, 3, 4, 5].contains(i))
    }
    click(2, .command, 2)
    let edit = NSApp.mainMenu!.items.compactMap(\.submenu).first {
      $0.item(withTitle: "Archive") != nil
    }!
    let archive = edit.item(withTitle: "Archive")!
    precondition(menus.validateMenuItem(archive))
    edit.delegate?.menuWillOpen?(edit)
    click(6, [], 1)
    edit.performActionForItem(at: edit.index(of: archive))
    waitFor("count", "194 loaded")
    precondition(find("thread-0") == nil && find("thread-2") == nil && find("thread-6") != nil)
    window.sendEvent(
      NSEvent.keyEvent(
        with: .keyDown, location: .zero, modifierFlags: [],
        timestamp: ProcessInfo.processInfo.systemUptime,
        windowNumber: window.windowNumber, context: nil, characters: "e",
        charactersIgnoringModifiers: "e",
        isARepeat: false, keyCode: 14)!)
    waitFor("count", "193 loaded")
    precondition(find("thread-6") == nil)
    click(7, [], 1)
    click(9, .shift, 3)
    click(8, [], 3)
    click(8, [], 0, clicks: 2)
    waitFor("count", "190 loaded")
    for id in 7...9 { precondition(find("thread-\(id)") == nil) }
    click(10, [], 1)
    click(11, .shift, 2)
    window.firstResponder?.keyDown(
      with: NSEvent.keyEvent(
        with: .keyDown, location: .zero, modifierFlags: [],
        timestamp: ProcessInfo.processInfo.systemUptime,
        windowNumber: window.windowNumber, context: nil, characters: "\r",
        charactersIgnoringModifiers: "\r", isARepeat: false, keyCode: 36)!)
    waitFor("count", "188 loaded")
    let row = host.views[find("thread-12")!] as! SceneControlView
    precondition(row.accessibilityPerformPress())
    waitFor("count", "187 loaded")
  }
}
