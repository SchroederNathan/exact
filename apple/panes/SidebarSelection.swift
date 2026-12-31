/// Both hosts offer only local links from the visible sidebar. The engine
/// resolves navigationSource within the page beneath the detail visit.
@MainActor struct SidebarSelection {
  private let path: String
  private let source: UInt32?
  private var named: UInt32?
  private var match: UInt32?
  private var matches = 0

  init(_ scene: Snapshot, _ detail: ExactSceneEntry?) {
    guard let detail else {
      path = ""
      source = nil
      return
    }
    path = stringBytes {
      exact_snapshot_side_text(scene.raw, SceneTable.entry.rawValue, detail.visit, $0)
    }
    let row: ExactSceneRouteSource? = scene.row(detail.node, .routesource)
    source = row?.source
  }

  mutating func consider(_ scene: Snapshot, _ id: UInt32) {
    guard !path.isEmpty, named == nil else { return }
    if source == id {
      named = id
      return
    }
    let href = stringBytes {
      exact_snapshot_side_text(scene.raw, SceneTable.href.rawValue, UInt64(id), $0)
    }
    if href.utf8.elementsEqual(path.utf8) {
      match = id
      matches += 1
    }
  }

  var selected: UInt32? { named ?? (matches == 1 ? match : nil) }
}
