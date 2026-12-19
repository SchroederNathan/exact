import ObjectiveC
import UIKit

/// Opt-in UIKit multi-layer & `inset` `box-shadow` presenter (`P9` opt-in link unit,
/// `P12` session-scoped via associated object on `SessionView`, `LLP 1258.003` D2).
@MainActor
final class BoxShadowHost {
  private struct Carriers {
    var outer: [CALayer] = []
    var inset: [CALayer] = []
    weak var owner: UIView?
    var unregister: (() -> Void)?
    var dynamic = false
    var wire: String?
    var outerSpecs: [ShadowLayer] = []
    var insetSpecs: [ShadowLayer] = []
    var size = CGSize(width: -1, height: -1)
    var baseCorner: CGFloat = -1
    var dark = false, insetPainted = false

    @MainActor mutating func paint(for view: UIView, wireChanged: Bool = false) {
      let isDark = view.traitCollection.userInterfaceStyle == .dark
      guard wireChanged || dark != isDark else { return }
      dark = isDark
      func apply(_ layer: CALayer, _ spec: ShadowLayer) {
        let rgba = isDark ? spec.darkRgba : spec.lightRgba
        layer.shadowColor = CGColor(
          srgbRed: CGFloat((rgba >> 24) & 255) / 255, green: CGFloat((rgba >> 16) & 255) / 255,
          blue: CGFloat((rgba >> 8) & 255) / 255, alpha: 1)
        layer.shadowOpacity = Float(rgba & 255) / 255
        if wireChanged {
          layer.shadowOffset = CGSize(width: CGFloat(spec.offsetX), height: CGFloat(spec.offsetY))
          layer.shadowRadius = CGFloat(max(0, spec.blur)) * 0.5
        }
      }
      for (layer, spec) in zip(outer, outerSpecs.reversed()) { apply(layer, spec) }
      for (layer, spec) in zip(inset, insetSpecs) { apply(layer, spec) }
    }
  }

  private var entries: [UInt32: Carriers] = [:]
  private var pendingAppearance = false
  private static let token = NSObject()
  private static let key = UnsafeRawPointer(Unmanaged.passUnretained(token).toOpaque())

  static func attached(to view: SessionView) -> BoxShadowHost? {
    objc_getAssociatedObject(view, key) as? BoxShadowHost
  }
  static func ensure(on view: SessionView) -> BoxShadowHost {
    if let existing = attached(to: view) { return existing }
    let host = BoxShadowHost()
    objc_setAssociatedObject(view, key, host, .OBJC_ASSOCIATION_RETAIN_NONATOMIC)
    return host
  }
  static func detach(from view: SessionView) {
    guard let host = attached(to: view) else { return }
    for id in Array(host.entries.keys) { host.retire(id) }
    objc_setAssociatedObject(view, key, nil, .OBJC_ASSOCIATION_RETAIN_NONATOMIC)
  }

