import AppKit

extension NSWindow {
  var reservesWindowButtons: Bool { false }
  var hasHiddenWindowButtons: Bool { false }
  func keepTop(of frame: NSRect) { setFrameTopLeftPoint(NSPoint(x: frame.minX, y: frame.maxY)) }
}

@MainActor final class MacToolbarHost: NSObject, NSToolbarDelegate {
  weak var host: SessionView?
  let toolbar = NSToolbar(identifier: "Account")
  let items: [NSToolbarItem.Identifier] = []

  static func of(_ host: SessionView) -> MacToolbarHost {
    let owner = MacToolbarHost()
    owner.host = host
    host.toolbarHostStorage = owner
    owner.toolbar.delegate = owner
    return owner
  }

  func toolbarAllowedItemIdentifiers(_ toolbar: NSToolbar) -> [NSToolbarItem.Identifier] {
    macSidebarItems(self) ?? []
  }

  func toolbarDefaultItemIdentifiers(_ toolbar: NSToolbar) -> [NSToolbarItem.Identifier] {
    macSidebarItems(self) ?? []
  }

  func toolbar(
    _ toolbar: NSToolbar, itemForItemIdentifier id: NSToolbarItem.Identifier,
    willBeInsertedIntoToolbar flag: Bool
  ) -> NSToolbarItem? { macSidebarDivider(self, id) }
}

// Supply the split that the first scene would ask the page to track.
@MainActor func restoreMacValues(_ host: SessionView, _: UnsafeMutableRawPointer) {
  guard let page = host.superview as? MacSidebarPage else { exit(3) }
  let split = NSSplitView(frame: page.bounds)
  split.isVertical = true
  split.addArrangedSubview(NSView())
  split.addArrangedSubview(NSView())
  page.addSubview(split, positioned: .below, relativeTo: host)
  page.track(split)
  let window = host.window!
  precondition(pageBesideSidebar(window) === host && keepsMacTitleBar(window, false))
  let items = window.toolbar!.items
  precondition(items.map(\.itemIdentifier) == [.toggleSidebar, .sidebarTrackingSeparator])
  precondition((items[1] as? NSTrackingSeparatorToolbarItem)?.splitView === split)
}

func exact_account_view_refresh_wall_clock(_ raw: UnsafeMutableRawPointer, _ changed: Bool) -> Int32
{
  precondition(changed)
  precondition(Int(bitPattern: raw) == 2)
  return 1
}

extension SessionView {
  func sessionError() -> String { "clock refused" }
}

// Drive the real window swap with two different engine handles. Keep the old view alive
// through the second mount so relying on deinit to retire its editor fails this check.
@main @MainActor
final class ExactMacAppDelegate: NSObject, NSApplicationDelegate {
  private var sessionView: SessionView?
  func replacePrimarySession(_ view: SessionView) { sessionView = view }

  static func main() {
    let app = NSApplication.shared
    let delegate = ExactMacAppDelegate()
    app.delegate = delegate
    let frame = NSRect(x: 0, y: 0, width: 820, height: 640)
    let window = ExactWindow(
      contentRect: frame, styleMask: .titled, backing: .buffered, defer: true)
    let initial = SessionView(planData: Data(), startURL: "/", frame: frame)
    placeMacPage(window, initial)
    window.sessionView = initial
    MacAccountStartup.begin(in: initial)
    if CommandLine.arguments.contains("unsigned") {
      precondition(initial.refusal == macAccountSigningRemedy && initial.mount == 0)
      let label = initial.originStartupStorage as? NSTextField
      precondition(label?.stringValue == macAccountSigningRemedy)
      return
    }
    guard let host = initial.originStartupStorage as? AccountOriginHost else {
      fatalError("no account host")
    }
    let first = window.sessionView!
    precondition(initial.retired && first.mount == 1 && first.window === window)
    installAppClock(first, first.session!)
    NotificationCenter.default.post(name: .NSSystemTimeZoneDidChange, object: nil)
    host.onMount(UnsafeMutableRawPointer(bitPattern: 2))
    let second = window.sessionView!
    guard first.retired else { exit(2) }
    precondition(second !== first && second.mount == 2)
    precondition(pageBesideSidebar(window) === second && delegate.sessionView === second)
    precondition(second.originStartupStorage === host && window.initialFirstResponder === second)
    host.onUpdate()
    precondition(second.updates == 1 && first.updates == 0)
    installAppClock(second, second.session!)
    let center = NotificationCenter.default
    for (source, name) in [
      (center, Notification.Name.NSSystemClockDidChange),
      (center, .NSCalendarDayChanged), (center, .NSSystemTimeZoneDidChange),
      (center, NSLocale.currentLocaleDidChangeNotification),
      (NSWorkspace.shared.notificationCenter, NSWorkspace.didWakeNotification),
    ] {
      let before = second.updates
      source.post(name: name, object: nil)
      var drained = false
      DispatchQueue.main.async { drained = true }
      while !drained { RunLoop.main.run(mode: .default, before: .distantFuture) }
      guard second.updates == before + 1 else {
        print("\(name.rawValue) delivered \(second.updates - before) updates")
        exit(3)
      }
    }
    var results: [Int32] = []
    let authorize = {
      host.onAuthorize("https://example.org", "app:/oauth") { status, _ in
        results.append(status)
      }
    }
    authorize()
    precondition(second.asked && !first.asked && results == [0])
    second.teardownForTermination()
    authorize()
    precondition(results == [0, 1])
  }
}
