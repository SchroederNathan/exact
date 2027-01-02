import UIKit

@MainActor func applyBarPriority(_ item: UIBarButtonItem, _ flags: UInt32) {
  if #available(iOS 27.0, *) {
    item.visibilityPriority =
      switch flags >> 21 & 3 {
      case 1: .low
      case 2: .high
      default: .standard
      }
  } else if #available(iOS 17, *), flags & (1 << 6) == 0 {
    objc_setAssociatedObject(item, priorityKey, flags >> 21 & 3, .OBJC_ASSOCIATION_RETAIN_NONATOMIC)
  }
}

private var priorityKey: UnsafeRawPointer {
  unsafeBitCast(BarFit.self, to: UnsafeRawPointer.self)
}

@MainActor func fitBarPriorities(_ bar: UINavigationBar) {
  fitBarPriorities(bar, bar.topItem)
}

@MainActor func resetBarPriorities(_ controller: UIViewController) {
  guard let bar = controller.navigationController?.navigationBar,
    let fit = objc_getAssociatedObject(bar, priorityKey) as? BarFit,
    fit.owner === controller.navigationItem
  else { return }
  fit.restore()
}

// willShow can precede the change to topItem. A cancelled swipe shows the source again.
@MainActor func fitShownBar(_ nav: UINavigationController, _ page: UIViewController) {
  if #available(iOS 27, *) { return }
  guard #available(iOS 17, *) else { return }
  fitBarPriorities(nav.navigationBar, page.navigationItem)
  nav.transitionCoordinator?.animate(alongsideTransition: nil) { [weak nav] _ in
    if let nav { fitBarPriorities(nav.navigationBar) }
  }
}

@MainActor private func fitBarPriorities(_ bar: UINavigationBar, _ item: UINavigationItem?) {
  if #available(iOS 27, *) { return }
  guard #available(iOS 17, *) else { return }
  let current = objc_getAssociatedObject(bar, priorityKey) as? BarFit
  guard let item, item.style == .navigator, leadingTitleItem(item).button == nil,
    ((item.leadingButtons ?? []) + (item.trailingButtons ?? [])).contains(where: {
      (objc_getAssociatedObject($0, priorityKey) as? UInt32 ?? 0) != 0
    })
  else {
    current?.restore()
    current?.removeFromSuperview()
    objc_setAssociatedObject(bar, priorityKey, nil, .OBJC_ASSOCIATION_RETAIN_NONATOMIC)
    return
  }
  let fit = current ?? BarFit()
  if current == nil {
    fit.isUserInteractionEnabled = false
    fit.translatesAutoresizingMaskIntoConstraints = false
    fit.registerForTraitChanges([
      UITraitPreferredContentSizeCategory.self, UITraitLayoutDirection.self,
      UITraitLegibilityWeight.self,
    ]) {
      (view: BarFit, _: UITraitCollection) in
      if let bar = view.superview as? UINavigationBar, let item = bar.topItem {
        view.measure(bar, item)
      }
    }
    bar.addSubview(fit)
    let guide = bar.layoutMarginsGuide
    NSLayoutConstraint.activate([
      fit.leadingAnchor.constraint(equalTo: guide.leadingAnchor),
      fit.trailingAnchor.constraint(equalTo: guide.trailingAnchor),
      fit.topAnchor.constraint(equalTo: bar.topAnchor),
      fit.heightAnchor.constraint(equalToConstant: 1),
    ])
    objc_setAssociatedObject(bar, priorityKey, fit, .OBJC_ASSOCIATION_RETAIN_NONATOMIC)
  }
  fit.measure(bar, item)
}

// In a split, UIKit can keep a full-width bar and move its margins. Follow
// the guide so a drag compares cached widths even when the bounds stay fixed.
private final class BarFit: UIView {
  private struct Button {
    let item: UIBarButtonItem
    let width: CGFloat
    let priority: UInt32?
    let trailing: Bool
  }

  weak var owner: UINavigationItem?
  private var buttons: [Button] = []
  private var titleWidth: CGFloat = 0
  private var back: CGFloat = 0
  private var pinned: CGFloat = 0
  private var collapsed: [UIBarButtonItem] = []
  private weak var destination: UIBarButtonItem?
  private var original: UIDeferredMenuElement?
  private var provider: UIDeferredMenuElement?
  private var appended: UIDeferredMenuElement?

  override func layoutSubviews() {
    super.layoutSubviews()
    if let bar = superview as? UINavigationBar, let owner, owner === bar.topItem {
      arrange(bar, owner)
    }
  }

