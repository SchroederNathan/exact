import Foundation
import ObjectiveC
import QuartzCore

// Keep the layer on the mounted view. UIKit can replace its paint carrier
// between commits and AppKit can defer drawing to updateLayer.
@MainActor final class NativeGradient {
  private static let token = NSObject()
  private static let key = UnsafeRawPointer(Unmanaged.passUnretained(token).toOpaque())

  private let layer = CAGradientLayer()
  private var source = ExactSceneLinearGradient()
  private var scheme: Bool?

  static func current(_ view: AnyObject) -> NativeGradient? {
    objc_getAssociatedObject(view, key) as? NativeGradient
  }

  static func clear(_ view: AnyObject) {
    guard let fill = current(view) else { return }
    fill.layer.removeFromSuperlayer()
    objc_setAssociatedObject(view, key, nil, .OBJC_ASSOCIATION_RETAIN_NONATOMIC)
  }

  static func configure(_ view: AnyObject, _ snapshot: Snapshot, _ id: UInt32) {
    guard let row: ExactSceneLinearGradient = snapshot.row(id, .lineargradient) else {
      clear(view)
      return
    }
    let fill: NativeGradient
    if let mounted = current(view) {
      let unchanged = withUnsafeBytes(of: mounted.source) { old in
        withUnsafeBytes(of: row) { old.elementsEqual($0) }
      }
      if unchanged { return }
      fill = mounted
    } else {
      fill = NativeGradient()
      objc_setAssociatedObject(view, key, fill, .OBJC_ASSOCIATION_RETAIN_NONATOMIC)
    }
    fill.source = row
    fill.scheme = nil
  }

  func refresh(dark: Bool) {
    guard let owner = layer.superlayer else { return }
    if scheme != dark || layer.frame != owner.bounds || owner.sublayers?.first !== layer {
      paint(owner, dark: dark)
    }
  }

  func paint(_ owner: CALayer, dark: Bool) {
    CATransaction.begin()
    CATransaction.setDisableActions(true)
    defer { CATransaction.commit() }
    if scheme != dark {
      // Paint ranks double signed 32-bit z-indices. A scroller can also subtract its highest rank.
      layer.zPosition = -CGFloat(1 << 34)
      layer.startPoint = CGPoint(x: CGFloat(source.start_x), y: CGFloat(source.start_y))
      layer.endPoint = CGPoint(x: CGFloat(source.end_x), y: CGFloat(source.end_y))
      let ramp = dark ? source.dark : source.light
      withUnsafeBytes(of: ramp.stops) { bytes in
        let buffer = bytes.bindMemory(to: ExactSceneGradientStop.self)
        guard (2...buffer.count).contains(Int(ramp.count)) else {
          layer.colors = nil
          layer.locations = nil
          return
        }
        let stops = buffer.prefix(Int(ramp.count))
        layer.colors = stops.map {
          let n = $0.rgba
          return CGColor(
            srgbRed: CGFloat(n >> 24) / 255, green: CGFloat(n >> 16 & 255) / 255,
            blue: CGFloat(n >> 8 & 255) / 255, alpha: CGFloat(n & 255) / 255)
        }
        layer.locations = stops.map { NSNumber(value: $0.at) }
      }
      scheme = dark
    }
    layer.frame = owner.bounds
    layer.contentsScale = owner.contentsScale
    layer.cornerRadius = owner.cornerRadius
    layer.maskedCorners = owner.maskedCorners
    layer.cornerCurve = owner.cornerCurve
    if let shape = owner as? CAShapeLayer {
      let mask = (layer.mask as? CAShapeLayer) ?? CAShapeLayer()
      mask.frame = layer.bounds
      mask.path = shape.path
      layer.mask = mask
    } else {
      layer.mask = nil
    }
    if layer.superlayer !== owner || owner.sublayers?.first !== layer {
      owner.insertSublayer(layer, at: 0)
    }
  }
}
