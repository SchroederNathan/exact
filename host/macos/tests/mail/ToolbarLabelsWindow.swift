extension ExactMacAppDelegate {
  @MainActor func exerciseWindow() {
    applicationDidFinishLaunching(Notification(name: NSApplication.didFinishLaunchingNotification))
    guard let host = sessionView, let window else { fatalError("missing window") }
    func find(_ name: String) -> UInt32? { host.testIds.first { $0.value == name }?.key }
    func until(_ step: String, _ ready: () -> Bool) {
      let deadline = Date().addingTimeInterval(8)
      while !ready() {
        if Date() > deadline {
          fatalError("waiting for \(step), mode \(String(describing: window.toolbar?.displayMode))")
        }
        _ = RunLoop.main.run(mode: .default, before: Date().addingTimeInterval(0.05))
      }
    }
    func reported(_ mode: String) -> Bool {
      find("mode").flatMap { host.snapshot?.text($0) } == mode
    }
    func press(_ id: String) {
      guard host.performAccessiblePress(find(id)!) else { fatalError("refused \(id)") }
    }
    func drain() {
      var drained = false
      DispatchQueue.main.async { drained = true }
      until("mode notification") { drained && macEditsSettled(host) }
    }
    guard macCoreOffMain == expectsWorker else { fatalError("wrong engine") }
    until("reveal") { find("reveal") != nil }
    drain()
    guard reported("pending") else { fatalError("reported before any commands appeared") }
    press("reveal")
    until("commands") { window.toolbar?.items.count == 2 }
    let bar = window.toolbar!
    guard let command = (bar.delegate as? MacToolbarHost)?.items.first,
      let row: ExactSceneChromeItem = host.snapshot?.row(command.nodeId, .chromeitem),
      row.flags >> 26 & 3 == (expectsWorker ? 1 : 0)
    else { fatalError("missing initial display mode") }
    let restored = CommandLine.arguments.contains("--restored")
    guard bar.allowsUserCustomization, bar.displayMode == (restored ? .iconOnly : .iconAndLabel)
    else { fatalError("unexpected initial mode \(bar.displayMode.rawValue)") }
    until("initial report") { reported(restored ? "icons" : "both") }
    let other = NSWindow(
      contentRect: window.frame, styleMask: [.titled], backing: .buffered, defer: false)
    let owner = MacToolbarHost(identifier: "other", host: host)
    let separate = MacSavedToolbar(identifier: "exact.window.library", flags: 2 << 26)
    owner.toolbar = separate
    owner.sync(items: (bar.delegate as! MacToolbarHost).items, showBack: false)
    other.toolbar = separate
    defer { other.toolbar = nil }
    if restored {
      guard separate.displayMode == .labelOnly else { fatalError("lost library preference") }
      return
    }
    guard separate.displayMode == .iconOnly else { fatalError("ignored library default") }
    separate.displayMode = .labelOnly
    func status(_ value: String) -> Bool {
      find("status").flatMap { host.snapshot?.text($0) } == value
    }
    press("open")
    until("modal dialog") { macModalDialog(host) != nil }
    bar.displayMode = .iconOnly
    guard bar.displayMode == .iconOnly else { fatalError("mode unchanged under dialog") }
    drain()
    guard reported("both") else { fatalError("reported through the dialog") }
    press("done")
    until("icons after dismissal") { macModalDialog(host) == nil && reported("icons") }
    bar.displayMode = .iconAndLabel
    until("both again") { reported("both") }

    // Queue the notification before Toggle can publish its frame. Let the
    // worker take Toggle first while the displayed row is still active.
    drain()
    bar.displayMode = .iconOnly
    if macCoreOffMain {
      let scene = host.snapshot!
      let id = find("toggle")!
      let target = ExactSceneTarget(
        revision: scene.header.revision, node: id, generation: scene.node(id)!.generation)
      precondition(postAppPress(host.session!, target, scene))
    } else {
      press("toggle")
    }
    until("paused") { status("paused") }
    drain()
    guard reported("both") else { fatalError("reported while inert") }
    press("toggle")
    until("active") { status("active") }
    until("icons after reactivation") { reported("icons") }
    press("next")
    until("Back") { window.toolbar?.items.first?.itemIdentifier == MacToolbarHost.backId }
    let page = window.toolbar!
    guard page.displayMode == .iconOnly else { fatalError("lost choice") }
    page.displayMode = .labelOnly
    until("labels") { reported("labels") }
    page.displayMode = .iconOnly
    until("icons again") { reported("icons") }
    guard separate.displayMode == .labelOnly else { fatalError("shared preferences across ids") }
  }
}