  func measure(_ bar: UINavigationBar, _ item: UINavigationItem) {
    if owner !== item || (provider != nil && item.additionalOverflowItems !== provider)
      || (appended != nil
        && destination?.menu?.children.contains(where: { $0 === appended }) != true)
    {
      restore()
    }
    owner = item
    // UIKit stops growing bar text at this size.
    let limit = UIContentSizeCategory.extraExtraLarge
    let size = min(bar.traitCollection.preferredContentSizeCategory, limit)
    let traits = UITraitCollection(traitsFrom: [
      bar.traitCollection, UITraitCollection(preferredContentSizeCategory: size),
    ])
    let font = UIFont.preferredFont(forTextStyle: .body, compatibleWith: traits)
    func width(_ button: UIBarButtonItem) -> CGFloat {
      if button is ProjectedBarSpace { return 12 }
      if let view = button.customView { return max(44, view.intrinsicContentSize.width) }
      var title = button.title
      // Before iOS 26, UIKit draws Cancel and Done as words without setting a title.
      if #unavailable(iOS 26) { title = title ?? button.accessibilityLabel }
      let content =
        button.image?.size.width
        ?? ((title ?? "") as NSString).size(withAttributes: [.font: font]).width
      return max(44, button.width, ceil(content) + 20)
    }
    if let title = item.titleView {
      titleWidth = title.intrinsicContentSize.width
      if titleWidth < 0 {
        titleWidth = title.systemLayoutSizeFitting(UIView.layoutFittingCompressedSize).width
      }
    } else {
      var attributes = bar.standardAppearance.titleTextAttributes.merging(
        bar.titleTextAttributes ?? [:]
      ) { _, value in value }
      attributes.merge(item.standardAppearance?.titleTextAttributes ?? [:]) { _, value in value }
      let face = attributes[.font] as? UIFont
      // A system font of a fixed size stores another name under this key.
      if let style = face?.fontDescriptor.object(forKey: .textStyle) as? UIFont.TextStyle,
        style.rawValue.hasPrefix("UICTFontTextStyle")
      {
        attributes[.font] = UIFont.preferredFont(forTextStyle: style, compatibleWith: traits)
      } else if face == nil {
        attributes[.font] = UIFont.preferredFont(forTextStyle: .headline, compatibleWith: traits)
      }
      titleWidth = ceil(((item.title ?? "") as NSString).size(withAttributes: attributes).width)
    }
    back = 0
    if !item.hidesBackButton,
      item.leftItemsSupplementBackButton || item.leadingButtons?.isEmpty != false,
      // During a push the bar still lacks the new item.
      let pages = (bar.delegate as? UINavigationController)?.viewControllers,
      let index = pages.firstIndex(where: { $0.navigationItem === item }), index > 0
    {
      let previous = pages[index - 1].navigationItem
      let label =
        previous.backBarButtonItem?.title ?? previous.backButtonTitle ?? previous.title ?? ""
      let text = previous.backButtonDisplayMode == .minimal ? "" : label
      back = max(44, 32 + ceil((text as NSString).size(withAttributes: [.font: font]).width))
    }
    pinned = item.pinnedTrailingGroup?.barButtonItems.map(width).reduce(0, +) ?? 0
    buttons = []
    for trailing in [false, true] {
      for button in (trailing ? item.trailingButtons : item.leadingButtons) ?? [] {
        if button.isHidden && !collapsed.contains(button) { continue }
        let priority = objc_getAssociatedObject(button, priorityKey) as? UInt32
        buttons.append(
          Button(item: button, width: width(button), priority: priority, trailing: trailing))
      }
    }
    arrange(bar, item)
  }

  private func arrange(_ bar: UINavigationBar, _ item: UINavigationItem) {
    let available = bar.layoutMarginsGuide.layoutFrame.width
    guard available > 0 else { return }
    let room = (available - titleWidth) / 2 - 8
    let more = provider == nil ? item.additionalOverflowItems : original
    let menu =
      more == nil
      ? buttons.first {
        $0.priority == 2 && $0.item.isEnabled && $0.item.menu != nil && $0.item.primaryAction == nil
      }?.item : nil
    let ranks: [UInt32] = buttons.contains { $0.priority == 2 } ? [1, 0] : [1]
    func collapse(reserving more: CGFloat) -> [UIBarButtonItem] {
      var leading = back
      var trailing = pinned + more
      for button in buttons {
        if button.trailing { trailing += button.width } else { leading += button.width }
      }
      var overflow: [UIBarButtonItem] = []
      for rank in ranks {
        for button in buttons.reversed() where button.priority == rank {
          let action = button.item
          guard (button.trailing ? trailing : leading) > room,
            action.primaryAction != nil || action.menu != nil,
            action.customView == nil
          else { continue }
          overflow.append(action)
          if button.trailing { trailing -= button.width } else { leading -= button.width }
        }
      }
      return overflow
    }
    var overflow = collapse(reserving: more == nil ? 0 : 44)
    if more == nil && menu == nil && !overflow.isEmpty {
      // A leading action can add More beside trailing actions that fit without it.
      overflow = collapse(reserving: 44)
    }
    if more == nil && menu == nil && overflow.count == 1,
      let only = buttons.first(where: { $0.item === overflow[0] }),
      only.trailing && only.width <= 44
    {
      // Replacing a single icon with More would save no space.
      overflow.removeAll()
    }
    guard overflow != collapsed || destination !== menu && !overflow.isEmpty else { return }
    restore()
    guard !overflow.isEmpty else { return }
    collapsed = overflow
    if let menu, let base = menu.menu {
      destination = menu
      let commands = UIDeferredMenuElement.uncached { complete in
        complete(overflowCommands(overflow))
      }
      appended = commands
      menu.menu = base.replacingChildren(base.children + [commands])
    } else {
      original = more
      let next = UIDeferredMenuElement.uncached { complete in
        complete((more.map { [$0] } ?? []) + overflowCommands(overflow))
      }
      objc_setAssociatedObject(
        next, placementKey, projectedOverflow(item), .OBJC_ASSOCIATION_RETAIN_NONATOMIC)
      provider = next
      item.additionalOverflowItems = next
    }
    for button in collapsed { button.isHidden = true }
  }

  func restore() {
    if let appended, let destination, let menu = destination.menu,
      menu.children.contains(where: { $0 === appended })
    {
      destination.menu = menu.replacingChildren(menu.children.filter { $0 !== appended })
    }
    appended = nil
    if let provider, owner?.additionalOverflowItems === provider {
      owner?.additionalOverflowItems = original
    }
    destination = nil
    original = nil
    provider = nil
    for button in collapsed { button.isHidden = false }
    collapsed = []
  }
}
