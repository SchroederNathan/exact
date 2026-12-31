// A snap area can move between scroll views without changing its node.
// Keep the last owner so a removal or move touches only its previous group.
struct SnapAreas {
  private(set) var owner: [UInt32: UInt32] = [:]
  private var groups: [UInt32: [UInt32: ExactSceneSnapArea]] = [:]

  /// Equal consecutive heights share a run. Only the neighbours of the
  /// projection and the drag origin can win within a run.
  private struct Run {
    let first: Int
    let count: Int
    let stride: CGFloat
    let area: ExactSceneSnapArea

    var vertical: Bool { area.y_align != 0 }

    func row(_ index: Int) -> ExactSceneSnapArea {
      var copy = area
      let delta = CGFloat(index - first) * stride
      if vertical {
        copy.y = Float(CGFloat(area.y) + delta)
      } else {
        copy.x = Float(CGFloat(area.x) + delta)
      }
      return copy
    }

    func candidates(
      _ edge: CGFloat, _ length: CGFloat, _ near: CGFloat,
      _ visit: (Int, ExactSceneSnapArea) -> Void
    ) {
      let middle = near + edge - CGFloat(vertical ? area.y : area.x)
      let excess = CGFloat(vertical ? area.height : area.width) - length
      func around(_ shift: CGFloat) {
        let at = Int(max(0, min(CGFloat(count - 1), (middle - shift) / stride)))
        for i in max(0, at - 1)...min(count - 1, at + 2) { visit(first + i, row(first + i)) }
      }
      if excess > 0 {
        around(0)
        around(excess)
      } else {
        let align = vertical ? area.y_align : area.x_align
        around(align == 1 ? 0 : align == 2 ? excess : excess / 2)
      }
    }
  }

  private var lists: [UInt32: [Run]] = [:]

  func hasRows(_ id: UInt32) -> Bool { lists[id] != nil }

  mutating func list(_ id: UInt32, _ text: String, across: Bool = false) {
    lists[id] = nil
    if text.isEmpty { return }
    var fields = text.split(separator: " ").makeIterator()
    guard let align = fields.next().flatMap({ UInt32($0) }),
      let stop = fields.next().flatMap({ UInt32($0) }),
      var y = fields.next().flatMap({ Double($0) }),
      let extra = fields.next().flatMap({ Double($0) })
    else { return }
    var first = 0
    while let count = fields.next().flatMap({ Int($0) }),
      let height = fields.next().flatMap({ Double($0) }), count > 0
    {
      if height > 0 {
        var area = ExactSceneSnapArea()
        area.owner = id
        area.x_align = across ? align : 0
        area.y_align = across ? 0 : align
        area.stop_always = stop
        let size = Float(max(0, height + extra))
        if across {
          area.x = Float(y)
          area.width = size
        } else {
          area.y = Float(y)
          area.height = size
        }
        lists[id, default: []].append(
          Run(first: first, count: count, stride: CGFloat(height), area: area))
      }
      first += count
      y += Double(count) * height
    }
  }

  private mutating func remove(_ node: UInt32) {
    guard let id = owner.removeValue(forKey: node) else { return }
    groups[id]?.removeValue(forKey: node)
    if groups[id]?.isEmpty == true { groups.removeValue(forKey: id) }
  }

  mutating func apply(_ revision: Revision) {
    if revision.header.whole != 0 {
      self = Self()
    } else if !owner.isEmpty {
      for removal in revision.removals
      where removal.table == SceneTable.snaparea.rawValue
        || removal.table == SceneTable.node.rawValue
      {
        remove(UInt32(truncatingIfNeeded: removal.key))
      }
    }
    for removal in revision.removals
    where removal.table == SceneTable.snapport.rawValue || removal.table == SceneTable.node.rawValue
    {
      lists.removeValue(forKey: UInt32(truncatingIfNeeded: removal.key))
    }
    for port in revision.snapports {
      list(
        port.node, sceneString(revision.utf8, port.row_runs_offset, port.row_runs_count),
        across: port.axes == 1)
    }
    for area in revision.snapareas {
      if owner[area.node] != area.owner {
        remove(area.node)
        owner[area.node] = area.owner
      }
      groups[area.owner, default: [:]][area.node] = area
    }
  }

  // UIKit pages to multiples of the viewport. Every one must be a mandatory stop.
  func pages(
    _ id: UInt32, _ port: ExactSceneSnapPort, origin: CGFloat, length: CGFloat, content: CGFloat
  ) -> Bool {
    let vertical = port.axes == 2
    guard port.mandatory != 0, length > 0,
      (vertical ? port.padding_top : port.padding_left) == 0,
      (vertical ? port.padding_bottom : port.padding_right) == 0
    else { return false }
    func fills(_ count: Int) -> Bool {
      count > 1 && abs(CGFloat(count) * length - content) < 0.5
    }
    func page(_ area: ExactSceneSnapArea) -> CGFloat? {
      let start = CGFloat(vertical ? area.y : area.x) - origin
      let index = (start / length).rounded()
      guard area.stop_always != 0, (vertical ? area.y_align : area.x_align) != 0,
        abs(CGFloat(vertical ? area.height : area.width) - length) < 0.5,
        abs(start - index * length) < 0.5
      else { return nil }
      return index
    }
    if let runs = lists[id] {
      // Equal rows share one stride, including unmounted rows. The endpoints
      // bound the drift from the page grid throughout the run.
      guard runs.count == 1, let run = runs.first, run.first == 0, fills(run.count)
      else { return false }
      return page(run.area) == 0 && page(run.row(run.count - 1)) == CGFloat(run.count - 1)
    }
    guard let areas = groups[id], fills(areas.count) else { return false }
    var covered = Set<CGFloat>()
    for area in areas.values {
      guard let index = page(area), index >= 0, index < CGFloat(areas.count),
        covered.insert(index).inserted
      else { return false }
    }
    return true
  }

