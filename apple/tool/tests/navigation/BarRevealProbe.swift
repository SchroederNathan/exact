import UIKit

struct ViewportScrollInsets {
  var cover = true
  var routes: [UInt32: UInt32?] = [:]
  var prepared: [UIScrollView] = []
  struct Position {
    let top: Bool
    @MainActor init(_ scroll: UIScrollView, sameChildren: Bool = false) {
      top = scroll.contentOffset.y + scroll.adjustedContentInset.top <= 0.5
    }
  }
}

func usesScrollPadding(_: SessionView) -> Bool { false }
@MainActor func coveredSearchRoots(_ host: SessionView) -> Set<UInt32>? {
  host.searchCover
}
@MainActor func hasActiveDialog(_ host: SessionView) -> Bool { host.dialogQueued }
struct ExactContentOwnerId {
  let node, generation: UInt32
}
func exact_session_update_owner(
  _: UnsafeMutableRawPointer, _: ExactContentOwnerId, _: UnsafeRawPointer?
) -> Int32 {
  0
}

extension SessionView {
  func take() {}
  func reportContentOwner(
    _: UIView, rect: CGRect, node: UInt32, generation: UInt32, session: UnsafeMutableRawPointer
  ) {}
  func acceptScrollPosition(_ scroll: UIScrollView, id: UInt32, axes: UInt32) {}
  func applyViewportFit(cover: Bool, revision: Revision) {}
  func preGrowScrollExtents(
    _ revision: Revision, frames: Set<UInt32>, scrolls: inout Set<UInt32>,
    resize: (UIScrollView, UInt32, CGSize) -> Void
  ) {}
  func syncScrollExtents(
    _ scrolls: Set<UInt32>, snapshot: Snapshot, resize: (UIScrollView, UInt32, CGSize) -> Void
  ) {}
  func recordScrollFrame(
    _ id: UInt32, _ scroll: UIScrollView, _ positions: inout [UInt32: ViewportScrollInsets.Position]
  ) {}
  func retireScrollInset(_ id: UInt32, _ scroll: UIView?, keepingDisplay: Bool) {}
  func restoreBarReader(_ scroll: UIScrollView, _ prior: ViewportScrollInsets.Position) {}
  func applyScrollInsets(
    cover: Bool, barChanges: [UInt32], positions: [UInt32: ViewportScrollInsets.Position],
    checkRoutes: Bool
  ) {}
  func prepareBarReveal(
    _ route: UInt32, _ reader: UIScrollView?, _ writes: ScrollPositionWrites,
    _ positions: inout [UInt32: ViewportScrollInsets.Position]
  ) -> Bool {
    guard let reader, snapshot?.chromes[route]?.bar == 1 else { return false }
    scrollInsets.prepared.append(reader)
    return true
  }
}

private final class RevealNavigation: UINavigationController {
  var transition: BackTransition?
  override var transitionCoordinator: UIViewControllerTransitionCoordinator? { transition }
  var reveals: [Bool] = []
  var onReveal: (() -> Void)?
  override func setNavigationBarHidden(_ hidden: Bool, animated: Bool) {
    if !hidden {
      onReveal?()
      reveals.append(animated && UIView.areAnimationsEnabled)
    }
    super.setNavigationBarHidden(hidden, animated: false)
  }
}

