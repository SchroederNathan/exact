import UIKit

@MainActor private func diameter(_ touch: UITouch) -> CGFloat {
  guard touch.type != .indirectPointer, touch.majorRadius > 0 else { return 1 }
  return 2 * touch.majorRadius
}

@MainActor struct MenuFacts {
  private var size: CGFloat?

  mutating func sample(_ touch: UITouch) { size = diameter(touch) }

  func forView(_ view: UIView, observedBy recognizer: UIGestureRecognizer) -> Self {
    view.window === recognizer.view ? self : Self()
  }

  func flags(_ held: UIKeyModifierFlags, _ flags: Int) -> Int {
    size != nil && held.contains(.alphaShift) ? flags | 64 : flags
  }

  func value(_ point: String) -> String { "\(point)|\(size ?? 1),0,0" }
}

/// UIKit can replace several moves before the display link sends one. Measure from
/// the last point sent, starting at the press even without a pointerdown action.
@MainActor struct TouchFacts {
  private var origin = CGPoint.zero
  private var previous = CGPoint.zero
  private var current = CGPoint.zero
  private var hit = CGPoint.zero
  private var captured = false
  private var size: CGFloat = 1

  mutating func sample(
    _ touch: UITouch, _ local: CGPoint, _ client: CGPoint, _ began: Bool,
    on recognizer: UIGestureRecognizer
  ) {
    if began {
      origin = client
      previous = client
      captured = false
    }
    if began || touch.type == .indirectPointer || touch.type == .pencil {
      // Scene hit testing adds the scroll offset to the point in the visible box.
      let origin = recognizer.view?.bounds.origin ?? .zero
      hit = CGPoint(x: local.x - origin.x, y: local.y - origin.y)
    }
    current = client
    size = diameter(touch)
  }

  static func locks(_ held: UIKeyModifierFlags) -> Int { held.contains(.alphaShift) ? 64 : 0 }

  mutating func value(_ point: String, _ drags: Bool) -> String {
    var value = "\(point)|\(size),\(current.x - previous.x),\(current.y - previous.y)"
    previous = current
    if !captured { value += ",\(hit.x),\(hit.y)" }
    // As on the web, capture takes effect on the event after the drag crosses four points.
    if drags && hypot(current.x - origin.x, current.y - origin.y) > 4 { captured = true }
    return value
  }
}
