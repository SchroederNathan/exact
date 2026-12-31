private let macCollectionBackEnabled =
  !(Bundle.main.object(forInfoDictionaryKey: "ExactMenuRemove") as? String ?? "")
  .split(whereSeparator: \.isWhitespace).contains("back")

@MainActor func appMenuAllowsBack(_ host: SessionView) -> Bool {
  macCollectionBackEnabled && !host.retired && host.routeRoots.backAllowed
    && host.routeRoots.showBack && !host.routeSheets.transitioning && macModalDialog(host) == nil
}

@MainActor func macCollectionBackItem() -> NSMenuItem? {
  NSApp.windowsMenu?.items.first { $0.action == #selector(SessionView.collectionBack(_:)) }
}

@MainActor func addMacCollectionBack(to menu: NSMenu) {
  guard macCollectionBackEnabled else { return }
  menu.addItem(
    withTitle: macMenuTitle("Back"), action: #selector(SessionView.collectionBack(_:)),
    keyEquivalent: "[")
}

extension SessionView {
  @objc func collectionBack(_ sender: NSMenuItem) {
    if appMenuAllowsBack(self) { _ = performNavigationBack() }
  }
}
