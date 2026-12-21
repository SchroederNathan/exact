import UIKit

@MainActor private let routeBarItems = NSHashTable<UINavigationItem>.weakObjects()

@MainActor
func syncRouteBarSettings(_ host: SessionView, _ revision: Revision, _ moved: Bool) {
  guard #available(iOS 27.0, *), let scene = host.snapshot else { return }
  let removed = Set(revision.removedNodes(.nativeviewdata))
  let nodes = moved ? Set(host.entryByNode.keys) : removed.union(revision.native_views.map(\.node))
  for node in nodes {
    guard let visit = host.entryByNode[node]?.visit,
      let item = host.controllers[visit]?.navigationItem
    else { continue }
    let payload = stringBytes {
      exact_snapshot_side_text(scene.raw, SceneTable.nativeviewdata.rawValue, UInt64(node), $0)
    }
    if let settings = NavigationBarSettings.read("navigation-bar", from: payload) {
      routeBarItems.add(item)
      settings.apply(to: item)
    } else if routeBarItems.contains(item) {
      routeBarItems.remove(item)
      NavigationBarSettings().apply(to: item)
    }
  }
}
