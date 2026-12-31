extension ChromeBarItemsMain {
  static func checkBottomTitle(_ session: SessionView, _ snap: Snapshot, _ page: UIViewController) {
    let table = UInt64(SceneTable.chromeitem.rawValue) << 32
    snap.kids[40] = [42, 41]
    snap.chromeItems[41] = ExactSceneChromeItem(
      node: 41, route: 20, header: 40, ordinal: 1, flags: 1 << 6)
    snap.store.texts[table | 41] = "0:5:trash6:Delete"
    let count = session.pressed.count
    let menu = UIBarButtonItem(
      image: UIImage(systemName: "archivebox"),
      primaryAction: UIAction { _ in }, menu: UIMenu(children: []))
    showBottomAction(menu, title: "Archive")
    check(menu.customView == nil, "a menu lost its native button")
    var saved: UIButton?
    for (verb, enabled) in [("Archive", true), ("Unarchive", false)] {
      snap.chromeItems[42] = ExactSceneChromeItem(
        node: 42, route: 20, header: 40, ordinal: 0, flags: (1 << 6) | (enabled ? 0 : 2))
      snap.colours[42] = ExactSceneTextColour(light: 0xff00_00ff, dark: 0x0000_ffff)
      snap.faces[42] = ButtonFaceOverride(style: borderedProminentStyle)
      let name = verb + " card"
      snap.store.texts[table | 42] =
        "\(verb.utf8.count):\(verb)10:archivebox\(name.utf8.count):\(name)"
      session.applyNavigationChrome(changed: true, coverage: [40])
      guard let item = page.toolbarItems?.first, let button = item.customView as? UIButton else {
        check(false, "missing bottom action with a visible verb")
        return
      }
      guard let entry = item.menuRepresentation as? UIAction else {
        check(false, "the bottom action lost its overflow entry")
        return
      }
      check(
        entry.title == name && entry.image != nil
          && entry.attributes.contains(.disabled) != enabled,
        "stale bottom action in overflow")
      let light = UITraitCollection(userInterfaceStyle: .light)
      check(button.tintColor.resolvedColor(with: light) == UIColor.red, "missing bottom tint")
      if #available(iOS 26, *) {
        check(
          button.configuration?.cornerStyle == UIButton.Configuration.prominentGlass().cornerStyle,
          "missing bottom prominence")
      }
      snap.colours[42] = ExactSceneTextColour(light: 0x0000_ffff, dark: 0xff00_00ff)
      snap.faces[42] = nil
      session.applyNavigationChrome(changed: false, coverage: [], touched: [42])
      check(
        button.tintColor.resolvedColor(with: light) == UIColor.blue,
        "stale bottom tint")
      check(
        button.configuration?.cornerStyle == UIButton.Configuration.plain().cornerStyle,
        "stale bottom prominence")
      button.sizeToFit()
      button.layoutIfNeeded()
      check(
        button.titleLabel?.text == verb && button.imageView?.image != nil
          && button.titleLabel?.bounds.width ?? 0 > 0 && button.imageView?.bounds.width ?? 0 > 0,
        "bottom action lost its verb or symbol")
      check(
        button.isAccessibilityElement && button.accessibilityLabel == name
          && item.title == name && item.image != nil && item.isEnabled == enabled
          && button.isEnabled == enabled, "bottom action disagrees with overflow")
      check(
        page.toolbarItems?.last?.customView == nil && page.toolbarItems?.last?.title == "Delete",
        "an accessible name became a visible verb")
      session.updateChromeBarItemTestIdentifier(42, "archive")
      check(button.accessibilityIdentifier == "archive", "bottom action lost its identifier")
      button.bounds.size.width = 52
      button.layoutIfNeeded()
      check(
        button.imageView?.bounds.width ?? 0 > 0 && button.accessibilityLabel == name,
        "a compact action lost its symbol or name")
      session.applyNavigationChrome(changed: true, coverage: [40])
      check(page.toolbarItems?.first === item, "an unchanged bottom action was replaced")
      saved?.sendActions(for: .primaryActionTriggered)
      button.sendActions(for: .primaryActionTriggered)
      entry.performWithSender(nil, target: nil)
      saved = button
    }
    snap.store.texts[table | 42] = "9:Unarchive10:archivebox7:Restore"
    session.applyNavigationChrome(changed: true, coverage: [40])
    let outgoing = page.toolbarItems?.first
    saved = outgoing?.customView as? UIButton
    check(saved?.accessibilityLabel == "Restore", "stale bottom label")
    session.controllers[2] = UIViewController()
    session.applyNavigationChrome(changed: true, coverage: [], nodesRemoved: true)
    check(outgoing?.customView === saved, "readout cleanup stripped the outgoing action")
    session.controllers[2] = page
    session.applyNavigationChrome(changed: true, coverage: [], nodesRemoved: true)
    check(
      session.pressed.count == count + 2 && session.pressed.last?.0 == 42,
      "disabled or retired action fired, or the enabled press was lost")
    let cache = ChromeBarCache.ensure(on: session)
    cache.prune(liveControllers: [:], in: snap, on: session)
    check(!cache.releasedReadouts.contains(42), "bottom action released as a readout")
  }
}
