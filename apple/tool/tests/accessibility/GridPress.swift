import UIKit

final class RightArrow: UIKey {
  override var keyCode: UIKeyboardHIDUsage { .keyboardRightArrow }
  override var characters: String { UIKeyCommand.inputRightArrow }
  override var charactersIgnoringModifiers: String { characters }
  override var modifierFlags: UIKeyModifierFlags { [] }
}

final class Letter: UIKey {
  var text = ""
  var code: UIKeyboardHIDUsage = .keyboardA
  override var keyCode: UIKeyboardHIDUsage { code }
  override var characters: String { text }
  override var charactersIgnoringModifiers: String { text }
  override var modifierFlags: UIKeyModifierFlags { [] }
}

final class GridPress: UIPress {
  var letter: Letter?
  var origin: UIResponder?
  override var phase: UIPress.Phase { .began }
  override var key: UIKey? { letter ?? RightArrow() }
  override var responder: UIResponder? { origin }
}

func enableKeyboardFocus(_ host: SessionView) {
  // Simulate keyboard focus already in use on a headless iPad without a preceding Tab.
  if #available(iOS 18, *) {
    let mode: @convention(block) (UIView) -> Int = { _ in
      UIFocusItemDeferralMode.never.rawValue
    }
    let implementation = imp_implementationWithBlock(mode)
    for case let view as UIControl in host.views.values {
      class_addMethod(
        type(of: view), NSSelectorFromString("focusItemDeferralMode"),
        implementation, "q@:")
    }
  }
}
