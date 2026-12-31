import AppKit

extension SceneNativeViewContainer: ExactButtonNavigation {
  var visitsButtons: Bool { macKeyboardNavigation || NSApp.isFullKeyboardAccessEnabled }
}

@MainActor func macNativeView(_ kind: UInt32, _ old: NSView?) -> NSView? {
  guard kind == SceneKind.nativeview.rawValue else { return nil }
  return old as? SceneNativeViewContainer ?? SceneNativeViewContainer(frame: .zero)
}

@MainActor func macNativeKeyView(_ view: NSView) -> NSView? {
  guard let container = view as? SceneNativeViewContainer, !container.blocked,
    let instance = container.instance, let key = instance.keyView,
    key.isDescendant(of: instance.view)
  else { return nil }
  return key
}

// A module can install or replace its key view between scene revisions.
// Check just the native slots on traversal, including those initially empty.
@MainActor struct MacNativeKeyViews {
  private struct Stop {
    let id: UInt32
    weak var target: NSView?
    weak var exit: NSView?
    let occupied: Bool
    var linked = false
  }
  private var stops: [Stop] = []

  func changed(_ resolve: (UInt32) -> NSView?) -> Bool {
    stops.contains { stop in
      let target = resolve(stop.id)
      return (stop.occupied && stop.target == nil) || target !== stop.target
        || target.map(macModuleExit) !== stop.exit
        || (stop.linked && stop.exit?.nextKeyView == nil)
    }
  }

  // A module can lose its successor and restore both endpoints between Tab presses.
  mutating func recordLinks() {
    for index in stops.indices {
      stops[index].linked = stops[index].exit?.nextKeyView != nil
    }
  }

  mutating func reset() { stops.removeAll(keepingCapacity: true) }

  mutating func record(_ id: UInt32, in host: SessionView, target: NSView?) {
    if host.views[id] is SceneNativeViewContainer {
      stops.append(
        Stop(id: id, target: target, exit: target.map(macModuleExit), occupied: target != nil))
    }
  }
}

func macModule(_ view: NSView) -> NSView? {
  sequence(first: view, next: \.superview).first { $0 is SceneNativeViewContainer }
}

/// Whether a module links two controls of its own.
func macModuleHolds(_ view: NSView, _ next: NSView) -> Bool {
  next !== view && macModule(view).map(next.isDescendant(of:)) == true
}

/// Keep a module's own Tab links when joining it to the next scene stop.
@MainActor func macModuleExit(_ entry: NSView) -> NSView {
  guard let container = macModule(entry) else { return entry }
  var seen = Set<ObjectIdentifier>()
  var end = entry
  seen.insert(ObjectIdentifier(entry))
  while let next = end.nextKeyView, next.isDescendant(of: container),
    seen.insert(ObjectIdentifier(next)).inserted
  {
    end = next
  }
  return end
}

@MainActor func linkMacKeyView(_ entry: NSView, to next: NSView) {
  let exit = macModuleExit(entry)
  exit.nextKeyView = exit === next && macModule(entry) != nil ? nil : next
}

/// The native view outside the Tab order that `view` is about to leave.
@MainActor func macNativeTabOrigin(
  _ host: SessionView, _ snapshot: Snapshot, _ view: NSView, forward: Bool
) -> UInt32? {
  guard let container = macModule(view),
    let id = host.views.first(where: { $0.value === container })?.key,
    (macTabRank(snapshot, id) ?? 0) < 0
  else { return nil }
  // The module can have another control of its own in this direction.
  let next = forward ? view.nextValidKeyView : view.previousValidKeyView
  return next.map { macModuleHolds(view, $0) } == true ? nil : id
}

/// AppKit's own controls follow their links before their window has a say, and a dialog and a
/// popover have plain windows.
@MainActor func prepareMacNativeTab(_ host: SessionView, _ event: NSEvent) {
  guard event.type == .keyDown, event.keyCode == 48, event.window === macInputWindow(host)
  else { return }
  host.rebuildKeyViewLoopIfNeeded()
  let forward = !event.modifierFlags.contains(.shift)
  guard let owner = event.window, let snapshot = host.snapshot,
    let responder = owner.firstResponder as? NSView
  else { return }
  let view = (responder as? NSTextView)?.delegate as? NSTextField ?? responder
  guard let id = macNativeTabOrigin(host, snapshot, view, forward: forward),
    let stop = host.contentStop(beside: id, in: snapshot, owner, forward: forward)
  else { return }
  // Link a module outside the cycle to its neighbour for this move alone.
  (forward ? macModuleExit(view) : stop).nextKeyView = forward ? stop : view
  host.keyViewLoopDirty = true
}

// A native child can choose its initial viewport when it enters a window.
// Give it the logical bounds even if the container's frame is scaled.
@MainActor func placeNewMacNativeView(
  _ view: NSView, _ frame: CGRect, _ id: UInt32, _ snapshot: Snapshot
) -> Bool {
  guard let container = view as? SceneNativeViewContainer, container.superview == nil else {
    return false
  }
  _ = placeMacView(container, frame, id, snapshot)
  container.fitChild()
  return true
}

