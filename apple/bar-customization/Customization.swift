import UIKit

// UIKit accepts an ID when creating a group but has no getter for it.
private var groupKey: UnsafeRawPointer {
  unsafeBitCast(UIBarButtonItemGroup.self, to: UnsafeRawPointer.self)
}

@MainActor func usesCustomCenter(_ bar: UINavigationItem) -> Bool {
  objc_getAssociatedObject(bar, groupKey) != nil
}

@MainActor func centerContains(
  _ bar: UINavigationItem, _ item: UIBarButtonItem, openingMenu: Bool
) -> Bool {
  guard let group = item.buttonGroup, !item.isHidden, !group.isHidden,
    bar.centerItemGroups.contains(group),
    let nav = (item as? ProjectedBarButton)?.owner?.navigationController
  else { return false }
  // Removing an item in the editor leaves both hidden flags clear.
  if #available(iOS 17, *) { return item.frame(in: nav.navigationBar)?.isEmpty == false }
  // On iPadOS 16 only UIKit opening the button's menu confirms it is present.
  return openingMenu
}

@MainActor func installBarCustomization(
  _ bar: UINavigationItem, _ buttons: (UInt32) -> [(UIBarButtonItem, String)]
) -> UInt32 {
  guard UIDevice.current.userInterfaceIdiom == .pad else { return 0 }
  let flag: UInt32 = 1 << 29
  let items = buttons(flag).map { item, spec in
    var fields = ChromeItemFields(spec)
    _ = fields.button()
    return (button: item, scope: fields.read(), key: fields.read())
  }
  let current = bar.centerItemGroups
  guard let scope = items.first?.scope else {
    if let saved = objc_getAssociatedObject(bar, groupKey) as? Int,
      let style = UINavigationItem.ItemStyle(rawValue: saved)
    {
      bar.centerItemGroups = current.filter { !($0.barButtonItems.first is ProjectedBarButton) }
      bar.customizationIdentifier = nil
      bar.style = style
      objc_setAssociatedObject(bar, groupKey, nil, .OBJC_ASSOCIATION_RETAIN_NONATOMIC)
    }
    return 0
  }

  if !usesCustomCenter(bar) {
    objc_setAssociatedObject(bar, groupKey, bar.style.rawValue, .OBJC_ASSOCIATION_RETAIN_NONATOMIC)
  }
  if bar.style != .editor { bar.style = .editor }
  var previous: [String: UIBarButtonItemGroup] = [:]
  if bar.customizationIdentifier == scope {
    for group in current {
      if let key = objc_getAssociatedObject(group, groupKey) as? String { previous[key] = group }
    }
  } else {
    bar.customizationIdentifier = scope
  }
  var groups = current.filter { !($0.barButtonItems.first is ProjectedBarButton) }
  groups += items.map { item in
    if let group = previous[item.key] {
      if group.barButtonItems.first !== item.button { group.barButtonItems = [item.button] }
      return group
    }
    let group = item.button.creatingOptionalGroup(
      customizationIdentifier: item.key, isInDefaultCustomization: true)
    objc_setAssociatedObject(group, groupKey, item.key, .OBJC_ASSOCIATION_RETAIN_NONATOMIC)
    return group
  }
  if groups != current { bar.centerItemGroups = groups }
  return flag
}
