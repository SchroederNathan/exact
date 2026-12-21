@MainActor func coveredArrangementRoots(_ host: SessionView) -> Set<UInt32>? {
  host.snapshot?.arrangedCover
}

private final class ActiveRefresh: UIRefreshControl {
  override var isRefreshing: Bool { true }
}

// UIKit may publish the new inset before moving the scroll origin.
private final class RevealingList: UIScrollView {
  override var safeAreaInsets: UIEdgeInsets { .init(top: 44, left: 0, bottom: 0, right: 0) }
  override var adjustedContentInset: UIEdgeInsets {
    var result = contentInset
    if contentInsetAdjustmentBehavior == .automatic { result.top += safeAreaInsets.top }
    return result
  }
}

extension FoldHostProbeMain {
  private static func mountForReveal(_ host: SessionView) -> UIWindow {
    let window = UIWindow(frame: host.bounds)
    let controller = UIViewController()
    controller.view = host
    window.rootViewController = controller
    window.isHidden = false
    return window
  }

  static func checkBarReveal() {
    let host = SessionView(frame: CGRect(x: 0, y: 0, width: 390, height: 844))
    let window = mountForReveal(host)
    defer { window.isHidden = true }
    let page = SceneContent(frame: host.bounds)
    page.tag = 73
    host.addSubview(page)
    let list = ResizingStrip(frame: page.bounds)
    list.tag = 11
    list.contentSize = CGSize(width: 390, height: 1800)
    list.contentInsetAdjustmentBehavior = .never
    list.contentInset.top = 16
    list.contentOffset.y = -16
    page.addSubview(list)
    host.views[11] = list
    host.locateScrollInset(11, under: page)
    host.scrollInsets.cover = true
    let scene = Snapshot()
    let idle = ScrollPositionWrites(Revision(), scene)
    var positions: [UInt32: ViewportScrollInsets.Position] = [:]
    func reveal(_ writes: ScrollPositionWrites? = nil) -> Bool {
      host.prepareBarReveal(73, list, writes ?? idle, &positions)
    }
    check(!reveal(), "a newly mounted reader joined a bar reveal")
    host.scrollInsets.mounted[11] = nil
    check(!host.prepareBarReveal(74, list, idle, &positions), "a different page changed the reader")
    host.scrollInsets.cover = false
    check(!reveal(), "an uncovered list joined the reveal")
    host.scrollInsets.cover = true
    list.isHidden = true
    check(!reveal(), "a hidden reader joined a bar reveal")
    list.isHidden = false
    page.isHidden = true
    check(!reveal(), "a hidden ancestor joined a bar reveal")
    page.isHidden = false
    host.snapshot?.covered = 11
    check(!reveal(), "an incoming cover let a reader animate")
    host.snapshot?.covered = nil
    host.snapshot?.arrangedCover = [11]
    check(!reveal(), "a covered arrangement reader joined the reveal")
    let lower = UIScrollView(frame: page.bounds)
    let upper = UIScrollView(frame: page.bounds)
    host.views[13] = lower
    host.views[14] = upper
    page.addSubview(lower)
    page.addSubview(upper)
    let container = UIView(frame: lower.bounds)
    lower.addSubview(container)
    container.addSubview(list)
    host.snapshot?.arrangedCover = [13]
    check(!reveal(), "a nested reader behind a pane joined the reveal")
    upper.addSubview(list)
    check(reveal(), "a covered sibling blocked an exposed reader")
    page.addSubview(list)
    list.contentInsetAdjustmentBehavior = .never
    list.contentOffset.y = -16
    positions.removeAll()
    host.views[13] = nil
    host.views[14] = nil
    lower.removeFromSuperview()
    upper.removeFromSuperview()
    host.snapshot?.arrangedCover = nil
    list.removeFromSuperview()
    check(!reveal(), "a detached reader joined a bar reveal")
    let other = SceneContent(frame: page.frame)
    other.tag = 74
    host.addSubview(other)
    other.addSubview(list)
    check(!reveal(), "the old page took a reparented reader")
    page.addSubview(list)
    list.tag = 12
    check(!reveal(), "the new generation used the old reader")
    list.tag = 11
    for motion in [ResizingStrip.Motion.tracking, .dragging, .decelerating] {
      list.motion = motion
      check(!reveal(), "a bar reveal took a moving reader")
    }
    list.motion = .idle
    list.refreshControl = ActiveRefresh()
    check(!reveal(), "a bar reveal took over a refresh")
    list.refreshControl = nil
    host.snapshot?.refreshing = .init(node: 11, flags: 3)
    check(!reveal(), "a bar reveal ran ahead of a pending refresh")
    host.snapshot?.refreshing?.flags = 2
    list.contentOffset.y = 60
    check(!reveal(), "a bar reveal moved an interior reader")
    list.contentOffset.y = -18
    check(!reveal(), "a bar reveal interrupted an elastic pull")
    list.contentOffset.y = -16
    host.scrollInsets.applied[11] = .init(content: list.contentInset)
    check(!reveal(), "a bar reveal doubled existing top clearance")
    host.scrollInsets.applied[11] = nil
    host.policy = .init(content: list.contentInset)
    check(!reveal(), "a bar reveal overrode an incoming margin")
    host.policy = .init(mode: .never)
    check(!reveal(), "a bar reveal overrode authored adjustment")
    host.scrollInsets.applied[11] = .init(policy: host.policy)
    host.policy = nil
    check(!reveal(), "a bar reveal took over a policy change")
    host.scrollInsets.applied[11] = nil
    let row = ExactSceneScrollPosition(node: 11, axes: 2, left: 0, top: 81)
    let written = ScrollPositionWrites(Revision(scroll_positions: [row]), scene)
    scene.position = row
    check(!reveal(written), "a bar reveal took an authored position")
    check(list.contentInsetAdjustmentBehavior == .never, "a skipped reveal changed adjustment")
    let repeated = ScrollPositionWrites(Revision(scroll_positions: [row]), scene)
    check(reveal(repeated), "a repeated position blocked a bar reveal")
    check(list.contentInsetAdjustmentBehavior == .automatic, "bar reveal missed native adjustment")
    let current = list.contentOffset
    check(!reveal() && list.contentOffset == current, "a repeated reveal moved the reader")
    for route: UInt32 in [73, 71] {
      for reports in [false, true] {
        reconcileReveal(route, reports)
      }
    }
  }

