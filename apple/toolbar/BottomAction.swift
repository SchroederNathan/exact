import UIKit

private final class BottomAction: UIButton {
  weak var item: UIBarButtonItem?

  override var accessibilityIdentifier: String? {
    get { item?.accessibilityIdentifier }
    set {}
  }
}

@MainActor func isBottomAction(_ item: UIBarButtonItem) -> Bool {
  item.customView is BottomAction
}

@MainActor func showBottomAction(_ item: UIBarButtonItem, title: String) {
  guard !title.isEmpty, let image = item.image, let action = item.primaryAction,
    item.menu == nil
  else { return }

  action.title = item.title ?? title
  action.image = image
  if !item.isEnabled { action.attributes.insert(.disabled) }
  item.menuRepresentation = action

  let button = BottomAction()
  button.item = item
  button.tintColor = item.tintColor
  button.configuration = bottomFace(item, title, image)
  button.addAction(action, for: .primaryActionTriggered)
  button.isEnabled = item.isEnabled
  button.isAccessibilityElement = true
  button.accessibilityLabel = item.accessibilityLabel
  button.setContentCompressionResistancePriority(.defaultLow, for: .horizontal)
  item.customView = button
}

@MainActor func refreshBottomAction(_ item: UIBarButtonItem, _ previous: UIBarButtonItem.Style) {
  guard let button = item.customView as? BottomAction else { return }
  button.tintColor = item.tintColor
  if item.style != previous, let title = button.configuration?.title, let image = item.image {
    button.configuration = bottomFace(item, title, image)
  }
}

@MainActor private func bottomFace(_ item: UIBarButtonItem, _ title: String, _ image: UIImage)
  -> UIButton.Configuration
{
  var face = UIButton.Configuration.plain()
  if #available(iOS 26, *), item.style == .prominent { face = .prominentGlass() }
  face.image = image
  face.imagePadding = 6
  face.title = title
  face.titleLineBreakMode = .byTruncatingTail
  return face
}