  fileprivate func sync(_ id: UInt32, on session: SessionView, snapshot: Snapshot) {
    guard let node = snapshot.node(id) else {
      retire(id)
      return
    }
    let wire = stringBytes {
      exact_snapshot_side_text(snapshot.raw, SceneTable.boxshadow.rawValue, UInt64(id), $0)
    }
    var entry = entries[id] ?? Carriers()
    let wireChanged = entry.wire != wire
    if wireChanged {
      guard let parsed = ShadowWire.decode(wire), !parsed.isEmpty else {
        retire(id)
        return
      }
      entry.wire = wire
      entry.dynamic = parsed.contains { $0.lightRgba != $0.darkRgba }
      entry.outerSpecs.removeAll(keepingCapacity: true)
      entry.insetSpecs.removeAll(keepingCapacity: true)
      for spec in parsed {
        if spec.inset { entry.insetSpecs.append(spec) } else { entry.outerSpecs.append(spec) }
      }
      entry.insetPainted = false
    }

    let paintLayer = session.layers[id]
    let targetView = session.views[id]
    let targetHostLayer: CALayer? = paintLayer ?? targetView?.layer
    while entry.outer.count > entry.outerSpecs.count {
      entry.outer.removeLast().removeFromSuperlayer()
    }
    while entry.outer.count < entry.outerSpecs.count {
      let l = CALayer()
      suppressLayerActions(l)
      (l.backgroundColor, l.masksToBounds) = (nil, false)
      if let owner = targetHostLayer {
        l.opacity = owner.opacity
        if let fade = owner.animation(forKey: "exact.opacity") {
          l.add(fade, forKey: "exact.opacity")
        }
      }
      entry.outer.append(l)
    }
    while entry.inset.count > entry.insetSpecs.count {
      entry.inset.removeLast().removeFromSuperlayer()
    }
    while entry.inset.count < entry.insetSpecs.count {
      let l = CALayer()
      suppressLayerActions(l)
      (l.masksToBounds, l.cornerCurve) = (true, .continuous)
      entry.inset.append(l)
    }

    let placement = session.placement(id)
    let frame = placement?.1 ?? node.frame
    let owner = targetView ?? placement?.0 ?? session
    entry.paint(for: owner, wireChanged: wireChanged)
    // UIKit can deliver an inherited scheme after the scene and scope walks have finished.
    let observed = entry.dynamic ? owner : nil
    if entry.owner !== observed {
      entry.unregister?()
      entry.unregister = nil
      entry.owner = observed
      if #available(iOS 17, *), let observed {
        let token = observed.registerForTraitChanges([UITraitUserInterfaceStyle.self]) {
          [weak self] (view: UIView, _) in
          guard self?.entries[id]?.owner === view else { return }
          self?.entries[id]?.paint(for: view)
        }
        entry.unregister = { [weak observed] in observed?.unregisterForTraitChanges(token) }
      } else if let observed {
        entry.unregister = observeAppearance(of: observed, on: session)
      }
    }
    let paint: ExactScenePaint? = snapshot.row(id, .paint)
    let baseCorner: CGFloat =
      paint.map {
        max(
          CGFloat(max(0, $0.top_left_x)), CGFloat(max(0, $0.top_right_x)),
          CGFloat(max(0, $0.bottom_right_x)), CGFloat(max(0, $0.bottom_left_x)))
      } ?? 0
    let sizeChanged = wireChanged || entry.size != frame.size
    let geometryChanged = sizeChanged || entry.baseCorner != baseCorner
    let z = targetHostLayer?.zPosition ?? 0
    let targetTransform = targetHostLayer?.transform

    // Render outer layers in reverse authored order so layer 0 paints topmost behind the box.
    for (layer, spec) in zip(entry.outer, entry.outerSpecs.reversed()) {
      session.frameLayer(layer, frame)
      if let targetTransform, !CATransform3DEqualToTransform(layer.transform, targetTransform) {
        layer.transform = targetTransform
      }
      if layer.zPosition != z { layer.zPosition = z }
      if geometryChanged {
        let spread = CGFloat(spec.spread)
        let shadowBounds = CGRect(origin: .zero, size: frame.size).insetBy(dx: -spread, dy: -spread)
        let corner = Self.clampedCorner(baseCorner, shadowBounds.size, spread)
        layer.shadowPath =
          corner <= 0 && shadowBounds.width > 0 && shadowBounds.height > 0
          ? CGPath(rect: shadowBounds, transform: nil)
          : UIBezierPath(roundedRect: shadowBounds, cornerRadius: corner).cgPath
      }
      if let paintLayer, let parent = paintLayer.superlayer {
        session.placeLayer(layer, below: paintLayer, in: parent)
      } else if let targetView, let parent = targetView.layer.superlayer {
        session.placeLayer(layer, below: targetView.layer, in: parent)
      } else if let target = placement?.0, layer.superlayer !== target.layer {
        target.layer.insertSublayer(layer, at: 0)
      }
    }

    // Keep inset carriers in authored order so the first inset paints on top, even after reuse.
    if let hostLayer = targetHostLayer, !entry.insetSpecs.isEmpty {
      let initInset = !entry.insetPainted
      let localBounds = CGRect(origin: .zero, size: frame.size)
      let clampedBase = Self.clampedCorner(baseCorner, localBounds.size, 0)
      for (layer, spec) in zip(entry.inset, entry.insetSpecs) {
        if sizeChanged || initInset { layer.frame = localBounds }
        if geometryChanged || initInset { layer.cornerRadius = clampedBase }
        if geometryChanged || initInset {
          let spread = CGFloat(spec.spread)
          let pad = max(CGFloat(spec.blur) * 2 + abs(spread) + 16, 32)
          let outerRect = localBounds.insetBy(
            dx: -pad - abs(CGFloat(spec.offsetX)), dy: -pad - abs(CGFloat(spec.offsetY)))
          let cutoutRect = localBounds.insetBy(dx: spread, dy: spread)
          // Only cast the shadow: Core Animation uses nonzero winding for shadowPath.
          let path = UIBezierPath(rect: outerRect)
          if !cutoutRect.isEmpty {
            let corner = max(
              0, min(clampedBase - spread, min(cutoutRect.width, cutoutRect.height) * 0.5))
            path.append(UIBezierPath(roundedRect: cutoutRect, cornerRadius: corner).reversing())
          }
          layer.shadowPath = path.cgPath
        }
        if layer.superlayer !== hostLayer { hostLayer.insertSublayer(layer, at: 0) }
      }
      entry.insetPainted = true
    } else {
      for l in entry.inset { l.removeFromSuperlayer() }
      entry.insetPainted = false
    }

