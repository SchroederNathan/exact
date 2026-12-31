extension ChromeBarItemsMain {
  static func checkCustomization(_ host: SessionView, _ scene: Snapshot) {
    let page = RecordingPage()
    let bar = page.bar
    let nav = BarNavigation(rootViewController: page)
    let window = UIWindow(frame: CGRect(x: 0, y: 0, width: 834, height: 900))
    window.rootViewController = nav
    window.isHidden = false
    defer { window.rootViewController = nil }
    let header = ExactSceneChrome(node: 20, bar: 0, mode: 0, title_mode: 0, scroll: 0, header: 21)
    scene.kids[21] = [22, 23, 24]
    func project(
      _ scope: String, key: String = "筆:2", locked: Bool = false, pinned: String = "Done"
    ) {
      for (index, title) in ["Share", locked ? "Read" : "Edit", pinned].enumerated() {
        let id = UInt32(index + 22)
        let flags: UInt32 = index == 2 ? 1 << 23 : 1 << 29
        scene.chromeItems[id] = ExactSceneChromeItem(
          node: id, route: 20, header: 21, ordinal: UInt32(index),
          flags: flags | (locked && index == 1 ? 3 : 1))
        let name = index == 0 ? "share" : key
        let ids = index == 2 ? "" : "\(scope.utf8.count):\(scope)\(name.utf8.count):\(name)"
        scene.store.texts[(UInt64(SceneTable.chromeitem.rawValue) << 32) | UInt64(id)] =
          "\(title.utf8.count):\(title)0:0:\(ids)"
      }
      host.applyChromeBarItems(page, routeNode: 20, chrome: header, in: scene)
      nav.view.layoutIfNeeded()
    }

    project("editor")
    guard UIDevice.current.userInterfaceIdiom == .pad else {
      check(
        bar.customizationIdentifier == nil && bar.centerItemGroups.isEmpty
          && bar.trailingButtons?.compactMap(\.title) == ["Edit", "Share"],
        "lost ordinary phone actions")
      print("phone")
      return
    }
    let groups = bar.centerItemGroups
    let writes = bar.centerWrites
    let share = host.projectedBarItems[22]!
    check(
      bar.style == .editor && bar.customizationIdentifier == "editor" && groups.count == 2,
      "missing editor")
    check(
      host.currentBarItem(22, in: window, openingMenu: true)?.1 === share,
      "lost center menu")
    if #available(iOS 17, *) {
      check(
        host.sharingBarItem(22, in: window)?.1 === share && host.showsActionItem(22, in: window),
        "missing visible center anchor")
    } else {
      check(host.sharingBarItem(22, in: window) == nil, "unverified button anchored a popover")
    }
    project("editor", locked: true)
    check(
      bar.centerWrites == writes && bar.centerItemGroups == groups
        && groups[1].barButtonItems.first?.title == "Read"
        && groups[1].barButtonItems.first?.isEnabled == false, "lost group on permission change")
    project("editor", locked: true, pinned: "Close")
    check(bar.centerWrites == writes, "rewrote the center for a pinned action")
    groups[0].isHidden = true
    check(
      host.sharingBarItem(22, in: window) == nil && !host.showsActionItem(22, in: window),
      "hidden group still anchors an action")
    groups[0].isHidden = false
    project("editor", key: "other")
    check(
      bar.centerItemGroups[0] === groups[0] && bar.centerItemGroups[1] !== groups[1],
      "stale group key")
    bar.style = .navigator
    bar.customizationIdentifier = "another"
    project("editor", key: "other", pinned: "Close")
    check(
      bar.style == .editor && bar.customizationIdentifier == "editor"
        && bar.centerItemGroups[0] !== groups[0], "cached items kept a different scope")
    // A removed button stays in centerItemGroups without a presentation frame.
    let printItem = ProjectedBarButton()
    printItem.owner = page
    printItem.title = "Print"
    bar.centerItemGroups.append(
      printItem.creatingOptionalGroup(
        customizationIdentifier: "print", isInDefaultCustomization: false))
    nav.view.layoutIfNeeded()
    check(bar.anchor(for: printItem) == nil, "absent button still anchors an action")
    var browser = header
    browser.title_mode = 4
    scene.chromeItems[22]?.flags = 1 | 3 << 23
    scene.chromeItems[23]?.flags = 1
    host.applyChromeBarItems(page, routeNode: 20, chrome: browser, in: scene)
    check(
      bar.style == .browser && bar.customizationIdentifier == nil
        && bar.centerItemGroups.flatMap(\.barButtonItems).map(\.title) == ["Share"],
      "browser inherited a customized center")
    project("editor")
    check(bar.style == .editor && bar.centerItemGroups.count == 2, "retained a fixed center")
    host.applyChromeBarItems(page, routeNode: 20, chrome: nil, in: scene)
    check(
      bar.centerItemGroups.isEmpty && bar.style == .navigator && bar.customizationIdentifier == nil,
      "withdrawn editor stayed active")
    print("pad")
  }
}
