import UIKit

// The bar probe runs without UIApplication. Supply the window and record UIKit invalidations.
struct ExactSceneAuthored { let state: UInt32 }
struct ExactSceneMenuCommand { let node: UInt32, flags: UInt32 }
let menuDisplayNone: UInt32 = 1024

struct Revision {
  var nodes = [UInt32]()
  var covered = [UInt32]()
  var menu_commands = [ExactSceneMenuCommand]()
  var shortcuts = [UInt32]()
  var removals = [ExactSceneRemoval]()
  var roles = [UInt32]()
  var texts = [UInt32]()
  var labels = [UInt32]()
  var entries = [UInt32]()
  var dialogs = [UInt32]()
}

@MainActor final class UIMenuSystem {
  static let main = UIMenuSystem()
  var rebuilds = 0
  var validations = 0
  func setNeedsRebuild() { rebuilds += 1 }
  func setNeedsRevalidate() { validations += 1 }
}

struct MenuDialogs {
  let presented: [UInt32]
  func row(_ id: UInt32) -> UInt32? { presented.first { $0 == id } }
  func hearsShortcuts(_ dialog: UInt32?) -> Bool { dialog == presented.last }
}

final class MenuWindow: NSObject {
  static let didBecomeKey = Notification.Name("MenuWindowDidBecomeKey")
  var isKeyWindow = true
  var isHidden = false
  var windowScene: MenuWindow? { self }
  var session: MenuWindow { self }
  var persistentIdentifier = "main"
  var activationState = UIScene.ActivationState.foregroundActive
}

extension ScreenController {
  var shortcutWindow: MenuWindow? { soleSession?.menuWindow }
}

func exact_snapshot_native_chrome_control_exposed(_ raw: UnsafeMutableRawPointer?, _ id: UInt32)
  -> Bool
{
  id == 23
}

final class BarEditor: UITextField {
  var commit: (() -> Void)?
  override func unmarkText() {
    super.unmarkText()
    commit?()
  }
}

// UIKit exposes no way to open the deferred menu without an application.
@MainActor enum BarProvider {
  typealias Provider = (@escaping ([UIMenuElement]) -> Void) -> Void
  private static let key = unsafeBitCast(BarProvider.self, to: UnsafeRawPointer.self)

  static func record(_ provider: @escaping Provider) -> UIDeferredMenuElement {
    let element = UIDeferredMenuElement.uncached(provider)
    objc_setAssociatedObject(element, key, provider, .OBJC_ASSOCIATION_RETAIN_NONATOMIC)
    return element
  }

  static func open(_ element: UIMenuElement?) -> [UIMenuElement] {
    guard let element, let provider = objc_getAssociatedObject(element, key) as? Provider else {
      return []
    }
    var rows: [UIMenuElement] = []
    provider { rows = $0 }
    return rows
  }
}

