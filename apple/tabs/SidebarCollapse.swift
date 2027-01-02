import UIKit

@available(iOS 18.0, *)
@MainActor func setInitialCollapse(_ group: UITabGroup, _ collapsed: Bool) {
  if #available(iOS 26.1, *) { group.isCollapsedByDefault = collapsed }
}
