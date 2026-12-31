extension ExactMacAppDelegate {
  @MainActor func exerciseWindow() {
    let host = sessionView!
    func wait(_ name: String, _ ready: () -> Bool) {
      let deadline = Date().addingTimeInterval(12)
      while Date() < deadline {
        window?.layoutIfNeeded()
        if ready() { return }
        _ = RunLoop.main.run(mode: .default, before: deadline)
      }
      fatalError("Waiting for \(name)")
    }
    func node(_ name: String) -> UInt32 {
      func find() -> UInt32? { host.testIds.first { $0.value == name }?.key }
      wait(name) { find() != nil }
      return find()!
    }
    func press(_ name: String) {
      precondition(host.performAccessiblePress(node(name)), name)
    }
    for i in 0..<7 {
      press("add")
      _ = node("open-Book \(i)")
    }
    let id = node("list")
    let list = host.views[id] as! SceneScrollView
    precondition(scriptAppScroll(host, id, 80) && scriptAppScrollSettle(host, id))
    host.flushMacScrollReports()
    wait("scroll") { list.mainAxis().offset == 80 }
    press("open-Book 3")
    let detail = node("detail")
    let key = host.snapshot!.text(detail)
    precondition(!key.isEmpty && host.routeRoots.showBack, "missing pushed visit")
    var result: [String: Any]?
    host.runProbeScriptAsync("back") { result = $0 }
    wait("back") { result != nil }
    precondition((result?["missed"] as? [String]) == [], "Back refused")
    func checkLibrary() {
      precondition(!host.routeRoots.showBack && host.views[id] === list)
      precondition(list.mainAxis().offset == 80)
      precondition(host.snapshot!.text(node("selected")) == "Selected " + key)
    }
    checkLibrary()
    let menu = NSApp.windowsMenu!.items.first { $0.keyEquivalent == "[" }!
    precondition(!host.validateMenuItem(menu))
    press("open-Book 3")
    precondition(host.validateMenuItem(menu))
    precondition(NSApp.sendAction(menu.action!, to: host, from: menu))
    checkLibrary()
    press("open-Book 3")
    let shortcut = NSEvent.keyEvent(
      with: .keyDown, location: .zero, modifierFlags: .command, timestamp: 0,
      windowNumber: window!.windowNumber, context: nil, characters: "[",
      charactersIgnoringModifiers: "[", isARepeat: false, keyCode: 33)!
    press("review")
    wait("dialog") { macModalDialog(host) != nil }
    precondition(!host.validateMenuItem(menu) && !appMenuAllowsBack(host))
    precondition(!host.performKeyEquivalent(with: shortcut), "modal shortcut")
    host.collectionBack(menu)
    precondition(host.routeRoots.showBack)
    press("done")
    wait("dismissal") { macModalDialog(host) == nil }
    precondition(host.performKeyEquivalent(with: shortcut))
    checkLibrary()
    press("new")
    let registry = windowRegistryStorage as! MacWindowRegistry
    wait("second library") { registry.findWindow(sessionId: 2, targetId: nil)?.sessionView != nil }
    let peer = registry.findWindow(sessionId: 2, targetId: nil)!.sessionView!
    wait("shared book") { peer.testIds.values.contains("open-Book 1") }
    press("open-Book 3")
    let book = peer.testIds.first { $0.value == "open-Book 1" }!.key
    precondition(peer.performAccessiblePress(book))
    wait("both pushed") { peer.routeRoots.showBack && host.routeRoots.showBack }
    precondition(NSApp.sendAction(menu.action!, to: peer, from: menu))
    precondition(!peer.routeRoots.showBack && host.routeRoots.showBack, "wrong window")
    window!.becomeKey()
    press("toggle")
    _ = node("release")
    precondition(menu.keyEquivalent.isEmpty, "Back kept the authored shortcut")
    precondition(host.performKeyEquivalent(with: shortcut))
    precondition(host.routeRoots.showBack && menu.keyEquivalent == "[", "shortcut not returned")
    precondition(host.performKeyEquivalent(with: shortcut))
    checkLibrary()
    precondition(!host.performKeyEquivalent(with: shortcut), "root consumed Back")
  }
}
