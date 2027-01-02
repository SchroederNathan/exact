extension ExactMacAppDelegate {
  @MainActor func exerciseWindow() {
    applicationDidFinishLaunching(Notification(name: NSApplication.didFinishLaunchingNotification))
    guard let window, let host = sessionView, macCoreOffMain == expectsWorker else {
      fatalError("wrong session")
    }
    func wait(_ line: String, _ ready: () -> Bool) {
      let limit = Date().addingTimeInterval(5)
      while !ready() {
        if Date() >= limit {
          let name = host.activeFocusedMacNodeId().map { host.snapshot!.name($0) }
          fatalError("\(line), focused \(name ?? "none")")
        }
        _ = RunLoop.main.run(mode: .default, before: Date().addingTimeInterval(0.02))
      }
    }
    func member(_ name: String) -> UInt32? {
      guard let scene = host.snapshot else { return nil }
      return scene.order.first {
        [.option, .treeitem, .menuitem, .tab].contains(scene.role($0)) && scene.name($0) == name
      }
    }
    wait("first window") { member("Town0") != nil }
    window.layoutIfNeeded()
    window.becomeKey()
    precondition(member("Zebra") == nil && member("Action499") == nil)
    let keys: [String: (String, UInt16)] = [
      "ArrowUp": ("\u{f700}", 126), "ArrowDown": ("\u{f701}", 125),
      "ArrowRight": ("\u{f703}", 124),
      "Home": ("\u{f729}", 115), "End": ("\u{f72b}", 119),
      "Enter": ("\r", 36), "Space": (" ", 49), "z": ("z", 6), "e": ("e", 14), "q": ("q", 12),
    ]
    var picked = "None"
    for step in windowKeys.split(separator: "\n") {
      let fields = step.split(separator: " ").map(String.init)
      let key = fields[0]
      let expected = fields[1]
      if key == "Focus" {
        precondition(host.focusMacNodeById(member(expected)!, notifyEngine: true))
      } else {
        for part in key == "ze" ? ["z", "e"] : [key] {
          let (chars, code) = keys[part]!
          window.sendEvent(
            NSEvent.keyEvent(
              with: .keyDown, location: .zero, modifierFlags: code > 110 ? .function : [],
              timestamp: ProcessInfo.processInfo.systemUptime, windowNumber: window.windowNumber,
              context: nil, characters: chars, charactersIgnoringModifiers: chars,
              isARepeat: false, keyCode: code)!)
        }
      }
      if fields.count == 3 { picked = fields[2] }
      wait(String(step)) {
        guard let id = host.activeFocusedMacNodeId(), id == member(expected),
          let text = host.testIds.first(where: { $0.value == "picked" })?.key
        else { return false }
        return host.snapshot?.text(text) == picked
      }
    }
  }
}
