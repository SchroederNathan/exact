import Foundation
import UIKit

struct ExactSceneRemoval { let table: UInt32, key: UInt64 }
enum SceneTable: UInt32 {
  case node = 0
  case chrome = 1
  case chromeitem = 2
  case covered = 3
  case paint = 4
  case nativeviewdata = 5
  case cliprect = 6
}
enum SceneKind: UInt32 { case button, field, box, image, text, nativeview }
enum SceneRole: UInt32 {
  case none = 0
  case group = 37
}
enum SceneNativeEvent: UInt32 {
  case activate = 1
  case controlchange, hoverenter, hoverleave, focus, blur, key, submit, load, message,
    intrinsicsize
}
struct NativeTarget { var target: ExactSceneNode }
struct ExactSceneEntry {
  var visit: UInt64
  var node: UInt32
  var outlet: UInt32
  var column: UInt32 = 0
}
struct ExactSceneChrome {
  var node: UInt32
  var bar: UInt32 = 1
  var mode: UInt32 = 0
  var large: UInt32 = 0
  var scroll: UInt32 = 0
  var header: UInt32 = 0
  var back: UInt32 = 0
  var title_weight: UInt32 = 0
  var subtitle: UInt32 = 0
}
struct ExactSceneChromeItem {
  var node: UInt32
  var route: UInt32
  var header: UInt32
  var ordinal: UInt32
  var flags: UInt32
}
struct ExactSceneCovered {
  var node: UInt32
  var whole: UInt32
}
struct ExactSceneClipRect { var node: UInt32 }
enum SceneFlag { static let disabled: UInt32 = 1 }
struct ExactSceneNode {
  var kind = SceneKind.box.rawValue
  var flags: UInt32 = 0
  var node: UInt32
  var generation: UInt32 = 1
  var frame: CGRect = .zero
}

@MainActor func barMenu(_ host: SessionView, _ id: UInt32, _ item: UIBarButtonItem) -> UIMenu? {
  nil
}
@MainActor func refreshChromeBadges(_: SessionView, _: Set<UInt32>?, _: Set<UInt32>?) {}
@MainActor func projectChromeBadge(_ host: SessionView, _ id: UInt32, _ item: UIBarButtonItem) {}
@MainActor func allowZeroScrollSeed() -> Bool { false }
func stringBytes(_ read: (UnsafeMutablePointer<Int>) -> UnsafePointer<UInt8>?) -> String {
  var count = 0
  guard let bytes = read(&count) else { return "" }
  return String(decoding: UnsafeBufferPointer(start: bytes, count: count), as: UTF8.self)
}
func exact_snapshot_side_text(
  _ raw: UnsafeMutableRawPointer?, _ table: UInt32, _ key: UInt64, _ len: UnsafeMutablePointer<Int>
) -> UnsafePointer<UInt8>? {
  guard table == SceneTable.nativeviewdata.rawValue else { return nil }
  let sample: StaticString = key == 62 ? "listtest.plain\0{}" : "listtest.menu\0{}"
  len.pointee = sample.utf8CodeUnitCount
  return sample.utf8Start
}

final class Snapshot {
  var raw: UnsafeMutableRawPointer? = nil
  var entries: [ExactSceneEntry] = []
  var chromes: [UInt32: ExactSceneChrome] = [:]
  var nodes: [UInt32: ExactSceneNode] = [:]
  func node(_ id: UInt32) -> ExactSceneNode? { nodes[id] }
  var childrenByNode: [UInt32: [UInt32]] = [:]
  func children(_ id: UInt32) -> [UInt32] { childrenByNode[id] ?? [] }
  func name(_ id: UInt32) -> String { "" }
  func text(_ id: UInt32) -> String { "" }
  func acceptsTarget(_ id: UInt32, generation: UInt32) -> Bool { true }
  func role(_ id: UInt32) -> SceneRole { .none }
  func nativeTarget(_ id: UInt32) -> NativeTarget? { nil }
  func row<T>(_ id: UInt32, _ table: SceneTable) -> T? {
    table == .chrome ? chromes[id] as? T : nil
  }
}

final class ModalState {
  var navigation: [UInt32: UINavigationController] = [:]
}

