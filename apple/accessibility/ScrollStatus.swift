extension SessionView: UIScrollViewAccessibilityDelegate {
  func accessibilityScrollStatus(for scrollView: UIScrollView) -> String? {
    guard let id = UInt32(exactly: scrollView.tag), views[id] === scrollView,
      let scene = snapshot, let node = scene.node(id),
      let port: ExactSceneSnapPort = scene.row(id, .snapport),
      let rest = snapRest(self, scene, id, liveOffset: true)
    else { return nil }

    // UIKit can ask before the app receives scrollsnapchange.
    let rtl = node.flags & SceneFlag.layoutRtl != 0
    for vertical in [true, false] {
      guard let target = scene.snapAreas.element(id, port, vertical, rest, rtl: rtl),
        scene.role(target) == .status, accessState(target) & SceneState.liveOff != 0,
        accessReachable(target, in: scene, covered: nil, within: id)
      else { continue }
      let name = scene.name(target)
      let status = name.isEmpty ? scene.text(target) : name
      if !status.isEmpty { return status }
    }
    return nil
  }
}
