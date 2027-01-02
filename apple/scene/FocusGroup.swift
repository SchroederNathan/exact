import Foundation

/// A control in a group. The scene can give the number of a removed element to a new one.
struct FocusStop: Hashable {
  let id: UInt32
  let generation: UInt32
}

struct FocusGroupCell {
  /// The sides of a grid's cell in the window when the group was read.
  var sides: ClosedRange<CGFloat> = 0...0
  var stops: [FocusStop] = []
}
struct FocusGroup {
  let id: UInt32, grid: Bool
  /// The cells of each row. A toolbar is one row, and each of its controls is a cell.
  var rows: [[FocusGroupCell]] = []
  var stop: FocusStop?
  /// Whether a member has a `tabindex` that makes it a stop without Keyboard Navigation.
  var asked = false
  var stops: [FocusStop] { rows.flatMap { $0.flatMap(\.stops) } }

  /// The controls of the rows on one side of a cell, nearest first, in its column.
  private func column(_ rows: some Sequence<[FocusGroupCell]>, _ cell: FocusGroupCell, _ at: Int)
    -> [FocusStop]
  {
    let middle = (cell.sides.lowerBound + cell.sides.upperBound) / 2
    return rows.compactMap { row in
      let found = row.first { $0.sides.contains(middle) }?.stops
      return found.flatMap { $0.indices.contains(at) ? $0[at] : $0.first }
    }
  }

  typealias Around = (
    before: [FocusStop], after: [FocusStop], up: [FocusStop], down: [FocusStop]
  )

  /// The controls on the four sides of one, nearest first.
  func around(_ stop: FocusStop) -> Around? {
    for (index, row) in rows.enumerated() {
      guard let cell = row.first(where: { $0.stops.contains(stop) }) else { continue }
      let line = row.flatMap(\.stops)
      let (at, own) = (line.firstIndex(of: stop)!, cell.stops.firstIndex(of: stop)!)
      return (
        line[..<at].reversed(), Array(line[(at + 1)...]),
        grid ? column(rows[..<index].reversed(), cell, own) : [],
        grid ? column(rows[(index + 1)...], cell, own) : []
      )
    }
    return nil
  }

  /// The controls that can take the place of one that is gone, nearest first.
  func near(_ stop: FocusStop) -> [FocusStop] {
    let members = stops
    guard let focused = members.firstIndex(of: stop) else { return [] }
    let cells = rows.enumerated().flatMap { row, line in
      line.map { cell in
        ExactFocusCell(
          row: UInt32(row), count: UInt32(cell.stops.count),
          left: cell.sides.lowerBound, right: cell.sides.upperBound)
      }
    }
    var order = [Int](repeating: 0, count: members.count)
    let count = exact_apple_recovery_order(cells, cells.count, focused, &order, members.count)
    return order.prefix(count).map { members[$0] }
  }
}

extension SceneRole {
  var choiceOwner: SceneRole? {
    switch self {
    case .option: return .listbox
    case .treeitem: return .tree
    case .menuitem, .menuitemradio, .menuitemcheckbox: return .menu
    case .tab: return .tablist
    default: return nil
    }
  }

  func acceptsChoice(_ member: SceneRole) -> Bool {
    member.choiceOwner == self
  }
}

extension Snapshot {
  func choiceWindow(_ id: UInt32) -> Bool {
    guard node(id)?.kind == SceneKind.scroll.rawValue,
      let row: ExactSceneAuthored = row(id, .authored)
    else { return false }
    return row.value & 2 != 0
  }

  func choiceGroup(_ id: UInt32) -> Bool {
    switch role(id) {
    case .listbox, .tree: return true
    case .menu, .tablist: return choiceWindow(id)
    default: return false
    }
  }

  func choicePage(_ root: UInt32, _ stop: FocusStop) -> Bool {
    guard [.listbox, .tree].contains(role(root)), choiceWindow(root),
      let row = UInt32(exactly: parent(stop.id)), role(row) == .listitem
    else { return false }
    return UInt32(exactly: parent(row)) == root
  }
}