  private static func reconcileReveal(_ route: UInt32, _ reports: Bool) {
    let host = SessionView(frame: CGRect(x: 0, y: 0, width: 390, height: 844))
    let window = mountForReveal(host)
    defer { window.isHidden = true }
    let page = SceneContent(frame: host.bounds)
    page.tag = Int(route)
    host.addSubview(page)
    let list = RevealingList(frame: page.bounds)
    list.tag = 11
    list.contentSize = CGSize(width: 800, height: 1800)
    list.contentInsetAdjustmentBehavior = .never
    page.addSubview(list)
    host.views[11] = list
    host.locateScrollInset(11, under: page)
    host.snapshot?.header.revision = 9
    host.scrollInsets.cover = true
    host.scrollInsets.mounted[11] = nil
    host.reportsTerms = reports
    host.reportsPadding = reports
    let scene = Snapshot()
    let row = ExactSceneScrollPosition(node: 11, axes: 1, left: 54, top: 0)
    let writes = ScrollPositionWrites(Revision(scroll_positions: [row]), scene)
    scene.position = row
    var positions: [UInt32: ViewportScrollInsets.Position] = [:]
    func reveal() -> Bool { host.prepareBarReveal(route, list, writes, &positions) }
    if route == 71 {
      check(!reveal(), "a clear bar moved an unpadded list")
      if !reports { return }
      host.padding.top = 82
      host.scrollInsets.applied[11] = .init(
        padding: UIEdgeInsets(top: 82, left: 0, bottom: 0, right: 0))
    }
    list.contentOffset.y = 0.25
    check(reveal(), "a horizontal write blocked a resting reader")
    list.contentOffset.y = 0
    host.applyScrollInsets(cover: true, barChanges: [route], positions: positions)
    writes.apply(to: host)
    let expected: CGFloat = route == 71 ? 0 : -44
    check(list.contentOffset.y == expected, "a returning bar lost its top reader")
    check(list.contentOffset.x == 54, "a returning bar lost a horizontal write")
    host.applyScrollInsets(cover: true, barChanges: [])
    check(list.contentOffset.y == expected, "a repeated publication moved the reader")
  }

