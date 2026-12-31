import UIKit

@inline(__always) private func spokenHint<T: StringProtocol>(_ advice: T) -> String? {
  advice.isEmpty ? nil : String(advice)
}

/// The description of an element, the names that Voice Control takes for it, where a touch of
/// VoiceOver starts in it, and the value of a button. The point is a share of the width and an
/// offset, then the same of the height.
func accessAdvice(_ scene: Snapshot, _ id: UInt32) -> (
  hint: String?, names: [String]?, points: [Substring], value: String?
) {
  let row = stringBytes {
    exact_snapshot_side_text(scene.raw, SceneTable.advisorytitle.rawValue, UInt64(id), $0)
  }
  let parts = row.split(separator: "\u{1}", maxSplits: 3, omittingEmptySubsequences: false)
  let names = parts.dropFirst().first?.split(separator: "\n").compactMap(\.removingPercentEncoding)
  let points = parts.dropFirst(2).first?.split(separator: "\n", omittingEmptySubsequences: false)
  return (
    spokenHint(parts[0]), names,
    points ?? [],
    parts.dropFirst(3).first.map(String.init)
  )
}

@MainActor func applyAccessAdvice(_ view: NSObject, _ node: ExactSceneNode, _ scene: Snapshot) {
  let (hint, names, points, value) = accessAdvice(scene, node.node)
  if node.kind != SceneKind.nativeview.rawValue { view.accessibilityHint = hint }
  view.accessibilityUserInputLabels = names
  placeTouch(view, points.first.flatMap(coordinates))
  let locations = points.dropFirst()
  view.accessibilityDragSourceDescriptors = descriptors(locations, "drag", view)
  view.accessibilityDropPointDescriptors = descriptors(locations, "drop", view)
  // Any other element keeps the value that its control gives it.
  if let value, (view as? UIButton)?.configuration?.showsActivityIndicator != true {
    view.accessibilityValue = value.isEmpty ? nil : value
  }
}

/// The value of a button when no spinner speaks for it.
@MainActor func authoredValue(_ host: SessionView, _ id: UInt32) -> String? {
  host.snapshot.flatMap { accessAdvice($0, id).value }.flatMap { $0.isEmpty ? nil : $0 }
}

@MainActor func clearAccessOptions(_ view: NSObject) {
  view.accessibilityUserInputLabels = nil
  view.accessibilityValue = nil
  view.accessibilityDragSourceDescriptors = nil
  view.accessibilityDropPointDescriptors = nil
  placeTouch(view, nil)
}

private func coordinates(_ text: Substring) -> [CGFloat]? {
  let numbers = text.split(separator: " ").compactMap { Double($0) }
  return numbers.count == 4 ? numbers.map { CGFloat($0) } : nil
}

@MainActor private func descriptors(
  _ lines: ArraySlice<Substring>, _ kind: String, _ element: NSObject
) -> [UIAccessibilityLocationDescriptor]? {
  let result = lines.compactMap { line -> UIAccessibilityLocationDescriptor? in
    let fields = line.split(separator: " ", maxSplits: 5)
    guard fields.count == 6, fields[0] == kind,
      let point = coordinates(line[fields[1].startIndex..<fields[4].endIndex])
    else { return nil }
    return DragLocation(String(fields[5]), point, element)
  }
  return result.isEmpty ? nil : result
}

@MainActor private func dragContainer(_: some UIAccessibilityElement, _ parent: UIView) -> UIView? {
  parent
}

/// UIKit retains the descriptor across layout changes and holds its view weakly.
@MainActor private final class DragLocation: UIAccessibilityLocationDescriptor {
  private let position: [CGFloat]
  private weak var target: NSObject?

  init?(_ name: String, _ position: [CGFloat], _ target: NSObject) {
    let element = target as? UIAccessibilityElement
    guard let view = target as? UIView ?? element?.accessibilityContainer as? UIView else {
      return nil
    }
    self.target = target
    self.position = position
    super.init(attributedName: NSAttributedString(string: name), point: .zero, in: view)
  }

  // A viewless element and its frame follow the container that lists it.
  override var view: UIView? {
    guard let element = target as? UIAccessibilityElement else { return target as? UIView }
    guard let parent = element.accessibilityContainer as? UIView else { return nil }
    return dragContainer(element, parent)
  }

  override var point: CGPoint {
    guard let view else { return .zero }
    let bounds =
      (target as? UIAccessibilityElement)?.accessibilityFrameInContainerSpace ?? view.bounds
    return CGPoint(
      x: bounds.minX + bounds.width * position[0] + position[1],
      y: bounds.minY + bounds.height * position[2] + position[3])
  }
}

@MainActor @inline(__always) private func keepInlineTouch<T: NSObject>(_: T, _: [CGFloat]?) -> Bool
{ false }

/// UIKit asks for the point when VoiceOver acts, so it follows a scroll and a new size.
@MainActor private func placeTouch(_ view: NSObject, _ point: [CGFloat]?) {
  if keepInlineTouch(view, point) { return }
  guard #available(iOS 17, *) else { return }
  view.accessibilityActivationPointBlock = point.map { point in
    { [weak view] in
      let frame = view?.accessibilityFrame ?? .zero
      return CGPoint(
        x: frame.minX + frame.width * point[0] + point[1],
        y: frame.minY + frame.height * point[2] + point[3])
    }
  }
}
