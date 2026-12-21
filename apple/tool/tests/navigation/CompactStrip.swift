private final class ActiveRefresh: UIRefreshControl {
  override var isRefreshing: Bool { true }
}

extension FoldHostProbeMain {
  static func checkBarReveal() {
    let host = SessionView(frame: CGRect(x: 0, y: 0, width: 390, height: 844))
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
    func reveal() -> Bool { host.prepareBarReveal(73, list, idle) }
    check(!reveal(), "a newly mounted reader joined a bar reveal")
    host.scrollInsets.mounted[11] = nil
    check(!host.prepareBarReveal(74, list, idle), "a different page changed the reader")
    list.isHidden = true
    check(!reveal(), "a hidden reader joined a bar reveal")
    list.isHidden = false
    list.removeFromSuperview()
    check(!reveal(), "a detached reader joined a bar reveal")
    page.addSubview(list)
    for motion in [ResizingStrip.Motion.tracking, .dragging, .decelerating] {
      list.motion = motion
      check(!reveal(), "a bar reveal took a moving reader")
    }
    list.motion = .idle
    list.refreshControl = ActiveRefresh()
    check(!reveal(), "a bar reveal took over a refresh")
    list.refreshControl = nil
    list.contentOffset.y = 60
    check(!reveal(), "a bar reveal moved an interior reader")
    list.contentOffset.y = -16
    host.policy = .init(mode: .never)
    check(!reveal(), "a bar reveal overrode authored adjustment")
    host.scrollInsets.applied[11] = .init(policy: host.policy)
    host.policy = nil
    check(!reveal(), "a bar reveal took over a policy change")
    host.scrollInsets.applied[11] = nil
    let row = ExactSceneScrollPosition(node: 11, axes: 2, left: 0, top: 81)
    let written = ScrollPositionWrites(Revision(scroll_positions: [row]), scene)
    scene.position = row
    check(!host.prepareBarReveal(73, list, written), "a bar reveal took an authored position")
    check(list.contentInsetAdjustmentBehavior == .never, "a skipped reveal changed adjustment")
    let repeated = ScrollPositionWrites(Revision(scroll_positions: [row]), scene)
    check(host.prepareBarReveal(73, list, repeated), "a repeated position blocked a bar reveal")
    check(list.contentInsetAdjustmentBehavior == .automatic, "bar reveal missed native adjustment")
    check(!reveal() && list.contentOffset.y == -16, "a repeated reveal moved the reader")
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
