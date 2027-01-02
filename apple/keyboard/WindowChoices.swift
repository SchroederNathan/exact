import UIKit

private enum ChoiceMount {}
private var mountKey: UnsafeRawPointer {
  unsafeBitCast(ChoiceMount.self, to: UnsafeRawPointer.self)
}

@MainActor func settlingChoice(_ host: SessionView) -> Bool {
  objc_getAssociatedObject(host, mountKey) != nil
}

@MainActor func seekChoice(
  _ host: SessionView, _ scene: Snapshot, _ stop: FocusStop, _ value: String
) -> Bool {
  guard let target = scene.nativeTarget(stop.id) else { return false }
  guard host.postNativeInput(target, .controlchange, value: value) else { return false }
  // Another letter can arrive in the same input turn. Give the new row
  // focus before UIKit chooses the responder for that letter.
  objc_setAssociatedObject(host, mountKey, true, .OBJC_ASSOCIATION_RETAIN_NONATOMIC)
  defer { objc_setAssociatedObject(host, mountKey, nil, .OBJC_ASSOCIATION_RETAIN_NONATOMIC) }
  host.runPosted(shown: true, activation: true, immediately: true)
  // The keyboard look belongs to the focus command in the posted revision.
  return false
}