  /// Whether the view always rests at a horizontal stop, and each is at least as wide as the view.
  func fillWidth(_ id: UInt32, _ port: ExactSceneSnapPort, _ width: CGFloat) -> Bool {
    port.axes == 1 && port.mandatory != 0
      && groups[id]?.values.allSatisfy {
        $0.x_align != 0 && CGFloat($0.width) > width - 0.5
      } == true
  }

  /// The offset where an area rests on one axis, before the range limits it. An area longer than
  /// the view rests wherever it fills the view.
  private static func stop(
    _ area: ExactSceneSnapArea, _ vertical: Bool, edge: CGFloat, length: CGFloat, near: CGFloat
  ) -> CGFloat? {
    let start = CGFloat(vertical ? area.y : area.x) - edge
    let excess = CGFloat(vertical ? area.height : area.width) - length
    let align = vertical ? area.y_align : area.x_align
    if align != 0, excess > 0 { return max(start, min(start + excess, near)) }
    switch align {
    case 1: return start
    case 2: return start + excess
    case 3: return start + excess / 2
    default: return nil
    }
  }

  private static func edges(_ vertical: Bool, _ port: ExactSceneSnapPort, _ visible: CGRect)
    -> (edge: CGFloat, length: CGFloat)?
  {
    let leading = CGFloat(vertical ? port.padding_top : port.padding_left)
    let trailing = CGFloat(vertical ? port.padding_bottom : port.padding_right)
    let length = (vertical ? visible.height : visible.width) - leading - trailing
    guard port.axes & (vertical ? 2 : 1) != 0, length > 0 else { return nil }
    return ((vertical ? visible.minY : visible.minX) + leading, length)
  }

  // A turn can cross many stops. Compare the mounted elements only at the final offset,
  // including when UIKit paged without consulting the projected-stop solver.
  func element(
    _ id: UInt32, _ port: ExactSceneSnapPort, _ vertical: Bool, _ rest: SnapRest, rtl: Bool
  ) -> UInt32? {
    guard let areas = groups[id],
      let (edge, length) = Self.edges(vertical, port, rest.visible)
    else { return nil }
    let at = vertical ? rest.at.y : rest.at.x
    let low = vertical ? rest.range.minY : rest.range.minX
    let high = vertical ? rest.range.maxY : rest.range.maxX
    var best: (distance: CGFloat, start: Float, node: UInt32)?
    for area in areas.values {
      guard let stop = Self.stop(area, vertical, edge: edge, length: length, near: at)
      else { continue }
      let distance = abs(max(low, min(high, stop)) - at)
      guard port.mandatory != 0 || distance <= length / 3 else { continue }
      // At a clamped edge take the first area along the axis, independent of dictionary order.
      let start = vertical ? area.y : rtl ? -(area.x + area.width) : area.x
      let entry = (distance, start, area.node)
      if best.map({ entry < $0 }) ?? true { best = entry }
    }
    return best?.node
  }

  /// The area at which the view rests on one axis. At the end of the range several areas can share
  /// one offset. The one whose own stop is nearest counts.
  func resting(
    _ id: UInt32, _ port: ExactSceneSnapPort, _ vertical: Bool, at offset: CGPoint,
    range: CGRect, visible: CGRect
  ) -> Int? {
    guard let (edge, length) = Self.edges(vertical, port, visible) else { return nil }
    let at = vertical ? offset.y : offset.x
    let (low, high) = vertical ? (range.minY, range.maxY) : (range.minX, range.maxX)
    var best: (distance: CGFloat, node: Int)?
    func consider(_ key: Int, _ area: ExactSceneSnapArea) {
      guard let stop = Self.stop(area, vertical, edge: edge, length: length, near: at),
        abs(max(low, min(high, stop)) - at) <= 0.5
      else { return }
      let one = (abs(stop - at), key)
      if best.map({ one < $0 }) ?? true { best = one }
    }
    if let runs = lists[id], runs.first?.vertical == vertical {
      for run in runs {
        run.candidates(edge, length, at) { index, area in consider(-1 - index, area) }
      }
    } else {
      for area in (groups[id] ?? [:]).values { consider(Int(area.node), area) }
    }
    return best?.node
  }