@MainActor
func checkBarPublication(_ check: (Bool, String) -> Void) {
  let window = UIWindow(frame: CGRect(x: 0, y: 0, width: 390, height: 844))
  let host = SessionView(frame: window.bounds)
  let root = UIViewController()
  root.view = host
  window.rootViewController = root
  window.isHidden = false
  defer { window.isHidden = true }

  let page = UIViewController()
  let nav = RevealNavigation(rootViewController: page)
  root.addChild(nav)
  host.addSubview(nav.view)
  nav.didMove(toParent: root)
  nav.view.frame = host.bounds
  let list = UIScrollView(frame: page.view.bounds)
  list.contentSize.height = 1800
  list.contentInsetAdjustmentBehavior = .never
  page.view.addSubview(list)
  let scene = Snapshot()
  host.snapshot = scene
  let home = ExactSceneEntry(visit: 1, node: 20, outlet: 1)
  scene.entries = [home, .init(visit: 2, node: 30, outlet: 1, column: 1)]
  host.controllers[1] = page
  host.navigation[1] = nav
  host.views[11] = list
  host.scrollInsets.routes[11] = 20
  window.layoutIfNeeded()
  var revision: UInt64 = 1
  func publish(
    _ hidden: Bool, entries: [ExactSceneEntry] = [], covered: Bool = false, large: Bool = false,
    scroll: UInt32 = 11, writes: [ExactSceneScrollPosition] = [],
    bindings: [ExactSceneNativeViewData] = [], removed: [UInt32] = []
  ) {
    let update = SceneRevision()
    update.header = .init(revision: revision, whole: 0, roots: 0)
    if scene.nodes[home.node] != nil {
      update.header.roots = 1
      update.children = [home.node]
    }
    revision += 1
    update.chrome = [.init(node: 20, bar: hidden ? 2 : 1, large: large ? 1 : 0, scroll: scroll)]
    update.scroll_positions = writes
    update.native_views = bindings
    update.removals = removed.map {
      .init(table: SceneTable.nativeviewdata.rawValue, key: UInt64($0))
    }
    update.entries = entries
    update.nextCoveredRoutes = covered ? [20] : []
    _ = try! host.apply(update)
    check(nav.isNavigationBarHidden == hidden, "page bar visibility")
  }
  func reset() {
    publish(true)
    host.scrollInsets.prepared.removeAll()
    nav.reveals.removeAll()
    list.contentOffset = .zero
  }
  func expect(_ animate: Bool, _ message: String) {
    check(nav.reveals == [animate], message)
    check(host.scrollInsets.prepared == (animate ? [list] : []), "wrong reveal owner: " + message)
  }
  reset()
  publish(false)
  publish(false)
  expect(true, "expected one reveal for a retained page")
  let retired = UIView()
  page.view.addSubview(retired)
  scene.nodes[22] = .init(node: 22, generation: 7)
  host.views[22] = retired
  let deletion = SceneRevision()
  deletion.header = .init(revision: revision, whole: 0, roots: 0)
  revision += 1
  deletion.removals = [.init(table: SceneTable.node.rawValue, key: (7 << 32) | 22)]
  _ = try! host.apply(deletion)
  check(
    scene.nodes[22] == nil && host.views[22] == nil && retired.superview == nil,
    "a packed node removal left its view mounted")
  reset()
  publish(false, entries: [.init(visit: 4, node: 40, outlet: 1, column: 1)])
  expect(true, "another column blocked the page reveal")
  reset()
  UIView.performWithoutAnimation { publish(false) }
  expect(false, "a disabled animation started a reveal")
  reset()
  publish(false, covered: true)
  expect(false, "a covered page animated its bar")
  reset()
  scene.hasModal = true
  publish(false)
  expect(false, "a presenting modal let the page animate")
  scene.hasModal = false
  reset()
  host.dialogQueued = true
  publish(false)
  expect(false, "a queued dialog let the page animate")
  host.dialogQueued = false
  reset()
  host.viewportCover = false
  publish(false)
  expect(false, "a changing viewport joined the bar reveal")
  host.viewportCover = true
  let refresh = UIRefreshControl()
  list.refreshControl = refresh
  for missing in [false, true] {
    reset()
    if missing { scene.chromes[20] = nil }
    refresh.beginRefreshing()
    list.contentOffset.y = -list.adjustedContentInset.top
    check(refresh.isRefreshing, "refresh must start before the reveal")
    host.onProjection = { _ in
      refresh.endRefreshing()
      list.contentOffset.y = -list.adjustedContentInset.top
    }
    publish(false)
    check(!refresh.isRefreshing, "refresh must finish during publication")
    expect(
      false,
      missing
        ? "a first bar animated during refresh completion"
        : "a finishing refresh joined the bar reveal")
    host.onProjection = nil
  }
  if #available(iOS 27.0, *) {
    reset()
    var applied = false
    nav.onReveal = {
      applied = page.navigationItem.navigationBarMinimization.minimizationBehavior == .never
    }
    var defaults = page.navigationItem.navigationBarMinimization
    defaults.restorationBehavior = .atScrollEdge
    page.navigationItem.navigationBarMinimization = defaults
    let route = ExactSceneNativeViewData(
      node: 20,
      payload: "navigation-bar\0"
        + #"{"bar-minimization":"never","safe-area-adjustment":"disabled"}"#)
    publish(false, bindings: [route])
    check(applied, "the page revealed before its bar settings applied")
    nav.onReveal = nil
    publish(false, entries: [.init(visit: 6, node: 60, outlet: 1, column: 1)], removed: [20])
    check(
      page.navigationItem.navigationBarMinimization == defaults,
      "removing the route hatch kept a stale bar setting")
    publish(false, bindings: [route], removed: [20])
    check(
      page.navigationItem.navigationBarMinimization.minimizationBehavior == .never,
      "a route removal overrode its replacement")
  } else {
    print("ROUTE_BAR_REQUIRES_IOS_27")
  }
  if #available(iOS 27.1, *) {
    reset()
    let pair = UIView(frame: page.view.bounds)
    page.view.addSubview(pair)
    host.views[15] = pair
    let secondary = UIScrollView(frame: page.view.bounds)
    secondary.contentSize.height = 1800
    secondary.contentInsetAdjustmentBehavior = .never
    host.views[12] = secondary
    host.scrollInsets.routes[12] = 20
    scene.parents[15] = 20
    scene.kids[15] = [11, 12]
    for id: UInt32 in [11, 12] {
      scene.nodes[id] = .init(node: id, width: 195, height: 844)
      scene.parents[id] = 15
    }
    func panes(_ data: String, at node: UInt32 = 15) -> ExactSceneNativeViewData {
      .init(node: node, payload: "arranged-panes\0" + data)
    }
    let split = #"{"pane-layout":"horizontal"}"#
    publish(false, bindings: [panes(split)])
    expect(false, "a new arrangement animated the old reader")
    check(
      arrangedParent(host, 11) === list.superview && list.superview != nil, "primary pane mount")
    check(
      arrangedParent(host, 12) === secondary.superview && secondary.superview != nil,
      "secondary pane mount")
    scene.kids[15] = [11]
    reset()
    check(arrangedParent(host, 11) == nil, "an incomplete pair kept its pane controller")
    scene.kids[15] = [11, 12]
    publish(false)
    check(
      arrangedParent(host, 11) === list.superview
        && arrangedParent(host, 12) === secondary.superview
        && arrangedParent(host, 11) != nil, "unchanged binding lost the returning panes")
    expect(false, "the bar animated during pane recovery")
    reset()
    scene.parents[16] = 40
    scene.parents[17] = 20
    let sibling = UIViewController()
    host.controllers[4] = sibling
    host.views[16] = sibling.view
    scene.kids[16] = [18, 19]
    for id: UInt32 in [18, 19] {
      scene.nodes[id] = .init(node: id, width: 195, height: 844)
      scene.parents[id] = 16
      host.views[id] = UIScrollView()
    }
    publish(false, bindings: [panes(split, at: 16), .init(node: 17, payload: "other\0{}")])
    expect(true, "a sibling arrangement blocked the page reveal")
    check(arrangedParent(host, 18) != nil, "sibling pane did not mount")
    reset()
    publish(false, removed: [16])
    expect(true, "a sibling teardown blocked the page reveal")
    check(arrangedParent(host, 18) == nil, "sibling pane did not unmount")
    reset()
    let prior = arrangedParent(host, 11)
    scene.kids[15] = [12, 11]
    publish(false)
    expect(false, "the bar animated across replacement panes")
    check(arrangedParent(host, 11) !== prior, "the swapped reader kept its old pane")
    reset()
    publish(false, removed: [15])
    expect(false, "the bar animated during pane teardown")
    check(arrangedParent(host, 11) == nil && list.superview === pair, "CSS reader remount")
    scene.kids[15] = [11]
    publish(true, bindings: [panes(split)])
    publish(true, removed: [15])
    scene.kids[15] = [11, 12]
    reset()
    check(arrangedParent(host, 11) == nil, "a removed binding retried its panes")
    publish(true, bindings: [panes(split)])
    reset()
    publish(false, bindings: [panes(#"{"pane-layout":"overlay"}"#)])
    expect(false, "the bar animated during a pane overlay change")
    let primary = panes(
      #"{"pane-layout":"horizontal","title-display":"inline","content-scroll":"primary"}"#)
    publish(true, scroll: 0, bindings: [primary])
    check(
      arrangementOwnsBar(host, page) && page.contentScrollView(for: .top) === list,
      "pane nomination")
    reset()
    publish(false, scroll: 0)
    expect(false, "an arranged bar animated the outgoing reader")
    reset()
    refresh.beginRefreshing()
    check(refresh.isRefreshing, "primary pane did not start refreshing")
    host.onProjection = { _ in
      refresh.endRefreshing()
      list.contentOffset.y = -list.adjustedContentInset.top
    }
    var incomingSelected = false
    secondary.contentInsetAdjustmentBehavior = .automatic
    secondary.contentInset.top = 24
    nav.onReveal = { incomingSelected = page.contentScrollView(for: .top) === secondary }
    let next = panes(
      #"{"pane-layout":"horizontal","title-display":"inline","content-scroll":"secondary"}"#)
    publish(
      false, scroll: 0, writes: [.init(node: 12, axes: 2, left: 0, top: 160)], bindings: [next])
    expect(false, "a pane switch animated the outgoing reader")
    check(incomingSelected, "the bar revealed before selecting the incoming pane")
    check(
      !refresh.isRefreshing && page.contentScrollView(for: .top) === secondary, "pane selection")
    check(
      abs(secondary.contentOffset.y + secondary.adjustedContentInset.top - 160) < 0.5,
      "the incoming pane lost its vertical write")
    nav.onReveal = nil
    host.onProjection = nil
    let second = UIView(frame: page.view.bounds)
    page.view.addSubview(second)
    host.views[16] = second
    scene.parents[16] = 20
    let other = panes(
      #"{"pane-layout":"vertical","title-display":"large","content-scroll":"secondary","bar-minimization":"on-scroll-down"}"#,
      at: 16)
    reset()
    publish(false, scroll: 0, bindings: [other], removed: [15])
    check(
      page.contentScrollView(for: .top) === host.views[19]
        && page.navigationItem.largeTitleDisplayMode == .always,
      "outgoing panes cleared the new bar owner")
    publish(false, entries: [.init(visit: 5, node: 50, outlet: 1, column: 1)], scroll: 0)
    check(
      page.navigationItem.navigationBarMinimization.minimizationBehavior == .onScrollDown,
      "a sibling push replaced the pane settings")
    check(
      page.navigationItem.navigationBarMinimization.safeAreaAdjustment == .disabled,
      "a pane lost the route safe area")
    let automatic = panes(
      #"{"pane-layout":"vertical","title-display":"large","content-scroll":"secondary","bar-minimization":"automatic","safe-area-adjustment":"automatic"}"#,
      at: 16)
    publish(false, scroll: 0, bindings: [automatic])
    let explicit = page.navigationItem.navigationBarMinimization
    check(
      explicit.minimizationBehavior == .automatic && explicit.safeAreaAdjustment == .automatic,
      "an explicit pane setting inherited the route")
    let adjustment = panes(
      #"{"pane-layout":"vertical","title-display":"large","content-scroll":"secondary","safe-area-adjustment":"enabled"}"#,
      at: 16)
    publish(false, scroll: 0, bindings: [adjustment])
    let partial = page.navigationItem.navigationBarMinimization
    check(
      partial.minimizationBehavior == .never && partial.safeAreaAdjustment == .enabled,
      "a pane lost the route minimization")
    publish(
      false, scroll: 0,
      bindings: [
        panes(
          #"{"pane-layout":"vertical","title-display":"large","content-scroll":"secondary"}"#,
          at: 16)
      ])
    check(
      page.navigationItem.navigationBarMinimization.minimizationBehavior == .never,
      "clearing the pane override lost the route settings")
    reset()
    publish(false, scroll: 0, bindings: [primary], removed: [16])
    check(
      page.contentScrollView(for: .top) === list
        && page.navigationItem.largeTitleDisplayMode == .never,
      "returning panes lost their bar owner")
    let route = ExactSceneNativeViewData(
      node: 20, payload: "navigation-bar\0" + #"{"bar-minimization":"on-scroll-up"}"#)
    reset()
    publish(false, bindings: [route], removed: [15])
    check(
      page.navigationItem.navigationBarMinimization.minimizationBehavior == .onScrollUp,
      "retiring panes restored stale route settings")
    publish(false, scroll: 0, bindings: [adjustment])
    let retained = ExactSceneNativeViewData(
      node: 20, payload: "navigation-bar\0" + #"{"bar-minimization":"never"}"#)
    publish(false, scroll: 0, bindings: [retained])
    publish(false, removed: [16])
    check(
      page.navigationItem.navigationBarMinimization.minimizationBehavior == .never,
      "a later pane teardown lost the updated route")
    publish(false, scroll: 0, bindings: [adjustment])
    publish(false, scroll: 0, removed: [20])
    let inherited = page.navigationItem.navigationBarMinimization
    check(
      inherited.minimizationBehavior == .automatic && inherited.safeAreaAdjustment == .enabled,
      "the pane kept a removed route setting")
    publish(false, removed: [16])
    let released = page.navigationItem.navigationBarMinimization
    check(
      released.minimizationBehavior == .automatic && released.safeAreaAdjustment == .automatic
        && released.restorationBehavior == .atScrollEdge,
      "pane teardown resurrected a removed route")
    second.removeFromSuperview()
    closeArrangements(host)
    host.views[15] = nil
    host.views[12] = nil
    host.scrollInsets.routes[12] = nil
    pair.removeFromSuperview()
    page.view.addSubview(list)
    list.frame = page.view.bounds
  } else {
    print("BAR_REVEAL_REQUIRES_IOS_27_1")
  }
  list.refreshControl = nil
  reset()
  publish(false, large: true)
  expect(true, "a large title without search lost its reveal")
  reset()
  page.navigationItem.searchController = UISearchController()
  publish(false, large: true)
  expect(false, "a large search title joined the bar reveal")
  page.navigationItem.searchController = nil
  reset()
  nav.view.isHidden = true
  publish(false)
  expect(false, "a hidden stack animated its bar")
  nav.view.isHidden = false
  reset()
  list.contentOffset.y = 60
  publish(false)
  expect(false, "a bar reveal displaced a reader")
  reset()
  let old = ExactSceneEntry(visit: 3, node: 30, outlet: 1)
  scene.entries.append(old)
  publish(false, entries: [home])
  expect(false, "a returning visit joined the page reveal")
  reset()
  nav.transition = BackTransition(from: UIViewController(), to: page, interactive: true)
  publish(false)
  expect(false, "the page joined a pending transition")
  nav.transition = nil

  host.navigation[1] = nil
  host.detail = nav
  scene.entries = [
    .init(visit: 5, node: 50, outlet: 1), .init(visit: 1, node: 20, outlet: 1, column: 1),
  ]
  reset()
  host.searchCover = [20]
  publish(false)
  expect(false, "the detail behind search results animated its bar")
  reset()
  host.searchCover = [50]
  publish(false)
  expect(true, "a different search cover blocked the detail")

  if #available(iOS 27.1, *) {
    host.searchCover = nil
    host.detail = nil
    host.navigation[1] = nav
    scene.entries = [home]
    let pair = ExactSceneNativeViewData(
      node: 70,
      payload: "arranged-panes\0"
        + #"{"pane-layout":"horizontal","title-display":"inline","content-scroll":"secondary","safe-area-adjustment":"enabled"}"#
    )
    let route = ExactSceneNativeViewData(
      node: 20, payload: "navigation-bar\0" + #"{"bar-minimization":"never"}"#)
    func recover(_ bindings: [ExactSceneNativeViewData]) {
      let update = SceneRevision()
      update.header = .init(revision: revision, whole: 1, roots: 1)
      revision += 1
      update.entries = [home]
      update.children = [20, 80, 70, 81, 82, 71, 72]
      update.nodeChildren = [20: [80, 70], 80: [81, 82], 70: [71, 72]]
      update.nodes = [
        .init(node: 20, children_offset: 1, children_count: 2, width: 390, height: 844),
        .init(node: 80, children_offset: 3, children_count: 2, width: 390, height: 422),
        .init(node: 81, flags: SceneFlag.scrolls, width: 195, height: 422),
        .init(node: 82, flags: SceneFlag.scrolls, width: 195, height: 422),
        .init(node: 70, children_offset: 5, children_count: 2, y: 422, width: 390, height: 422),
        .init(node: 71, flags: SceneFlag.scrolls, width: 195, height: 422),
        .init(node: 72, flags: SceneFlag.scrolls, width: 195, height: 422),
      ]
      update.native_views = bindings
      update.chrome = [.init(node: 20)]
      _ = try! host.apply(update)
    }
    recover([route, pair])
    let reader = host.views[72]
    check(
      reader != nil && page.contentScrollView(for: .top) === reader
        && page.navigationItem.navigationBarMinimization.minimizationBehavior == .never,
      "the recovery fixture did not install the route and its pane")
    recover([pair])
    let inherited = page.navigationItem.navigationBarMinimization
    check(
      page.contentScrollView(for: .top) === reader && inherited.minimizationBehavior == .automatic
        && inherited.safeAreaAdjustment == .enabled,
      "a whole revision kept the omitted route setting under a pane")
    publish(false, scroll: 0, removed: [70])
    let released = page.navigationItem.navigationBarMinimization
    check(
      released.minimizationBehavior == .automatic && released.safeAreaAdjustment == .automatic
        && released.restorationBehavior == .atScrollEdge,
      "pane release restored a route omitted by recovery")
    let first = ExactSceneNativeViewData(
      node: 80,
      payload: "arranged-panes\0"
        + #"{"pane-layout":"horizontal","title-display":"large","content-scroll":"primary","bar-minimization":"on-scroll-down"}"#
    )
    recover([route, first])
    publish(false, scroll: 0, bindings: [pair])
    check(
      page.contentScrollView(for: .top) === host.views[81]
        && page.navigationItem.largeTitleDisplayMode == .always
        && page.navigationItem.navigationBarMinimization.minimizationBehavior == .onScrollDown,
      "the first titled arrangement lost the shared bar")
    publish(false, scroll: 0, removed: [80])
    check(
      page.contentScrollView(for: .top) === reader
        && page.navigationItem.largeTitleDisplayMode == .never
        && page.navigationItem.navigationBarMinimization.minimizationBehavior == .never,
      "the surviving arrangement did not inherit the bar and route settings")
    publish(false, scroll: 0, bindings: [first])
    check(
      page.contentScrollView(for: .top) === host.views[81],
      "the returning first pane did not reclaim the bar")
    publish(false, scroll: 0, removed: [70, 80])
    let baseline = page.navigationItem.navigationBarMinimization
    check(
      baseline.minimizationBehavior == .never && baseline.safeAreaAdjustment == .automatic,
      "a shared bar leaked an outgoing override into the route")
    recover([route, pair])
    publish(false, scroll: 0, bindings: [.init(node: 20, payload: "other\0{}")])
    check(
      page.navigationItem.navigationBarMinimization.minimizationBehavior == .automatic,
      "a replacement hatch inherited the previous route settings")
    recover([route, pair])
    let retag = SceneRevision()
    retag.header = .init(revision: revision, whole: 0, roots: 1)
    revision += 1
    retag.entries = [.init(visit: 1, node: 90, outlet: 1)]
    retag.nodes = [.init(node: 90, children_offset: 1, children_count: 2, width: 390, height: 844)]
    retag.children = [90, 80, 70]
    retag.nodeChildren = [90: [80, 70]]
    retag.chrome = [.init(node: 90)]
    retag.removals = [
      .init(table: SceneTable.node.rawValue, key: (1 << 32) | 20),
      .init(table: SceneTable.chrome.rawValue, key: 20),
      .init(table: SceneTable.nativeviewdata.rawValue, key: 20),
    ]
    _ = try! host.apply(retag)
    let rebound = page.navigationItem.navigationBarMinimization
    check(
      page.contentScrollView(for: .top) === reader && rebound.minimizationBehavior == .automatic
        && rebound.safeAreaAdjustment == .enabled,
      "a retained visit kept bar settings from its previous root")
    recover([])
    var custom = page.navigationItem.navigationBarMinimization
    custom.safeAreaAdjustment = .disabled
    page.navigationItem.navigationBarMinimization = custom
    recover([])
    check(
      page.navigationItem.navigationBarMinimization == custom,
      "recovery reset a navigation item without a route binding")
    closeArrangements(host)
  }
}
