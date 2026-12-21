import UIKit

// A route's own item follows its visit. The title and the nominated
// content scroll view stay with the normal navigation projection.
@MainActor
func syncRouteBarSettings(_ host: SessionView, _ revision: Revision, _ moved: Bool) {
  guard #available(iOS 27.0, *), let scene = host.snapshot else { return }
  func apply(_ node: UInt32) {
    guard let entry = host.entryByNode[node], let controller = host.controllers[entry.visit],
      let _: ExactSceneNativeViewData = scene.row(node, .nativeviewdata)
    else { return }
    let payload = stringBytes {
      exact_snapshot_side_text(scene.raw, SceneTable.nativeviewdata.rawValue, UInt64(node), $0)
    }
    NavigationBarSettings.read("navigation-bar", from: payload)?.apply(
      to: controller.navigationItem)
  }
  if moved { return host.entryByNode.keys.forEach(apply) }
  for row in revision.native_views { apply(row.node) }
}
