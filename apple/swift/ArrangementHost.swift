import ObjectiveC
import UIKit

private func applyControllerMinimum(_: some UIView, _: UInt32, _: UIViewController) -> Bool {
  false
}

@MainActor
func arrangementCapability(_ host: SessionView) -> UInt32 {
  if #available(iOS 27.1, *) { return 1 << 31 }
  return 0
}

@MainActor
func arrangedParent(_ host: SessionView, _ id: UInt32) -> UIView? {
  if #available(iOS 27.1, *) { return Arrangements.installed(host)?.roots[id]?.view }
  return nil
}

@MainActor
func coveredArrangementRoots(_ host: SessionView) -> Set<UInt32>? {
  if #available(iOS 27.1, *) { return Arrangements.installed(host)?.covered() }
  return nil
}

@MainActor
func closeArrangements(_ host: SessionView) {
  if #available(iOS 27.1, *) { Arrangements.installed(host)?.close(host) }
}

@MainActor
func arrangementOwnsBar(_ host: SessionView, _ controller: UIViewController) -> Bool {
  guard #available(iOS 27.1, *), let state = Arrangements.installed(host) else { return false }
  return state.pairs.values.contains { pair in
    guard pair.bar.settings?.title != nil, let owner = pair.controller.parent else { return false }
    return owner === controller || owner.navigationController === controller
  }
}

@MainActor
func syncArrangements(
  _ host: SessionView, _ revision: Revision, _ changes: inout Set<UInt32>, _ routeBars: () -> Void
) {
  guard #available(iOS 27.1, *), let scene = host.snapshot else { return routeBars() }
  Arrangements.sync(host, scene, revision, &changes, routeBars)
}

@available(iOS 27.1, *)
@MainActor
private final class Arrangements {
  private static let key = unsafeBitCast(Arrangements.self, to: UnsafeRawPointer.self)
  var roots: [UInt32: MeasuredPane] = [:]

  @MainActor
  final class Pair {
    let controller = UIArrangementViewController()
    let panes: [MeasuredPane]
    let bar = ArrangementBar()
    var ownerNode: UInt32 = 0

    init(_ panes: [MeasuredPane]) {
      self.panes = panes
      controller.setViewController(panes[0], for: .primary)
      controller.setViewController(panes[1], for: .secondary)
    }
  }
  var pairs: [UInt32: Pair] = [:]
  // Keep authored settings across missing children and temporary bar ownership changes.
  private var bindings: [UInt32: NavigationBarSettings] = [:]

  static func installed(_ host: SessionView) -> Arrangements? {
    objc_getAssociatedObject(host, key) as? Arrangements
  }

  func close(_ host: SessionView) {
    for pair in pairs.values {
      if let owner = pair.controller.parent { pair.bar.release(owner) }
      pair.controller.willMove(toParent: nil)
      pair.controller.view.removeFromSuperview()
      pair.controller.removeFromParent()
    }
    objc_setAssociatedObject(host, Self.key, nil, .OBJC_ASSOCIATION_RETAIN_NONATOMIC)
  }

  // UIKit can mark both placements hidden across an animated change.
  // Only suppress a pane when a mounted, opaque sibling covers it.
  func covered() -> Set<UInt32> {
    var hidden = Set<UInt32>()
    for pair in pairs.values {
      guard let container = pair.controller.viewIfLoaded, container.window != nil else { continue }
      func path(_ pane: MeasuredPane) -> [UIView] {
        guard let root = pane.viewIfLoaded, root.isDescendant(of: container) else { return [] }
        let views = sequence(first: root, next: \.superview).prefix { $0 !== container }
        return views.allSatisfy { !$0.isHidden && $0.alpha > 0.01 } ? Array(views) : []
      }
      let first = path(pair.panes[0])
      let second = path(pair.panes[1])
      if first.isEmpty { hidden.insert(pair.panes[0].node) }
      if second.isEmpty { hidden.insert(pair.panes[1].node) }
      guard let a = first.first, let b = second.first,
        let (left, right) = zip(first.reversed(), second.reversed()).first(where: { $0 !== $1 }),
        let siblings = left.superview?.subviews,
        let l = siblings.firstIndex(of: left), let r = siblings.firstIndex(of: right)
      else { continue }
      let inFront =
        left.layer.zPosition == right.layer.zPosition
        ? l > r : left.layer.zPosition > right.layer.zPosition
      let (upper, lower) = inFront ? (a, b) : (b, a)
      guard upper.isOpaque, upper.convert(upper.bounds, to: lower).contains(lower.bounds)
      else { continue }
      hidden.insert(pair.panes[inFront ? 1 : 0].node)
    }
    return hidden
  }