  /// Where the view rests at that area now. A `mandatory` view whose area is gone takes the
  /// nearest one.
  func offset(
    _ id: UInt32, _ port: ExactSceneSnapPort, _ vertical: Bool, resting node: Int,
    near offset: CGPoint, range: CGRect, visible: CGRect
  ) -> CGFloat {
    let at = vertical ? offset.y : offset.x
    guard let (edge, length) = Self.edges(vertical, port, visible) else { return at }
    func held() -> ExactSceneSnapArea? {
      if node >= 0 { return groups[id]?[UInt32(node)] }
      let index = -1 - node
      return lists[id]?.first { index >= $0.first && index < $0.first + $0.count }?.row(index)
    }
    guard let area = held(),
      let stop = Self.stop(area, vertical, edge: edge, length: length, near: at)
    else {
      guard port.mandatory != 0 else { return at }
      let nearest = target(id, port, offset, range: range, visible: visible)
      return vertical ? nearest.y : nearest.x
    }
    let (low, high) = vertical ? (range.minY, range.maxY) : (range.minX, range.maxX)
    return max(low, min(high, stop))
  }

  /// The side to which a release flicks on each axis, or 0. `speed` is in points a second. A finger
  /// that turned back flicks from the place where it lifts, and `origin` moves there.
  static func flick(
    _ port: ExactSceneSnapPort, speed: CGPoint, from start: CGPoint, to now: CGPoint,
    origin: inout CGPoint
  ) -> CGPoint {
    func side(_ speed: CGFloat, _ start: CGFloat, _ now: CGFloat, _ origin: inout CGFloat)
      -> CGFloat
    {
      guard abs(speed) > 250 else { return 0 }
      if speed * (now - start) < 0 { origin = now }
      return speed < 0 ? -1 : 1
    }
    // The arc of a thumb is no flick on the other axis.
    if port.axes == 2 || port.axes == 3 && abs(speed.x) < abs(speed.y) {
      return CGPoint(x: 0, y: side(speed.y, start.y, now.y, &origin.y))
    }
    return CGPoint(x: side(speed.x, start.x, now.x, &origin.x), y: 0)
  }

  // Visible edges and proposed position use the same coordinates as the host range.
  // The host supplies all three together when scrolling settles.
  // `flick` holds the sign of the speed at release on each axis, and 0 for a slow release.
  func target(
    _ id: UInt32, _ port: ExactSceneSnapPort, _ proposed: CGPoint,
    range: CGRect, visible: CGRect, dragOrigin: CGPoint? = nil, flick: CGPoint = .zero
  ) -> CGPoint {
    let areas = groups[id]
    func axis(_ vertical: Bool, _ projected: CGFloat) -> CGFloat {
      guard let (edge, length) = Self.edges(vertical, port, visible) else { return projected }
      let low = vertical ? range.minY : range.minX
      let high = vertical ? range.maxY : range.maxX
      let origin = dragOrigin.map { max(low, min(high, vertical ? $0.y : $0.x)) }
      let way = port.mandatory != 0 ? (vertical ? flick.y : flick.x) : 0
      var ahead: CGFloat?
      var barrier: CGFloat?
      var nearest = projected
      var distance = CGFloat.infinity
      func consider(_ area: ExactSceneSnapArea) {
        guard let stop = Self.stop(area, vertical, edge: edge, length: length, near: projected)
        else { return }
        let candidate = max(low, min(high, stop))
        // Momentum cannot pass the first mandatory stop from the touch-down page. Quick flicks can
        // project behind that page, but a flick only stops on its own side.
        // Iterate all areas even after an exact hit: scene rows are unordered.
        if area.stop_always != 0, let origin {
          if way >= 0 && candidate > origin + 0.5 && candidate <= projected {
            barrier = min(barrier ?? high, candidate)
          } else if way <= 0 && candidate < origin - 0.5 && candidate >= projected {
            barrier = max(barrier ?? low, candidate)
          }
        }
        let delta = abs(candidate - projected)
        if way != 0, let origin, way * (candidate - origin) > 0.5,
          ahead.map({ (delta, way * candidate) < (abs($0 - projected), way * $0) }) ?? true
        {
          ahead = candidate
        }
        if delta < distance || (delta == distance && candidate < nearest) {
          nearest = candidate
          distance = delta
        }
      }
      if let runs = lists[id], runs.first?.vertical == vertical {
        for run in runs {
          run.candidates(edge, length, projected) { _, area in consider(area) }
          if let origin { run.candidates(edge, length, origin) { _, area in consider(area) } }
        }
      } else if let areas {
        for area in areas.values { consider(area) }
      }
      if let barrier { return barrier }
      // A flick turns to the next stop even if its projection falls short of halfway.
      if let ahead { return ahead }
      return port.mandatory != 0 || distance <= length / 3 ? nearest : projected
    }
    return CGPoint(x: axis(false, proposed.x), y: axis(true, proposed.y))
  }
}

/// Where a scroller rests, or where its turn ends.
struct SnapRest {
  let at: CGPoint
  let range, visible: CGRect
  /// A list that measures its rows again moves its offset with them.
  let placesRows: Bool
}
