@MainActor private final class SnapSelection {
  static let key = unsafeBitCast(SnapSelection.self, to: UnsafeRawPointer.self)
  let owner: UInt32
  let generation: UInt32
  // A shelf can mount empty. Only its first targets establish the initial selection.
  static let empty = "0,0,0,0"
  var elements: String?

  init(_ node: ExactSceneNode, _ elements: String) {
    owner = node.node
    generation = node.generation
    self.elements = elements == Self.empty ? nil : elements
  }
}

@MainActor private func snapElements(
  _ host: SessionView, _ scene: Snapshot, _ node: ExactSceneNode
) -> String? {
  let id = node.node
  guard let port: ExactSceneSnapPort = scene.row(id, .snapport),
    let rest = snapRest(host, scene, id, liveOffset: true)
  else { return nil }
  func axis(_ vertical: Bool) -> String {
    let rtl = node.flags & SceneFlag.layoutRtl != 0
    guard let target = scene.snapAreas.element(id, port, vertical, rest, rtl: rtl),
      let generation = scene.node(target)?.generation
    else { return "0,0" }
    return "\(target),\(generation)"
  }
  return "\(axis(true)),\(axis(false))"
}

// Scroll offsets have one reporting axis. A snap target can change on either axis.
@MainActor func snapsAlong(_ scene: Snapshot, _ id: UInt32, _ across: Bool) -> Bool {
  guard let extent: ExactSceneScrollExtent = scene.row(id, .scrollextent),
    extent.scroll_events & 2 != 0,
    let port: ExactSceneSnapPort = scene.row(id, .snapport)
  else { return false }
  return port.axes & (across ? 1 : 2) != 0
}

@MainActor func noteSnapStarts(_ host: SessionView, _ scene: Snapshot, _ revision: Revision) {
  var owners = Set(revision.snapports.lazy.map(\.node))
  owners.formUnion(revision.snapareas.lazy.map(\.owner))
  for id in owners {
    guard let view = host.views[id], let node = scene.node(id),
      let extent: ExactSceneScrollExtent = scene.row(id, .scrollextent),
      extent.scroll_events & 2 != 0
    else { continue }
    if let last = objc_getAssociatedObject(view, SnapSelection.key) as? SnapSelection,
      last.owner == id, last.generation == node.generation, last.elements != nil
    {
      continue
    }
    guard let value = snapElements(host, scene, node) else { continue }
    objc_setAssociatedObject(
      view, SnapSelection.key, SnapSelection(node, value), .OBJC_ASSOCIATION_RETAIN_NONATOMIC)
  }
}

@MainActor func reportSnapChange(_ host: SessionView, _ target: ExactSceneTarget) {
  guard let scene = host.snapshot, scene.header.revision == target.revision,
    let view = host.views[target.node],
    let last = objc_getAssociatedObject(view, SnapSelection.key) as? SnapSelection,
    last.owner == target.node, last.generation == target.generation,
    let node = scene.node(target.node), node.generation == target.generation,
    let now = snapElements(host, scene, node),
    now != (last.elements ?? SnapSelection.empty)
  else { return }
  if postSnapChange(host, scene, target, now) { last.elements = now }
}