    (entry.size, entry.baseCorner) = (frame.size, baseCorner)
    entries[id] = entry
  }

  func outerLayers(for id: UInt32) -> [CALayer] { entries[id]?.outer ?? [] }
  func syncTransform(_ transform: CATransform3D, for id: UInt32) {
    for layer in outerLayers(for: id) { layer.transform = transform }
  }
  func retire(_ id: UInt32) {
    guard !entries.isEmpty, let entry = entries.removeValue(forKey: id) else { return }
    entry.unregister?()
    for l in entry.outer { l.removeFromSuperlayer() }
    for l in entry.inset { l.removeFromSuperlayer() }
  }

  func refreshAppearance(on session: SessionView) {
    guard !entries.isEmpty else { return }
    for id in Array(entries.keys) {
      if session.snapshot?.row(id, .boxshadow) as ExactSceneBoxShadow? == nil {
        retire(id)
      } else if let owner = entries[id]?.owner {
        entries[id]?.paint(for: owner)
      }
    }
  }

  func refreshAppearance(_ id: UInt32, on session: SessionView) {
    guard let owner = entries[id]?.owner else { return }
    if #available(iOS 17, *) {
      owner.updateTraitsIfNeeded()
    } else {
      scheduleAppearance(on: session)
    }
  }

  // Before iOS 17 a view can only observe its own traits. Share one observer
  // between dynamic shadows under the same owner, including controller content.
  private final class AppearanceObserver: UIView {
    var users = 0
    weak var host: BoxShadowHost?
    weak var session: SessionView?

    override func traitCollectionDidChange(_ previous: UITraitCollection?) {
      super.traitCollectionDidChange(previous)
      if previous?.userInterfaceStyle != traitCollection.userInterfaceStyle, let session {
        host?.scheduleAppearance(on: session)
      }
    }
  }

  private func observeAppearance(of owner: UIView, on session: SessionView) -> () -> Void {
    let observer: AppearanceObserver
    if let existing = owner.subviews.first(where: { ($0 as? AppearanceObserver)?.host === self })
      as? AppearanceObserver
    {
      observer = existing
    } else {
      observer = AppearanceObserver()
      observer.isHidden = true
      observer.isUserInteractionEnabled = false
      owner.addSubview(observer)
      observer.host = self
      observer.session = session
    }
    observer.users += 1
    return { [weak observer] in
      guard let observer else { return }
      observer.users -= 1
      if observer.users == 0 {
        observer.host = nil
        observer.removeFromSuperview()
      }
    }
  }

  private func scheduleAppearance(on session: SessionView) {
    // Before trait observation, material content can still have the previous scheme while
    // its parent handles the change. Repaint once after UIKit updates the descendants.
    guard !pendingAppearance else { return }
    pendingAppearance = true
    DispatchQueue.main.async { [weak self, weak session] in
      guard let self, let session else { return }
      self.pendingAppearance = false
      self.refreshAppearance(on: session)
    }
  }
  private static func clampedCorner(_ base: CGFloat, _ size: CGSize, _ spread: CGFloat) -> CGFloat {
    base <= 0 ? 0 : min(max(0, base + spread), min(size.width, size.height) * 0.5)
  }
}

// The scope walk reaches shadow owners without a scoped paint layer.
@MainActor func refreshScopedShadow(_ session: SessionView, _ id: UInt32) {
  BoxShadowHost.attached(to: session)?.refreshAppearance(id, on: session)
}

extension SessionView {
  func syncBoxShadow(_ id: UInt32) {
    if let snapshot, snapshot.row(id, .boxshadow) as ExactSceneBoxShadow? != nil {
      BoxShadowHost.ensure(on: self).sync(id, on: self, snapshot: snapshot)
    } else {
      BoxShadowHost.attached(to: self)?.retire(id)
    }
  }
  func retireBoxShadow(_ id: UInt32) { BoxShadowHost.attached(to: self)?.retire(id) }
  func refreshBoxShadowAppearance() {
    BoxShadowHost.attached(to: self)?.refreshAppearance(on: self)
  }
  func syncBoxShadowTransform(_ id: UInt32, _ transform: CATransform3D) {
    BoxShadowHost.attached(to: self)?.syncTransform(transform, for: id)
  }
  func detachBoxShadowHost() { BoxShadowHost.detach(from: self) }
}