extension ChromeBarItemsMain {
  static func checkPriorityFit(_ session: SessionView, _ snap: Snapshot, _ bar: UINavigationItem) {
    guard #available(iOS 17, *) else { return }
    let controller = UIViewController()
    let nav = UINavigationController(rootViewController: controller)
    let item = controller.navigationItem
    let segments = UISegmentedControl(items: ["Documents", "Favorites"])
    item.titleView = segments
    var presses = 0
    let share = UIBarButtonItem(
      image: UIImage(systemName: "square.and.arrow.up"),
      primaryAction: UIAction(title: "Share") { _ in presses += 1 })
    share.title = "Share"
    let more = UIBarButtonItem(
      image: UIImage(systemName: "ellipsis"),
      menu: UIMenu(children: [UIAction(title: "Open") { _ in }]))
    applyBarPriority(share, 1 << 21)
    applyBarPriority(more, 2 << 21)
    item.rightBarButtonItems = [more, share]
    let window = UIWindow(frame: CGRect(x: 0, y: 0, width: 640, height: 500))
    window.rootViewController = nav
    window.isHidden = false
    defer { window.isHidden = true }
    func resize(_ width: CGFloat) {
      window.frame = CGRect(x: 0, y: 0, width: width, height: 500)
      window.layoutIfNeeded()
      nav.view.layoutIfNeeded()
      nav.navigationBar.layoutIfNeeded()
    }
    resize(640)
    if #available(iOS 27, *) {
      check(share.visibilityPriority == .low && more.visibilityPriority == .high, "native priority")
      return
    }
    fitBarPriorities(nav.navigationBar)
    func command() -> UIAction? {
      BarProvider.open(more.menu?.children.last).first as? UIAction
    }
    for direction: UISemanticContentAttribute in [.forceLeftToRight, .forceRightToLeft] {
      nav.navigationBar.semanticContentAttribute = direction
      resize(320)
      check(share.isHidden && !more.isHidden, "low priority crowded the segments")
      let action = command()
      check(action?.title == "Share", "missing Share in More")
      action?.performWithSender(nil, target: nil)
      resize(640)
      check(!share.isHidden && item.rightBarButtonItems == [more, share], "lost button order")
      check(more.menu?.children.map(\.title) == ["Open"], "duplicate Share")
    }
    check(presses == 2, "overflow missed a press")
    // A split can narrow the usable area without changing the bar's bounds.
    nav.additionalSafeAreaInsets.left = 320
    resize(640)
    check(share.isHidden, "split margin crowded the segments")
    nav.additionalSafeAreaInsets.left = 0
    resize(640)
    check(!share.isHidden, "split margin kept Share in More")
    let standard = UIBarButtonItem(
      image: UIImage(systemName: "star"), primaryAction: UIAction { _ in })
    applyBarPriority(standard, 0)
    item.rightBarButtonItems = [more, share, standard]
    fitBarPriorities(nav.navigationBar)
    resize(450)
    check(share.isHidden && !standard.isHidden, "low priority outlasted standard")
    resize(320)
    check(share.isHidden && standard.isHidden && !more.isHidden, "standard outlasted high")
    item.rightBarButtonItems = [more, share]
    item.titleView = nil
    item.title = "A"
    resize(360)
    fitBarPriorities(nav.navigationBar)
    check(!share.isHidden, "short title hid Share")
    item.title = "Documents"
    fitBarPriorities(nav.navigationBar)
    check(!share.isHidden, "regular text crowded Share")
    nav.navigationBar.traitOverrides.preferredContentSizeCategory = .accessibilityExtraLarge
    resize(360)
    check(!share.isHidden, "text that UIKit caps hid Share")
    resize(330)
    check(share.isHidden, "larger text crowded the title")
    nav.navigationBar.traitOverrides.remove(UITraitPreferredContentSizeCategory.self)
    resize(330)
    check(!share.isHidden, "smaller text failed to restore Share")
    let scaled = UINavigationBarAppearance()
    scaled.titleTextAttributes = [
      .font: UIFont.preferredFont(
        forTextStyle: .title3, compatibleWith: .init(preferredContentSizeCategory: .large))
    ]
    item.standardAppearance = scaled
    resize(340)
    fitBarPriorities(nav.navigationBar)
    check(!share.isHidden, "the item's text style hid Share")
    nav.navigationBar.traitOverrides.preferredContentSizeCategory = .accessibilityExtraLarge
    resize(340)
    check(share.isHidden, "the item's text style kept its size")
    nav.navigationBar.traitOverrides.remove(UITraitPreferredContentSizeCategory.self)
    item.standardAppearance = nil
    resize(360)
    share.isEnabled = false
    item.title = "Recent documents"
    fitBarPriorities(nav.navigationBar)
    check(
      share.isHidden
        && command()?.attributes.contains(.disabled) == true,
      "disabled Share lost its state")
    share.isEnabled = true
    share.title = "Send"
    let sent = command()
    check(sent?.title == "Send" && sent?.attributes.contains(.disabled) == false, "stale action")
    more.menu = UIMenu(children: [UIAction(title: "Edit") { _ in }])
    fitBarPriorities(nav.navigationBar)
    check(
      more.menu?.children.first?.title == "Edit" && command()?.title == "Send",
      "replacement lost overflow")
    more.menu = UIMenu(title: "Updated", children: more.menu!.children)
    resize(700)
    check(
      more.menu?.title == "Updated" && more.menu?.children.map(\.title) == ["Edit"],
      "removed authored command")
    resize(360)
    let existing = UIDeferredMenuElement.uncached { $0([]) }
    item.additionalOverflowItems = existing
    fitBarPriorities(nav.navigationBar)
    check(share.isHidden && item.additionalOverflowItems !== existing, "lost overflow destination")
    resize(700)
    check(!share.isHidden && item.additionalOverflowItems === existing, "lost existing overflow")
    item.additionalOverflowItems = nil
    item.title = "Documents"
    let appearance = UINavigationBarAppearance()
    appearance.titleTextAttributes = [.font: UIFont.systemFont(ofSize: 40)]
    item.standardAppearance = appearance
    resize(360)
    fitBarPriorities(nav.navigationBar)
    check(share.isHidden, "missed item title font")
    item.standardAppearance = nil
    item.titleView = segments
    resize(320)
    fitBarPriorities(nav.navigationBar)
    let child = UIViewController()
    child.navigationItem.titleView = UISegmentedControl(items: ["Documents", "Favorites"])
    let low = UIBarButtonItem(image: UIImage(systemName: "star"), primaryAction: UIAction { _ in })
    applyBarPriority(low, 1 << 21)
    child.navigationItem.leftItemsSupplementBackButton = true
    child.navigationItem.leftBarButtonItem = low
    nav.pushViewController(child, animated: false)
    resize(400)
    fitBarPriorities(nav.navigationBar)
    check(low.isHidden && child.navigationItem.additionalOverflowItems != nil, "ignored Back")
    child.navigationItem.hidesBackButton = true
    fitBarPriorities(nav.navigationBar)
    check(!low.isHidden, "reserved a hidden Back")
    session.preparePopChrome(nav, controller, stack: nil, animated: false)
    nav.popViewController(animated: false)
    resize(320)
    check(share.isHidden && !more.isHidden, "pop lost priority")
    resize(700)
    check(!share.isHidden, "pop lost restoration")
    item.titleView = nil
    item.title = "A very long document title for the editor"
    resize(360)
    for style: UINavigationItem.ItemStyle in [.editor, .browser] {
      item.style = style
      fitBarPriorities(nav.navigationBar)
      check(!share.isHidden, "non-centered bar used centered title budget")
    }
    checkPushedPriority(session, window)
    checkProjectedPriority(session, snap, bar)
  }

  static func checkPushedPriority(_ session: SessionView, _ window: UIWindow) {
    let nav = UINavigationController(rootViewController: UIViewController())
    window.rootViewController = nav
    window.layoutIfNeeded()
    let bar = nav.navigationBar
    func low() -> UIBarButtonItem {
      let button = UIBarButtonItem(
        image: UIImage(systemName: "star"), primaryAction: UIAction { _ in })
      applyBarPriority(button, 1 << 21)
      return button
    }
    func title(leaving room: CGFloat) -> UIView {
      let view = UIView()
      view.translatesAutoresizingMaskIntoConstraints = false
      let width = bar.layoutMarginsGuide.layoutFrame.width - 2 * (room + 8)
      view.widthAnchor.constraint(equalToConstant: width).isActive = true
      return view
    }
    let item = nav.topViewController!.navigationItem
    item.titleView = title(leaving: 110)
    item.leftBarButtonItems = [low(), low(), low()]
    item.rightBarButtonItems = [low(), low()]
    fitBarPriorities(bar)
    check(
      item.leftBarButtonItems?.map(\.isHidden) == [false, false, true]
        && item.rightBarButtonItems?.map(\.isHidden) == [false, true],
      "More crowded the trailing actions")
    item.leftBarButtonItems = nil
    item.titleView = title(leaving: 160)
    func space() -> UIBarButtonItem {
      ProjectedBarSpace(barButtonSystemItem: .fixedSpace, target: nil, action: nil)
    }
    item.rightBarButtonItems = [low(), space(), low(), space(), low()]
    fitBarPriorities(bar)
    check(
      item.rightBarButtonItems?.contains(where: \.isHidden) == false, "group spaces hid an action")
    let page = UIViewController()
    page.navigationItem.titleView = title(leaving: 60)
    page.navigationItem.leftItemsSupplementBackButton = true
    page.navigationItem.leftBarButtonItem = low()
    nav.pushViewController(page, animated: true)
    session.preparePopChrome(nav, page, stack: nil)
    check(page.navigationItem.leftBarButtonItem?.isHidden == true, "push ignored Back")
  }

  static func checkProjectedPriority(
    _ session: SessionView, _ snap: Snapshot, _ bar: UINavigationItem
  ) {
    let nav = session.navigation[1]!
    nav.view.frame.size.width = 320
    nav.view.layoutIfNeeded()
    snap.chromeItems[22]?.flags = 1
    snap.chromeItems[25]?.flags = 1 | 1 << 21
    snap.chromeItems[24]?.flags = 1 | 2 << 23
    session.applyNavigationChrome(changed: true, coverage: [21])
    let share = session.projectedBarItems[25]!
    check(share.isHidden, "projected Share crowded the title")
    check(barPopoverSource(share) === nav.navigationBar, "hidden Share lost its anchor")
    check(projectedOverflow(bar).first?.title == "Archive", "lost placed action")
    check(
      BarProvider.open(bar.additionalOverflowItems).last?.title == "Share",
      "lost collapsed action")
    snap.chromeItems[24]?.flags = 1
    session.applyNavigationChrome(changed: true, coverage: [21])
    check(projectedOverflow(bar).isEmpty, "retired placement survived")
    snap.chromes[20]?.title_mode = 2
    session.applyNavigationChrome(changed: true, coverage: [21])
    check(
      !share.isHidden && leadingTitleItem(bar).button != nil, "leading title used centered budget")
    snap.chromes[20]?.title_mode = 0
    session.applyNavigationChrome(changed: true, coverage: [21])
    check(share.isHidden, "centered title lost priority")
    snap.chromeItems[25]?.flags = 1
    session.applyNavigationChrome(changed: true, coverage: [21])
    check(!share.isHidden && bar.additionalOverflowItems == nil, "retired Share stayed hidden")
    func refresh() {
      session.applyNavigationChrome(changed: false, coverage: [], itemRoutes: [20])
    }
    func hidden() -> Bool { session.projectedBarItems[25]!.isHidden }
    snap.chromeItems[25]?.flags = 1 | 1 << 21
    refresh()
    check(hidden(), "a button update crowded the title")
    snap.chromeItems[22]?.flags = 3
    check(
      session.applyChromeBarItems(
        nav.topViewController!, routeNode: 20, chrome: session.chrome(20), in: snap)
        && !hidden() && bar.additionalOverflowItems == nil,
      "a module saw the collapsed bar")
    snap.chromeItems[22]?.flags = 1
    nav.view.frame.size.width = 834
    nav.view.layoutIfNeeded()
    let kids = snap.kids[21]
    snap.kids[21]?.append(60)
    snap.kids[60] = [61]
    snap.chromeItems[61] = ExactSceneChromeItem(
      node: 61, route: 20, header: 21, ordinal: 0, flags: 1 << 17, results: 60)
    func rename(_ title: String) {
      let key = UInt64(SceneTable.chromeitem.rawValue) << 32 | 61
      snap.store.texts[key] = "\(title.utf8.count):\(title)0:0:"
      refresh()
    }
    rename("Deck")
    check(!hidden(), "a short segment hid Share")
    rename(String(repeating: "Documents ", count: 6))
    check(hidden(), "a longer segment crowded Share")
    snap.kids[21] = kids
    snap.kids[60] = nil
    snap.chromeItems[61] = nil
    snap.chromeItems[25]?.flags = 1
    refresh()
    print("CHROME_PRIORITY_FIT")
  }

  static func checkCenter(_ session: SessionView, _ snap: Snapshot, _ bar: UINavigationItem) {
    checkPriorityFit(session, snap, bar)
    snap.store.texts[(UInt64(SceneTable.chrome.rawValue) << 32) | 20] = "Draft"
    snap.chromeItems[22]?.flags = 1 | 3 << 23
    snap.chromeItems[23]?.flags = 3 | 3 << 23
    snap.chromeItems[25]?.flags = 1 | 1 << 28
    for mode: UInt32 in [3, 4] {
      snap.chromes[20]?.title_mode = mode
      session.applyNavigationChrome(changed: true, coverage: [21])
      let view = session.navigation[1]!.view!
      for width: CGFloat in [834, 375, 834] {
        view.frame.size.width = width
        view.layoutIfNeeded()
        check(bar.centerItemGroups.count == 2, "resize dropped a center action")
      }
      let center = bar.centerItemGroups.flatMap(\.barButtonItems)
      check(bar.style == (mode == 3 ? .editor : .browser), "lost navigation style")
      check(
        bar.title == "Draft" && center.map(\.title) == ["Undo", "Done"] && !center[1].isEnabled
          && bar.anchor(for: center[0]) === center[0]
          && bar.rightBarButtonItems?.compactMap(\.title) == ["Archive"],
        "lost center actions")
      let nav = session.navigation[1]!
      let share = session.projectedBarItems[25]!
      check(
        bar.titleMenuProvider?([])?.children.map(\.title) == ["Share"], "missing title commands")
      check(session.sharingBarItem(25, in: nav.view.window!)?.1 === share, "lost title menu owner")
      check(barPopoverSource(share) === nav.navigationBar, "title menu must anchor on the bar")
      center[0].primaryAction?.performWithSender(nil, target: nil)
      check(session.pressed.map(\.0) == [22], "center action must fire once")
      session.pressed.removeAll()
    }
    bar.titleMenuProvider = { _ in UIMenu(title: "Module", children: []) }
    snap.chromeItems[25]?.flags = 1
    snap.chromes[20]?.title_mode = 0
    snap.chromeItems[22]?.flags = 1 | 2 << 21
    snap.chromeItems[23]?.flags = 1
    session.applyNavigationChrome(changed: true, coverage: [21])
    check(bar.style == .navigator && bar.centerItemGroups.isEmpty, "stale center actions")
    check(bar.titleMenuProvider?([])?.title == "Module", "lost module title menu")
    bar.titleMenuProvider = nil
  }

  static func checkTitleMenu(_ session: SessionView, _ snap: Snapshot, _ item: UINavigationItem) {
    let kids = snap.kids[21]!
    let titles = item.rightBarButtonItems?.map(\.title)
    let placement: UInt32 = 1 << 28
    let table = UInt64(SceneTable.chromeitem.rawValue) << 32
    snap.store.texts[table | 68] = "9:Duplicate0:0:"
    snap.store.texts[table | 69] = "6:Export0:0:"
    snap.kids[21] = kids + [68, 69]
    for id: UInt32 in 68...69 {
      snap.chromeItems[id] = ExactSceneChromeItem(
        node: id, route: 20, header: 21, ordinal: id, flags: placement | 1)
    }
    snap.chromeItems[69]?.flags |= 2
    func refresh() {
      session.applyNavigationChrome(changed: false, coverage: [], itemRoutes: [20])
    }
    refresh()
    let rename = UIAction(title: "Rename") { _ in }
    func actions() -> [UIAction] {
      item.titleMenuProvider?([rename])?.children.compactMap { $0 as? UIAction } ?? []
    }
    let plain = actions()
    check(plain.map(\.title) == ["Duplicate", "Export"], "missing title commands")
    check(item.rightBarButtonItems?.map(\.title) == titles, "title menu changed the bar buttons")
    check(plain[1].attributes.contains(.disabled), "menu enabled a disabled command")
    session.pressed.removeAll()
    for action in plain { action.performWithSender(nil, target: nil) }
    snap.generations[68] = 9
    refresh()
    plain[0].performWithSender(nil, target: nil)
    check(session.pressed.map(\.0) == [68], "stale or disabled title command fired")
    session.pressed.removeAll()
    snap.kinds[67] = .field
    snap.kids[21] = kids + [67, 68, 69]
    snap.chromeItems[67] = ExactSceneChromeItem(
      node: 67, route: 20, header: 21, ordinal: 0, flags: 1 << 25)
    refresh()
    check(actions().map(\.title) == ["Rename", "Duplicate", "Export"], "missing Rename")
    snap.chromeItems[67]?.flags |= 2
    refresh()
    check(actions().map(\.title) == ["Duplicate", "Export"], "read-only menu changed")
    snap.chromeItems[67]?.flags = 1 << 25
    snap.kids[21] = kids + [67]
    for id: UInt32 in 68...69 {
      snap.chromeItems[id] = nil
      snap.store.texts[table | UInt64(id)] = nil
    }
    snap.generations[68] = nil
    refresh()
    check(actions().map(\.title) == ["Rename"], "last command removed Rename")
    snap.chromeItems[67] = nil
    snap.kinds[67] = nil
    snap.kids[21] = kids
    refresh()
    check(item.titleMenuProvider == nil, "empty title menu remained")
  }

  static func checkPlacedShortcut(
    _ screen: ScreenController, _ host: SessionView, _ scene: Snapshot
  ) {
    guard #available(iOS 26, *) else { return }
    let table = UInt64(SceneTable.shortcut.rawValue) << 32
    scene.store.texts[table | 22] = "Meta+["
    scene.store.texts[table | 23] = "Physical+Meta+["
    scene.mounting = [22, 23]
    let other = ScreenController()
    let second = SessionView()
    other.soleSession = second
    second.snapshot = Snapshot()
    second.snapshot?.mounting = [23]
    second.snapshot?.store.texts[table | 23] = "Physical+Meta+["
    second.menuWindow = MenuWindow()
    second.menuWindow?.persistentIdentifier = "second"
    second.menuWindow?.isKeyWindow = false
    let window = MenuWindow()
    host.menuWindow = window
    defer { host.menuWindow = nil }
    scene.mounting = [22]
    let menus = UIMenuSystem.main
    _ = ScreenController.shortcuts([screen, other])
    host.menuWindow?.isKeyWindow = false
    second.menuWindow?.isKeyWindow = true
    NotificationCenter.default.post(name: MenuWindow.didBecomeKey, object: second.menuWindow)
    let switches = menus.rebuilds
    menus.rebuilds = 0
    host.menuWindow?.isKeyWindow = true
    scene.mounting = [22, 23]
    let keys = ScreenController.shortcuts([screen])
    guard let bracket = keys.first(where: { $0.input == "[" }) else {
      return check(false, "missing bracket shortcut")
    }
    screen.validate(bracket)
    check(bracket.allowsAutomaticMirroring, "automatic owner lost mirroring")
    scene.blockedTargets.insert(22)
    _ = MenuBindings.observe(host, screen)
    updatePlacedCommands(host, Revision(nodes: [22]), false)
    check(
      switches == 1 && menus.rebuilds == 1,
      "expected one rebuild each for key window and owner changes, got \(switches) and \(menus.rebuilds)"
    )
    menus.rebuilds = 0
    let rebuilt = ScreenController.shortcuts([screen]).first { $0.input == "[" }
    check(rebuilt?.allowsAutomaticMirroring == false, "menu indexed a hidden owner's key")
    screen.validate(bracket)
    check(!bracket.allowsAutomaticMirroring, "physical owner inherited mirroring")
    var claims = ShortcutClaims(keys)
    let placed = claims.command(screen, scene, 23, generation: 7) as? UIKeyCommand
    check(placed?.allowsAutomaticMirroring == false, "placed shortcut lost its physical key")
    scene.blockedTargets.remove(22)
    screen.validate(bracket)
    check(bracket.allowsAutomaticMirroring, "automatic owner did not regain mirroring")
    scene.mounting = []
    scene.store.texts[table | 22] = nil
    scene.store.texts[table | 23] = nil
    _ = ScreenController.shortcuts([screen])
    let system = UIMenuSystem.main
    let row = ExactSceneMenuCommand(node: 23, flags: 0)
    scene.menu[23] = row
    defer { scene.menu[23] = nil }
    let item = UICommand(
      title: "", action: #selector(ScreenController.activateShortcut),
      propertyList: ["1": [23, 7] as [UInt32]])
    func stale(_ reason: String) {
      screen.validate(item)
      _ = screen.perform(item.action, with: item)
      check(item.attributes.contains(.hidden) && host.pressed.isEmpty, reason)
    }
    window.isKeyWindow = false
    stale("inactive window kept a placed command")
    window.isKeyWindow = true
    host.dialogues = MenuDialogs(presented: [90])
    stale("dialog left its presenter active")
    host.dialogues = nil
    host.identity = 2
    stale("replacement session inherited a command")
    host.identity = 1
    scene.generations[23] = 8
    stale("replacement button inherited a command")
    scene.generations[23] = nil
    screen.validate(item)
    check(item.title == "Restore" && item.attributes.isEmpty, "missing placed bar command")
    host.editor.setMarkedText("draft", selectedRange: NSRange(location: 5, length: 0))
    check(host.editor.markedTextRange != nil, "missing placed composition")
    host.editor.commit = { scene.generations[23] = 8 }
    let before = system.validations
    _ = screen.perform(item.action, with: item)
    host.editor.commit = nil
    check(host.editor.markedTextRange == nil && system.validations > before, "unvalidated commit")
    check(host.pressed.isEmpty, "composition rebound a placed command")
    scene.generations[23] = nil
    _ = screen.perform(item.action, with: item)
    check(host.pressed.map { $0.0 } == [23], "placed bar command missed its target")
    host.pressed.removeAll()
    let discard = #selector(UIApplicationDelegate.application(_:didDiscardSceneSessions:))
    _ = AppDelegate().perform(discard, with: nil, with: NSSet())
    check(system.rebuilds == 1, "discarded session kept its menu")
    let key = UInt64(SceneTable.menucommand.rawValue) << 32 | 23
    scene.store.texts[key] = "4:file0:7:Restore"
    let bindings = MenuBindings()
    bindings.screen = screen
    objc_setAssociatedObject(host, MenuBindings.key, bindings, .OBJC_ASSOCIATION_RETAIN_NONATOMIC)
    let update = Revision(menu_commands: [row])
    updatePlacedCommands(host, update, false)
    check(system.rebuilds == 2, "first placement missed a rebuild")
    bindings.visible.insert(23)
    bindings.placements[23] = MenuPlacement(scene, 23)
    let previous = system.validations
    updatePlacedCommands(host, Revision(nodes: [21]), false)
    updatePlacedCommands(host, update, false)
    check(system.validations == previous + 2 && system.rebuilds == 2, "stable menu rebuilt")
    scene.store.texts[key] = "14:file separator0:7:Restore"
    updatePlacedCommands(host, update, false)
    check(system.rebuilds == 3, "separator change missed a rebuild")
    updatePlacedCommands(host, Revision(), true)
    check(system.rebuilds == 4, "child order missed a rebuild")
    scene.store.texts[key] = nil
    print("PLACED_COMMANDS_PASSED")
  }
}