final class SessionView: UIView {
  var snapshot: Snapshot?
  var views: [UInt32: UIView] = [:]
  var controllers: [UInt64: UIViewController] = [:]
  var navigation: [UInt32: UINavigationController] = [:]
  var modals = ModalState()
  var viewportOutlet: UInt32? = 1
  var modalGroups: [(group: UInt32, entries: [ExactSceneEntry])] = []
  func entryGroups() -> [UInt32: [ExactSceneEntry]] {
    [1: [ExactSceneEntry(visit: 1, node: 10, outlet: 1)]]
  }
  func modalEntryGroups() -> [(group: UInt32, entries: [ExactSceneEntry])] { modalGroups }
  func splitColumnNav(_ outlet: UInt32, _ column: UInt32) -> UINavigationController? { nil }
  func worked(_ kind: String, _ id: UInt32) {}
  func update(_ id: UInt32) {
    if views[id] == nil { views[id] = SceneNativeViewContainer() }
    try! syncNativeViewFace(id)
  }
  func dispatchPress(_ node: UInt32, generation: UInt32, snapshot: Snapshot) {}
  func symbolImage(_ key: String, points: CGFloat = 17) -> UIImage? { nil }
  func projectBackTestIdentifier(_ id: UInt32, native: Bool) {}
  func testIdentifier(_ id: UInt32) -> String? { id == 72 ? "detail-back" : nil }
  @discardableResult
  func nativeInput(
    _ target: NativeTarget, _ kind: SceneNativeEvent, value: String, reportError: Bool = true
  ) -> Bool { true }
  func reportNativeIntrinsicSize(_ id: UInt32, _ size: CGSize) {}
  func scheduleDeferredNativeMount(_ id: UInt32, _ container: SceneNativeViewContainer) {}
  func refuse(_ message: String) {
    fputs("REFUSE: \(message)\n", stderr)
    exit(2)
  }
}

private final class ScrollListInstance: ExactNativeInstance {
  let scroll = UIScrollView()
  override var view: ExactNativeView { scroll }
}

private final class PlainBoxInstance: ExactNativeInstance {
  let box = UIView()
  override var view: ExactNativeView { box }
}

private final class MenuInstance: ExactNativeInstance, ExactNavigationItemObserver {
  let anchor = UIView()
  let item = UIBarButtonItem(title: "Actions", menu: UIMenu(children: []))
  let leading = UIBarButtonItem(title: "Filter", menu: UIMenu(children: []))
  var originalBack: UIBarButtonItem?
  override var view: ExactNativeView { anchor }
  func updateNavigationItem(for controller: UIViewController) {
    let bar = controller.navigationItem
    bar.rightBarButtonItem = item
    originalBack = bar.leftBarButtonItem
    let prior = controller.restorationIdentifier == "replace" ? [] : bar.leftBarButtonItems ?? []
    bar.leftBarButtonItems = [leading] + prior.filter { $0 !== leading }
  }
}

private final class PushProbe: UINavigationController {
  var itemAtPush: UIBarButtonItem?
  var leadingAtPush: [UIBarButtonItem] = []
  var supplementsBack = false
  override func pushViewController(_ controller: UIViewController, animated: Bool) {
    itemAtPush = controller.navigationItem.rightBarButtonItem
    leadingAtPush = controller.navigationItem.leftBarButtonItems ?? []
    supplementsBack = controller.navigationItem.leftItemsSupplementBackButton
    super.pushViewController(controller, animated: animated)
  }
}

private final class ListTestModule: ExactModule {
  override class var views: [String: ExactNativeFactory] {
    [
      "menu": ExactNativeFactory(for: ListTestModule.self, firstFrame: true) { _, _, events in
        MenuInstance(events: events)
      },
      "list": ExactNativeFactory(for: ListTestModule.self) { _, _, events in
        ScrollListInstance(events: events)
      },
      "plain": ExactNativeFactory(for: ListTestModule.self) { _, _, events in
        PlainBoxInstance(events: events)
      },
    ]
  }
}

func exactAppModule(_ tag: String) -> (ExactModule.Type, String)? {
  guard let dot = tag.firstIndex(of: "."), String(tag[..<dot]) == "listtest" else { return nil }
  return (ListTestModule.self, String(tag[tag.index(after: dot)...]))
}

// A controller can change the adjusted inset synchronously at nomination.
private final class BarScroll: UIScrollView {
  var band: CGFloat = 13
  var fingerDown = false
  override var isTracking: Bool { fingerDown }
  override var adjustedContentInset: UIEdgeInsets {
    UIEdgeInsets(top: band, left: 0, bottom: 0, right: 0)
  }
}

private final class SpyScrollVC: UIViewController {
  var onSelection: ((BarScroll) -> Void)?
  var topSetCalls: [UIScrollView?] = []
  override func setContentScrollView(_ scrollView: UIScrollView?, for edge: NSDirectionalRectEdge) {
    if edge.contains(.top) { topSetCalls.append(scrollView) }
    super.setContentScrollView(scrollView, for: edge)
    if let scroll = scrollView as? BarScroll { onSelection?(scroll) }
  }
}

