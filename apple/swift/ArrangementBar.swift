import UIKit

@available(iOS 27.1, *)
@MainActor
final class ArrangementBar {
  private(set) var settings: NavigationBarSettings?
  private weak var selected: UIScrollView?
  private var original: (UINavigationItem.LargeTitleDisplayMode, UIBarMinimization)?

  func apply(
    _ next: NavigationBarSettings, to owner: UIViewController,
    primary: UIScrollView?, secondary: UIScrollView?
  ) {
    defer { settings = next }
    guard let title = next.title else { return release(owner) }
    let item = owner.navigationItem
    if original == nil { original = (item.largeTitleDisplayMode, item.navigationBarMinimization) }
    if next.title != settings?.title {
      switch title {
      case "large":
        owner.navigationController?.navigationBar.prefersLargeTitles = true
        item.largeTitleDisplayMode = .always
      case "inline": item.largeTitleDisplayMode = .never
      default: item.largeTitleDisplayMode = .automatic
      }
    }
    if next.minimization != nil || next.adjustment != nil {
      next.apply(to: item)
    } else if let original, settings?.minimization != nil || settings?.adjustment != nil {
      item.navigationBarMinimization = original.1
    }
    let scroll: UIScrollView?
    switch next.scroll {
    case "primary": scroll = primary
    case "secondary": scroll = secondary
    default: scroll = nil
    }
    if scroll !== selected || next.scroll != settings?.scroll {
      owner.setContentScrollView(scroll, for: .top)
      selected = scroll
    }
  }

  func release(_ owner: UIViewController) {
    guard let original else { return }
    owner.navigationItem.largeTitleDisplayMode = original.0
    owner.navigationItem.navigationBarMinimization = original.1
    if selected != nil { owner.setContentScrollView(nil, for: .top) }
    selected = nil
    self.original = nil
    settings = nil
  }
}

struct NavigationBarSettings: Decodable {
  let layout, title, minimization, adjustment, scroll: String?

  static func read(_ hatch: String, from payload: String) -> Self? {
    let prefix = hatch + "\0"
    guard payload.hasPrefix(prefix) else { return nil }
    return try? JSONDecoder().decode(
      Self.self, from: Data(payload.utf8.dropFirst(prefix.utf8.count)))
  }

  enum CodingKeys: String, CodingKey {
    case layout = "pane-layout"
    case title = "title-display"
    case minimization = "bar-minimization"
    case adjustment = "safe-area-adjustment"
    case scroll = "content-scroll"
  }

  @available(iOS 27.0, *)
  @MainActor func apply(to item: UINavigationItem) {
    var bar = item.navigationBarMinimization
    switch minimization {
    case "never": bar.minimizationBehavior = .never
    case "on-scroll-down": bar.minimizationBehavior = .onScrollDown
    case "on-scroll-up": bar.minimizationBehavior = .onScrollUp
    default: bar.minimizationBehavior = .automatic
    }
    switch adjustment {
    case "enabled": bar.safeAreaAdjustment = .enabled
    case "disabled": bar.safeAreaAdjustment = .disabled
    default: bar.safeAreaAdjustment = .automatic
    }
    if bar != item.navigationBarMinimization { item.navigationBarMinimization = bar }
  }
}
