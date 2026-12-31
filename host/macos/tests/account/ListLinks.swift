import AppKit

// Start with an empty credential store. The only write is the lease marker.
@_cdecl("SecItemCopyMatching")
func emptyStore(_: UnsafeRawPointer, _: UnsafeMutableRawPointer?) -> OSStatus { errSecItemNotFound }

@_cdecl("SecItemAdd")
func addMarker(_: UnsafeRawPointer, _: UnsafeMutableRawPointer?) -> OSStatus { errSecSuccess }

@main
struct ListLinks {
  @MainActor static func main() {
    let app = NSApplication.shared
    let delegate = ExactMacAppDelegate()
    app.delegate = delegate
    let windows = MacAccountWindows()
    delegate.startIfNeeded { window, view in
      view.originStartupStorage = windows
      windows.add(view.sessionId, window, at: "/")
    }
    let registry = delegate.windowRegistryStorage as! MacWindowRegistry
    let root = FileManager.default.currentDirectoryPath
    var entries = AccountOriginEntries.linked(
      record: accountOriginRecord(), support: root, appId: "com.exact.listlinks",
      viewport: (402, 700, 13), measure: measurePlainTextMac)
    windows.adapt(&entries)
    let active = NSApplication.didBecomeActiveNotification
    windows.begin(
      AccountOriginHost(
        entries: entries, planPath: { root + "/origin.plan" }, isActive: { true },
        protectedData: active, becameActive: active))
    defer { windows.finish() }

    let deadline = Date().addingTimeInterval(30)
    while delegate.sessionView?.snapshot == nil {
      if let why = windows.host?.refusal { fatalError(why) }
      precondition(Date() < deadline, "account window did not mount")
      _ = RunLoop.main.run(mode: .default, before: deadline)
    }
    let host = delegate.sessionView!
    let window = host.window!
    window.layoutIfNeeded()
    func find(_ name: String) -> UInt32 {
      guard let id = host.testIds.first(where: { $0.value == name })?.key else {
        fatalError("missing \(name) in \(host.testIds)")
      }
      return id
    }
    func click(_ name: String, _ flags: NSEvent.ModifierFlags = []) {
      let control = host.views[find(name)] as! SceneControlView
      let p = control.convert(NSPoint(x: 12, y: control.bounds.midY), to: nil)
      precondition(control.acceptsPointerPress(at: p), "missed \(name)")
      for type in [NSEvent.EventType.leftMouseDown, .leftMouseUp] {
        let event = NSEvent.mouseEvent(
          with: type, location: p, modifierFlags: flags,
          timestamp: ProcessInfo.processInfo.systemUptime, windowNumber: window.windowNumber,
          context: nil, eventNumber: 1, clickCount: 1, pressure: 0)!
        if type == .leftMouseDown {
          control.mouseDown(with: event)
        } else {
          control.mouseUp(with: event)
        }
      }
    }
    func selection() -> String { host.snapshot!.text(find("selection")) }
    click("Archive")
    precondition(selection() == "Archive" && registry.liveCount == 1, "row click")
    for (name, url) in [("open-Inbox", "/notes/42"), ("new", "/notes/new")] {
      let count = registry.liveCount
      click(name)
      precondition(selection() == "Archive", "\(name) changed the selection")
      precondition(registry.liveCount == count + 1, "\(name) did not open a window")
      let opened = registry.findWindow(sessionId: UInt64(count + 1), targetId: nil)
      precondition(opened?.sessionView?.startURL == url, "wrong route for \(name)")
    }
    click("clear")
    precondition(selection() == "-", "button click")
    click("Archive")
    precondition(selection() == "Archive", "row click after clearing")
    click("Archive", .command)
    precondition(selection() == "-", "lost the row's Command modifier")
  }
}