@main
@MainActor
struct NativeRootScrollProbeMain {
  static func main() {
    var failures: [String] = []
    func check(_ ok: Bool, _ msg: String) { if !ok { failures.append(msg) } }

    let host = SessionView(frame: CGRect(x: 0, y: 0, width: 390, height: 844))
    let snap = Snapshot()
    snap.nodes[10] = ExactSceneNode(node: 10)
    snap.nodes[20] = ExactSceneNode(node: 20)
    snap.chromes[10] = ExactSceneChrome(node: 10)
    snap.chromes[20] = ExactSceneChrome(node: 20)
    host.snapshot = snap

    let routeVC = SpyScrollVC()
    let routeRoot = UIView(frame: host.bounds)
    routeVC.view = routeRoot
    let nav = UINavigationController(rootViewController: routeVC)
    host.controllers[1] = routeVC
    host.navigation[1] = nav
    // Leave host.views[10] == nil to cover standard viewless route roots (mounted onto c.view).

    let modalVC = SpyScrollVC()
    let modalRoot = UIView(frame: host.bounds)
    modalVC.view = modalRoot
    let modalNav = UINavigationController(rootViewController: modalVC)
    host.controllers[2] = modalVC
    host.modals.navigation[9] = modalNav
    host.modalGroups = [(group: 9, entries: [ExactSceneEntry(visit: 2, node: 20, outlet: 1)])]
    host.views[20] = modalRoot

    // 1. No native scroll container -> nil.
    host.applyNavigationChrome(changed: true, coverage: [])
    check(routeVC.contentScrollView(for: .top) == nil, "empty route must not set contentScrollView")

    // 2. Single native scroll container + non-scroll container -> nominates the lone native scroll
    //    for both primary navigation and modal panel chrome.
    let c1 = SceneNativeViewContainer()
    routeRoot.addSubview(c1)
    try! c1.configure(nodeId: 101, payload: "listtest.list\0{}", sessionView: host, accepted: true)
    let cPlain = SceneNativeViewContainer()
    routeRoot.addSubview(cPlain)
    try! cPlain.configure(
      nodeId: 102, payload: "listtest.plain\0{}", sessionView: host, accepted: true)
    let cm = SceneNativeViewContainer()
    modalRoot.addSubview(cm)
    try! cm.configure(nodeId: 103, payload: "listtest.list\0{}", sessionView: host, accepted: true)

    host.applyNavigationChrome(changed: true, coverage: [])
    let s1 = c1.instance?.view as? UIScrollView
    let sm = cm.instance?.view as? UIScrollView
    check(
      s1 != nil && routeVC.contentScrollView(for: .top) === s1,
      "primary chrome missed lone native root scroll")
    check(
      sm != nil && modalVC.contentScrollView(for: .top) === sm,
      "modal chrome missed lone native root scroll")

    // 3. Explicit chrome.scroll wins over nativeRootScrollView.
    let explicit = BarScroll()
    explicit.contentSize = CGSize(width: 800, height: 1200)
    explicit.contentOffset = CGPoint(x: 24, y: -explicit.adjustedContentInset.top)
    routeVC.onSelection = { $0.band = 91 }
    host.views[50] = explicit
    snap.chromes[10]?.scroll = 50
    nav.setNavigationBarHidden(true, animated: false)
    modalNav.setNavigationBarHidden(true, animated: false)
    var reveals = 0
    func reveal(_ target: UINavigationController, _ entry: ExactSceneEntry) {
      reveals += 1
      check(target === nav && entry.node == 10, "a modal joined the page reveal")
      check(target.isNavigationBarHidden, "bar was visible before preparing its reader")
      check(
        routeVC.contentScrollView(for: .top) === explicit && explicit.contentOffset.y == -91,
        "bar reveal ran before scroll nomination")
      target.setNavigationBarHidden(false, animated: false)
    }
    host.applyNavigationChrome(changed: true, coverage: [], revealBar: reveal)
    host.applyNavigationChrome(changed: true, coverage: [], revealBar: reveal)
    check(reveals == 1 && !nav.isNavigationBarHidden, "missed a single page bar reveal")
    check(!modalNav.isNavigationBarHidden, "the modal bar stayed hidden")
    check(
      routeVC.contentScrollView(for: .top) === explicit,
      "explicit navigationScroll must override nativeRootScrollView")

    check(
      explicit.contentOffset == CGPoint(x: 24, y: -91),
      "nomination lost the top edge when the adjusted inset grew")
    explicit.contentOffset.y = 76
    routeVC.onSelection = { $0.band = 55 }
    host.applyNavigationChrome(changed: true, coverage: [])
    check(explicit.contentOffset.y == 76, "nomination moved an interior reader")
    explicit.contentOffset.y = -55
    routeVC.onSelection = {
      $0.band = 88
      $0.contentOffset.y = 12
    }
    host.applyNavigationChrome(changed: true, coverage: [])
    check(explicit.contentOffset.y == 12, "nomination overwrote a controller scroll")
    explicit.contentOffset.y = -88
    explicit.fingerDown = true
    routeVC.onSelection = { $0.band = 42 }
    host.applyNavigationChrome(changed: true, coverage: [])
    check(explicit.contentOffset.y == -88, "nomination interrupted tracking")
    explicit.fingerDown = false
    explicit.frame = CGRect(x: 0, y: 0, width: 402, height: 874)
    explicit.contentSize.height = 776
    explicit.contentOffset = CGPoint(x: 24, y: -42)
    routeVC.onSelection = {
      $0.band = 150
      $0.contentOffset.y = -120
    }
    host.applyNavigationChrome(changed: true, coverage: [])
    check(explicit.contentOffset.y == -120, "nomination overwrote a controller scroll")
    explicit.band = 42
    explicit.contentOffset.y = -42
    routeVC.onSelection = {
      $0.band = 150
      $0.contentOffset.y = -98
    }
    host.applyNavigationChrome(changed: true, coverage: [])
    check(
      explicit.contentOffset == CGPoint(x: 24, y: -150),
      "nomination pinned a previously fitting document to its end")
    routeVC.onSelection = nil

    // 4. Two native scroll containers -> ambiguous, returns nil.
    snap.chromes[10]?.scroll = 0
    let c2 = SceneNativeViewContainer()
    routeRoot.addSubview(c2)
    try! c2.configure(nodeId: 104, payload: "listtest.list\0{}", sessionView: host, accepted: true)
    host.applyNavigationChrome(changed: true, coverage: [])
    check(
      routeVC.contentScrollView(for: .top) == nil,
      "ambiguous native scroll siblings must return nil")

    // 4b. Ordinary UIScrollView sibling delta transitions (nested -> direct -> nested,
    //     direct -> removed) for both primary and modal routes, gated by affectsNativeRootScroll
    //     so omitting ordinary UIScrollView from chrome invalidation fails loudly.
    c2.removeFromSuperview()
    host.applyNavigationChrome(changed: true, coverage: [])
    check(routeVC.topSetCalls.last ?? nil === s1, "removing second native list must restore s1")

    let wrapper = UIView()
    let ordinaryScroll = UIScrollView()
    wrapper.addSubview(ordinaryScroll)
    routeRoot.addSubview(wrapper)
    host.applyNavigationChrome(changed: affectsNativeRootScroll(host, wrapper), coverage: [])
    check(
      routeVC.topSetCalls.last ?? nil === s1,
      "nested ordinary scroll inside wrapper must preserve lone native scroll s1")

    // Move ordinary scroll directly beside native list on primary route.
    let beforePrimary = ordinaryScroll.superview
    routeRoot.addSubview(ordinaryScroll)
    let primaryReparentChanged =
      affectsNativeRootScroll(host, ordinaryScroll) && ordinaryScroll.superview !== beforePrimary
    routeVC.topSetCalls.removeAll()
    host.applyNavigationChrome(changed: primaryReparentChanged, coverage: [])
    check(
      routeVC.topSetCalls.count == 1 && routeVC.topSetCalls.last! == nil,
      "reparenting ordinary scroll beside native list must explicitly clear primary top scroll")

    // Move ordinary scroll back into wrapper on primary route.
    let beforeNested = ordinaryScroll.superview
    wrapper.addSubview(ordinaryScroll)
    let nestedReparentChanged =
      affectsNativeRootScroll(host, ordinaryScroll) && ordinaryScroll.superview !== beforeNested
    routeVC.topSetCalls.removeAll()
    host.applyNavigationChrome(changed: nestedReparentChanged, coverage: [])
    check(
      routeVC.topSetCalls.count == 1 && routeVC.topSetCalls.last! === s1,
      "reparenting ordinary scroll back into wrapper must restore primary s1")

    // Direct sibling on modal route, then removal.
    let modalScroll = UIScrollView()
    let beforeModal = modalScroll.superview
    modalRoot.addSubview(modalScroll)
    let modalAddChanged =
      affectsNativeRootScroll(host, modalScroll) && modalScroll.superview !== beforeModal
    modalVC.topSetCalls.removeAll()
    host.applyNavigationChrome(changed: modalAddChanged, coverage: [])
    check(
      modalVC.topSetCalls.count == 1 && modalVC.topSetCalls.last! == nil,
      "direct ordinary scroll beside modal native list must explicitly clear modal top scroll")
    let modalRemoveChanged = affectsNativeRootScroll(host, modalScroll)
    modalScroll.removeFromSuperview()
    modalVC.topSetCalls.removeAll()
    host.applyNavigationChrome(changed: modalRemoveChanged, coverage: [])
    check(
      modalVC.topSetCalls.count == 1 && modalVC.topSetCalls.last! === sm,
      "removing direct ordinary scroll sibling must restore modal native scroll sm")
    wrapper.removeFromSuperview()

    // 5. Direct SceneNativeViewContainer route root (views[10] is the container itself).
    let direct = SceneNativeViewContainer()
    try! direct.configure(
      nodeId: 105, payload: "listtest.list\0{}", sessionView: host, accepted: true)
    host.views[10] = direct
    host.applyNavigationChrome(changed: true, coverage: [])
    let sDirect = direct.instance?.view as? UIScrollView
    check(
      sDirect != nil && routeVC.contentScrollView(for: .top) === sDirect,
      "direct native scroll route root must be nominated")

    host.disposeAllNativeViews()
    // Exercise the real native factory and the destination item at UIKit's capture point.
    do {
      let page = UIViewController()
      let stack = PushProbe(rootViewController: UIViewController())
      let entry = ExactSceneEntry(visit: 6, node: 60, outlet: 6)
      snap.chromes[60] = ExactSceneChrome(node: 60)
      snap.childrenByNode[60] = [61, 62, 63, 64]
      snap.childrenByNode[64] = [65]
      for id: UInt32 in [61, 62, 63, 65] {
        snap.nodes[id] = ExactSceneNode(kind: SceneKind.nativeview.rawValue, node: id)
      }
      snap.nodes[63]?.frame = CGRect(x: 0, y: 0, width: 44, height: 44)
      snap.nodes[64] = ExactSceneNode(node: 64)
      host.controllers[6] = page
      host.navigation[6] = stack
      host.pushWithChrome(page, entry, on: stack)
      let box = host.views[61] as? SceneNativeViewContainer
      let menu = box?.instance as? MenuInstance
      check(menu != nil && stack.itemAtPush === menu?.item, "native menu missed the push")
      check(
        stack.supplementsBack && stack.leadingAtPush.first === menu?.leading,
        "leading menu displaced system Back on push")
      check(
        box?.superview == nil && host.views[62] == nil && host.views[63] == nil
          && host.views[65] == nil, "unrelated native views mounted during push")
      host.update(61)
      check(menu != nil && box?.instance === menu, "ordinary update replaced the menu")
    }

    #if TEST_IDENTIFIERS
      for style in ["prepend", "replace"] {
        let detail = UIViewController()
        detail.restorationIdentifier = style
        let navigation = PushProbe(rootViewController: UIViewController())
        let destination = ExactSceneEntry(visit: 7, node: 70, outlet: 7)
        snap.chromes[70] = ExactSceneChrome(node: 70, back: 72)
        snap.childrenByNode[70] = [71, 72]
        snap.nodes[71] = ExactSceneNode(kind: SceneKind.nativeview.rawValue, node: 71)
        snap.nodes[72] = ExactSceneNode(kind: SceneKind.button.rawValue, node: 72)
        host.disposeAllNativeViews()
        host.views[71] = nil
        host.controllers[7] = detail
        host.navigation[7] = navigation
        host.pushWithChrome(detail, destination, on: navigation)
        let anchor = host.views[71] as? SceneNativeViewContainer
        let observer = anchor?.instance as? MenuInstance
        let items = navigation.leadingAtPush
        check(
          items.count == 2 && items.first === observer?.originalBack
            && items.first?.accessibilityIdentifier == "detail-back"
            && items.last === observer?.leading && !navigation.supplementsBack,
          "leading menu displaced bound Back on push")
        var guards = 0
        detail.navigationItem.routeBackAction = UIAction { _ in guards += 1 }
        items.first?.primaryAction?.performWithSender(nil, target: nil)
        check(guards == 1 && navigation.topViewController === detail, "bound Back lost its guard")
      }
    #endif

    if failures.isEmpty {
      print("NATIVE_ROOT_SCROLL_PASSED")
      exit(0)
    }
    for f in failures { fputs("FAIL: \(f)\n", stderr) }
    exit(2)
  }
}