  static func sync(
    _ host: SessionView, _ scene: Snapshot, _ revision: Revision, _ changes: inout Set<UInt32>,
    _ routeBars: () -> Void
  ) {
    let current = installed(host)
    guard current != nil || !revision.native_views.isEmpty else { return routeBars() }
    let state = current ?? Arrangements()
    if current == nil {
      objc_setAssociatedObject(host, key, state, .OBJC_ASSOCIATION_RETAIN_NONATOMIC)
    }
    let changed = Set(revision.native_views.map(\.node))
    let routes = changed.union(revision.removedNodes(.nativeviewdata))
    var bars: [(Pair, NavigationBarSettings)] = []
    var claimed = Set<UInt64>()
    for id in changed { state.bindings[id] = readSettings(scene, id) }
    let candidates = Set(state.pairs.keys).union(state.bindings.keys)
    for id in candidates.sorted(by: { (scene.place($0) ?? .max) < (scene.place($1) ?? .max) }) {
      let pair = state.pairs[id]
      let binding: ExactSceneNativeViewData? = scene.row(id, .nativeviewdata)
      if binding == nil { state.bindings[id] = nil }
      let children = scene.children(id)
      guard var settings = state.bindings[id], let layout = settings.layout, children.count == 2,
        let first = scene.node(children[0]), let second = scene.node(children[1]),
        children.allSatisfy({ host.views[$0] is UIScrollView }),
        let entry = sequence(first: id, next: { UInt32(exactly: scene.parent($0)) })
          .lazy.compactMap({ host.entryByNode[$0] }).first,
        let owner = host.controllers[entry.visit],
        let (target, frame) = host.views[id].map({ ($0, $0.bounds) }) ?? host.placement(id)
      else {
        if let pair { state.remove(host, id, pair, &changes) }
        continue
      }
      if let pair,
        pair.controller.parent !== owner
          || !children.elementsEqual(pair.panes.map(\.node))
          || pair.panes[0].generation != first.generation
          || pair.panes[1].generation != second.generation
      {
        state.remove(host, id, pair, &changes)
      }
      if state.pairs[id] == nil || changed.contains(id) { changes.insert(entry.node) }
      if state.pairs[id] == nil {
        let pair = Pair([first, second].map { MeasuredPane(host, arrangedParent, root: $0) })
        state.pairs[id] = pair
        for pane in pair.panes { state.roots[pane.node] = pane }
        owner.addChild(pair.controller)
      }
      guard let pair = state.pairs[id] else { continue }
      let controller = pair.controller
      for pane in pair.panes where applyControllerMinimum(host, pane.node, pane) {
        pane.report()
      }
      let initial = pair.bar.settings == nil
      if controller.view.superview !== target { target.addSubview(controller.view) }
      if controller.view.frame != frame { controller.view.frame = frame }
      if layout != pair.bar.settings?.layout {
        let animated =
          !initial && controller.view.window != nil && !UIAccessibility.isReduceMotionEnabled
        switch layout {
        case "horizontal":
          controller.updateArrangement(.split.axes(.horizontal), animated: animated)
        case "vertical": controller.updateArrangement(.split.axes(.vertical), animated: animated)
        case "overlay": controller.updateArrangement(.overlay, animated: animated)
        default: controller.updateArrangement(.split, animated: animated)
        }
      }
      if initial {
        controller.didMove(toParent: owner)
        for child in children { host.mount(child, ordering: false) }
      }
      if settings.title != nil, !claimed.insert(entry.visit).inserted { settings.title = nil }
      if settings.title == nil || routes.contains(entry.node) || revision.header.whole != 0 {
        pair.bar.release(owner)
      }
      pair.ownerNode = entry.node
      bars.append((pair, settings))
    }
    // Releasing a pane restores the route's old settings and clears its reader.
    // Finish every release before applying route changes and claiming a new reader.
    routeBars()
    for (pair, settings) in bars {
      guard let owner = pair.controller.parent else { continue }
      pair.bar.apply(
        settings, to: owner,
        primary: host.views[pair.panes[0].node] as? UIScrollView,
        secondary: host.views[pair.panes[1].node] as? UIScrollView)
      syncBlankLargeTitle(host, owner, pair.ownerNode)
    }
    if state.bindings.isEmpty { state.close(host) }
  }

  static func readSettings(_ scene: Snapshot, _ id: UInt32) -> NavigationBarSettings? {
    let payload = stringBytes {
      exact_snapshot_side_text(scene.raw, SceneTable.nativeviewdata.rawValue, UInt64(id), $0)
    }
    return NavigationBarSettings.read("arranged-panes", from: payload)
  }

  private func remove(_ host: SessionView, _ id: UInt32, _ pair: Pair, _ changes: inout Set<UInt32>)
  {
    changes.insert(pair.ownerNode)
    pairs[id] = nil
    if let owner = pair.controller.parent {
      pair.bar.release(owner)
      if pair.ownerNode != 0, let entry = host.entryByNode[pair.ownerNode],
        host.controllers[entry.visit] === owner
      {
        syncBlankLargeTitle(host, owner, entry.node)
      }
    }
    pair.controller.willMove(toParent: nil)
    for pane in pair.panes where roots[pane.node] === pane {
      roots[pane.node] = nil
      host.mount(pane.node)
      pane.releaseOwner()
    }
    pair.controller.view.removeFromSuperview()
    pair.controller.removeFromParent()
  }
}

@MainActor private func syncBlankLargeTitle(_: some UIView, _: UIViewController, _: UInt32) {}
