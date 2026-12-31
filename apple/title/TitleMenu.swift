import UIKit

// The editor and the buttons can change in separate revisions. Only an item with
// app commands needs to keep the provider it will restore when the last one leaves.
@MainActor private final class TitleCommands {
  var base: (([UIMenuElement]) -> UIMenu?)?
  var buttons: [UIBarButtonItem] = []
  weak var installed: AnyObject?

  // Swift bridges the block to a new closure on each read. Compare the block itself.
  static func provider(_ item: UINavigationItem) -> AnyObject? {
    item.value(forKey: #keyPath(UINavigationItem.titleMenuProvider)) as AnyObject?
  }

  static let key = unsafeBitCast(TitleCommands.self, to: UnsafeRawPointer.self)

  static func current(_ item: UINavigationItem) -> TitleCommands? {
    objc_getAssociatedObject(item, key) as? TitleCommands
  }
}

@MainActor func projectedTitleCommands(_ item: UINavigationItem) -> [UIBarButtonItem] {
  TitleCommands.current(item)?.buttons ?? []
}

@MainActor func setRenameMenu(
  _ item: UINavigationItem, _ provider: (([UIMenuElement]) -> UIMenu?)?
) {
  if let menu = TitleCommands.current(item) {
    menu.base = provider
  } else {
    item.titleMenuProvider = provider
  }
}

@MainActor func installTitleCommands(
  _ page: UIViewController, _ placed: (UInt32) -> [UIBarButtonItem]
) {
  let buttons = placed(1 << 28)
  let item = page.navigationItem
  if let menu = TitleCommands.current(item) {
    menu.buttons = buttons
    if buttons.isEmpty {
      if let installed = menu.installed, TitleCommands.provider(item) === installed {
        item.titleMenuProvider = menu.base
      }
      objc_setAssociatedObject(item, TitleCommands.key, nil, .OBJC_ASSOCIATION_RETAIN_NONATOMIC)
    }
    return
  }
  guard !buttons.isEmpty else { return }
  let menu = TitleCommands()
  menu.buttons = buttons
  menu.base = item.titleMenuProvider
  objc_setAssociatedObject(item, TitleCommands.key, menu, .OBJC_ASSOCIATION_RETAIN_NONATOMIC)
  item.titleMenuProvider = { [weak page, weak menu] suggested in
    guard let page, page.navigationController?.topViewController === page, let menu else {
      return nil
    }
    let actions = menu.base?(suggested)?.children ?? []
    return UIMenu(children: actions + overflowCommands(menu.buttons))
  }
  menu.installed = TitleCommands.provider(item)
}
