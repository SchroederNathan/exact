import UIKit

// The fold probe checks the inset math. Here the boundary records the reader
// selected by Chrome before UIKit starts the transition.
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
@MainActor func hasActiveDialog(_ host: SessionView, _ scene: Snapshot) -> Bool {
  host.dialogOpening
}
@MainActor func arrangementOwnsBar(_ host: SessionView, _ page: UIViewController) -> Bool {
  host.arrangedPage === page
}
@MainActor func syncArrangements(_ host: SessionView, _ revision: Revision) {
  host.selectPane?()
}

extension SessionView {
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
  override func setNavigationBarHidden(_ hidden: Bool, animated: Bool) {
    if !hidden { reveals.append(animated && UIView.areAnimationsEnabled) }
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
    scroll: UInt32 = 11, writes: [ExactSceneScrollPosition] = []
  ) {
    let update = SceneRevision()
    update.header = .init(revision: revision, whole: 0, roots: 0)
    revision += 1
    update.chrome = [.init(node: 20, bar: hidden ? 2 : 1, large: large ? 1 : 0, scroll: scroll)]
    update.scroll_positions = writes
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
  host.dialogOpening = true
  publish(false)
  expect(false, "an incoming dialog let the page animate")
  host.dialogOpening = false
  reset()
  host.viewportCover = false
  publish(false)
  expect(false, "a changing viewport joined the bar reveal")
  host.viewportCover = true
  reset()
  let refresh = UIRefreshControl()
  list.refreshControl = refresh
  refresh.beginRefreshing()
  list.contentOffset.y = -list.adjustedContentInset.top
  check(refresh.isRefreshing, "refresh must start before the reveal")
  host.onProjection = { _ in
    refresh.endRefreshing()
    list.contentOffset.y = -list.adjustedContentInset.top
  }
  publish(false)
  check(!refresh.isRefreshing, "refresh must finish during publication")
  expect(false, "a finishing refresh joined the bar reveal")
  host.onProjection = nil
  reset()
  let secondary = UIScrollView(frame: page.view.bounds)
  secondary.contentSize.height = 1800
  secondary.contentInsetAdjustmentBehavior = .never
  page.view.addSubview(secondary)
  host.views[12] = secondary
  host.scrollInsets.routes[12] = 20
  host.arrangedPage = page
  page.setContentScrollView(list, for: .top)
  refresh.beginRefreshing()
  check(refresh.isRefreshing, "primary pane did not start refreshing")
  host.onProjection = { _ in
    refresh.endRefreshing()
    list.contentOffset.y = -list.adjustedContentInset.top
  }
  var retainedPrimary = false
  host.selectPane = {
    retainedPrimary = page.contentScrollView(for: .top) === list
    page.setContentScrollView(secondary, for: .top)
  }
  publish(false, scroll: 0, writes: [.init(node: 12, axes: 2, left: 0, top: 160)])
  expect(false, "an arranged bar animated the outgoing reader")
  check(retainedPrimary, "chrome took the pane's reader")
  check(!refresh.isRefreshing && page.contentScrollView(for: .top) === secondary, "pane selection")
  check(secondary.contentOffset.y == 160, "the incoming pane lost its vertical write")
  host.onProjection = nil
  host.selectPane = nil
  host.arrangedPage = nil
  host.views[12] = nil
  host.scrollInsets.routes[12] = nil
  secondary.removeFromSuperview()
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
}