  static func checkEditorReveal() {
    let port = ViewportScroll(frame: CGRect(x: 0, y: 0, width: 466, height: 374))
    port.contentInsetAdjustmentBehavior = .never
    port.contentInset = UIEdgeInsets(top: 82, left: 0, bottom: 0, right: 84)
    port.contentSize = CGSize(width: 382, height: 800)
    port.contentOffset = CGPoint(x: 0, y: -82)
    let field = CGRect(x: 32, y: 93, width: 402, height: 22)
    port.scrollRectToVisible(field, animated: false)
    check(port.contentOffset.x == 0, "a stale field width shifted a fitting page")
    port.scrollRectToVisible(field.offsetBy(dx: -52, dy: 400), animated: false)
    check(port.contentOffset.x == 0 && port.contentOffset.y > 0, "vertical reveal lost its axis")
    port.contentSize.width = 700
    port.scrollRectToVisible(field, animated: false)
    check(port.contentOffset.x > 0, "a wide document lost horizontal reveal")
  }

  // The phone can show every card in landscape without any side inset.
  static func compactStrip() {
    checkEditorReveal()
    checkBarReveal()
    let host = SessionView(frame: CGRect(x: 0, y: 0, width: 375, height: 667))
    host.snapshot?.header.revision = 9
    let parent = UIScrollView(frame: host.bounds)
    let strip = ResizingStrip(frame: CGRect(x: 0, y: 0, width: 375, height: 140))
    host.addSubview(parent)
    parent.addSubview(strip)
    strip.contentSize = CGSize(width: 658, height: 140)
    host.views[12] = parent
    host.views[11] = strip
    host.locateScrollInset(12, under: host)
    host.locateScrollInset(11, under: parent)
    host.applyReportedInsets()
    func resize(_ width: CGFloat, _ expected: CGFloat) {
      strip.frame = strip.stripFrame(CGRect(x: 0, y: 0, width: width, height: 140))
      host.applyReportedInsets()
      let x = strip.contentOffset.x
      check(x == expected, "compact gallery at width \(width) expected \(expected), got \(x)")
      let writes = strip.originWrites
      host.applyReportedInsets()
      check(strip.originWrites == writes, "idle compact gallery moved")
    }
    for start in [CGFloat(0), 54, 283] {
      strip.contentOffset.x = start
      resize(667, 0)
      resize(648, min(10, start))
      resize(375, start)
    }
    // Without overflow the scene measures the last card without trailing padding.
    for width in [CGFloat(658), 700] {
      strip.contentOffset.x = 54
      strip.frame = strip.stripFrame(CGRect(x: 0, y: 0, width: 667, height: 140))
      strip.contentSize.width = 644
      host.applyReportedInsets()
      host.applyReportedInsets()
      strip.contentSize.width = width
      resize(375, width == 658 ? 54 : 0)
    }
    strip.contentSize.width = 658
    strip.contentOffset.x = 54
    resize(648, 10)
    strip.contentOffset.x = 4
    resize(667, 0)
    resize(375, 4)
    strip.contentOffset.x = 283
    resize(350, 308)
    resize(375, 283)
  }
}
