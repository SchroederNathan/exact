import UIKit

let barPlacementMask: UInt32 = (3 << 23) | (1 << 28)

// Attach ownership to the provider so a module can replace it independently.
private var placementKey: UnsafeRawPointer {
  unsafeBitCast(ProjectedBarButton.self, to: UnsafeRawPointer.self)
}

@MainActor func projectedOverflow(_ bar: UINavigationItem) -> [UIBarButtonItem] {
  guard let provider = bar.additionalOverflowItems else { return [] }
  return objc_getAssociatedObject(provider, placementKey) as? [UIBarButtonItem] ?? []
}

@MainActor func installBarPlacements(
  _ bar: UINavigationItem, _ pinned: [UIBarButtonItem], _ overflow: [UIBarButtonItem]
) {
  if !pinned.isEmpty || bar.pinnedTrailingGroup?.barButtonItems.first is ProjectedBarButton {
    bar.pinnedTrailingGroup =
      pinned.isEmpty
      ? nil : UIBarButtonItemGroup(barButtonItems: pinned, representativeItem: nil)
  }
  if overflow.isEmpty {
    if !projectedOverflow(bar).isEmpty { bar.additionalOverflowItems = nil }
    return
  }
  let provider = UIDeferredMenuElement.uncached { complete in
    complete(overflowCommands(overflow))
  }
  objc_setAssociatedObject(provider, placementKey, overflow, .OBJC_ASSOCIATION_RETAIN_NONATOMIC)
  bar.additionalOverflowItems = provider
}

// Remember the module's style only while a route has taken over the title.
@MainActor func applyHeaderStyle(_ bar: UINavigationItem, _ mode: UInt32) {
  let saved = objc_getAssociatedObject(bar, placementKey) as? Int
  if mode == 3 || mode == 4 {
    if saved == nil {
      objc_setAssociatedObject(
        bar, placementKey, bar.style.rawValue, .OBJC_ASSOCIATION_RETAIN_NONATOMIC)
    }
    let style: UINavigationItem.ItemStyle = mode == 3 ? .editor : .browser
    if bar.style != style { bar.style = style }
  } else if let saved, let style = UINavigationItem.ItemStyle(rawValue: saved) {
    bar.style = style
    objc_setAssociatedObject(bar, placementKey, nil, .OBJC_ASSOCIATION_RETAIN_NONATOMIC)
  }
}

@MainActor func installCenterActions(_ bar: UINavigationItem, _ items: [UIBarButtonItem]) {
  let remaining = bar.centerItemGroups.filter { !($0.barButtonItems.first is ProjectedBarButton) }
  if !items.isEmpty || remaining.count != bar.centerItemGroups.count {
    bar.centerItemGroups =
      remaining
      + items.map {
        UIBarButtonItemGroup(barButtonItems: [$0], representativeItem: nil)
      }
  }
}