@MainActor func configureMacNativeView(
  _ view: NSView, _ host: SessionView, _ node: ExactSceneNode, _ blocked: Bool
) throws -> Bool {
  guard let container = view as? SceneNativeViewContainer else { return false }
  container.blocked = blocked
  container.setAccessibilityIdentifier(host.testIds[node.node] ?? "")
  if let snapshot = host.snapshot {
    let clip: ExactSceneClipRect? = snapshot.row(node.node, .cliprect)
    if container.clipsToBounds != (clip != nil) { container.clipsToBounds = clip != nil }
    _ = SceneBoxView.paddingMask(container, clip, snapshot.row(node.node, .paint))
  }
  try host.syncNativeViewFace(node.node)
  return true
}

@MainActor func retireMacNativeView(_ view: NSView) {
  (view as? SceneNativeViewContainer)?.teardown()
}

extension SessionView {
  // A newer revision can replace the node before the first apply unwinds.
  func deferNativeView(_ container: SceneNativeViewContainer, _ id: UInt32) {
    let nonce = container.nonce
    queueNativeViewTurn(AppModuleHost.attached(to: self)) { [weak self, weak container] in
      guard let self, !retired, firstFrameTime != nil, let container,
        container.nonce == nonce, views[id] === container
      else { return }
      // A new view appears in its place, as it does inside an apply.
      CATransaction.begin()
      CATransaction.setDisableActions(true)
      defer { CATransaction.commit() }
      do {
        try syncNativeViewFace(id, accepted: true)
      } catch {
        presentRefusal(String(describing: error))
      }
    }
  }

  // A factory or setProps can emit before the current revision is acknowledged.
  // Recheck the mount when the main queue delivers it, including on row reuse.
  func deliverNativeViewEvent(nodeId: UInt32, kind: SceneNativeEvent, value: String) {
    guard let container = views[nodeId] as? SceneNativeViewContainer,
      let generation = snapshot?.node(nodeId)?.generation
    else { return }
    let nonce = container.nonce
    queueNativeViewTurn(AppModuleHost.attached(to: self)) { [weak self, weak container] in
      guard let self, !retired, let container, container.nonce == nonce else { return }
      flushPendingFocusOut()
      guard container.nonce == nonce, views[nodeId] === container else { return }
      _ = postNativeViewInput(nodeId, generation, kind, value)
    }
  }

  func postNativeViewInput(
    _ id: UInt32, _ generation: UInt32, _ kind: SceneNativeEvent, _ value: String
  ) -> Bool {
    guard !retired, let session, let snapshot, snapshot.node(id)?.generation == generation else {
      return false
    }
    let target = ExactSceneTarget(
      revision: snapshot.header.revision, node: id, generation: generation)
    let accepted = postAppNativeEvent(session, target, kind.rawValue, value, snapshot)
    take()  // A refused payload is reported here.
    return accepted
  }
}

// Keep the overlays out of the live hierarchy until the synchronous draw.
@MainActor private final class MacNativePictures {
  private var draw: (() -> Void)?
  private var pending = 1
  private var timer: Timer?
  private let host: SessionView
  private let content: NSView
  private typealias Restore = () -> Void
  private var pictures: [() -> Restore?] = []

  init(_ host: SessionView, _ content: NSView, _ draw: @escaping () -> Void) {
    self.host = host
    self.content = content
    self.draw = draw
  }

  func capture(_ views: [SceneNativeViewContainer]) {
    let deadline = Date().addingTimeInterval(2)
    for container in views {
      guard let instance = container.instance else { continue }
      pending += 1
      let nonce = container.nonce
      let bounds = container.bounds
      var answered = false
      instance.snapshot { [weak self, weak container, weak content] image in
        guard let self, draw != nil, !answered else { return }
        answered = true
        if let image {
          pictures.append { [weak container, weak content] in
            guard let container, let content, container.nonce == nonce, container.bounds == bounds,
              container.isDescendant(of: content), container.shown,
              let child = container.instance?.view, child.superview === container
            else { return nil }
            let overlay = NSImageView(frame: bounds)
            overlay.imageScaling = .scaleAxesIndependently
            overlay.image = image
            // Keep the first responder in place while drawing transparent pixels.
            let alpha = child.alphaValue
            child.alphaValue = 0
            container.addSubview(overlay)
            return {
              overlay.removeFromSuperview()
              child.alphaValue = alpha
            }
          }
        }
        answeredOne()
      }
    }
    // Hold one count until even the last synchronous provider has returned.
    answeredOne()
    guard draw != nil else { return }
    let timer = Timer(fire: deadline, interval: 0, repeats: false) { _ in
      MainActor.assumeIsolated { self.finish() }
    }
    self.timer = timer
    RunLoop.main.add(timer, forMode: .common)
  }

  private func answeredOne() {
    pending -= 1
    if pending == 0 { finish() }
  }

  private func finish() {
    guard let draw else { return }
    self.draw = nil
    timer?.invalidate()
    timer = nil
    let current = !host.retired && host.snapshotContent === content
    let restore = current ? pictures.compactMap { $0() } : []
    pictures.removeAll()
    defer { for undo in restore { undo() } }
    draw()
  }
}

extension SessionView {
  func withNativePictures(for png: URL?, _ draw: @escaping () -> Void) {
    guard png != nil else { return draw() }
    let content = snapshotContent
    content.layoutSubtreeIfNeeded()
    let containers = views.values.compactMap { view -> SceneNativeViewContainer? in
      guard let container = view as? SceneNativeViewContainer,
        container.shown, container.isDescendant(of: content), !container.visibleRect.isEmpty
      else { return nil }
      return container
    }
    MacNativePictures(self, content, draw).capture(containers)
  }
}
