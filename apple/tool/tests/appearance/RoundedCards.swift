import UIKit

struct Revision {
  var transforms: [ExactSceneTransform] = []
  var positions: [ExactScenePosition] = []
  var removals: [ExactSceneRemoval] = []
}

typealias SceneImageView = UIImageView
extension UIImageView {
  func clipCorners(from _: CALayer?) {}
}

struct LinkMenu {
  typealias PreviewID = NSString
  let id: UInt32
  let view: UIView?
}
extension Snapshot {
  func role(_: UInt32) -> SceneRole { .none }
}
extension SessionView {
  func contextMenuInteraction(
    _ interaction: UIContextMenuInteraction, configuration: UIContextMenuConfiguration,
    highlightPreviewForItemWithIdentifier identifier: NSCopying
  ) -> UITargetedPreview? { nil }

  func card(_ id: UInt32, _ frame: CGRect, dark: Bool = false) -> SceneBox {
    let scene = snapshot!
    let box = SceneBox(frame: frame)
    addSubview(box)
    views[id] = box
    box.host = self
    box.tag = Int(id)
    var node = ExactSceneNode()
    (node.node, node.width, node.height) = (id, Float(frame.width), Float(frame.height))
    var clip = ExactSceneClipRect()
    (clip.width, clip.height) = (node.width, node.height)
    var p = ExactScenePaint()
    let fill: UInt32 = dark ? 0x2020_20ff : 0xffff_ffff
    (p.background_light, p.background_dark) = (fill, fill)
    (p.top_left_x, p.top_left_y, p.top_right_x, p.top_right_y) = (18, 18, 18, 18)
    (p.bottom_left_x, p.bottom_left_y, p.bottom_right_x, p.bottom_right_y) = (18, 18, 18, 18)
    (scene.nodes[id], scene.clips[id], scene.paints[id]) = (node, clip, p)
    style(id)
    return box
  }

  func put(_ id: UInt32, _ view: UIView, in parent: UInt32, kind: SceneKind) {
    let scene = snapshot!
    if view.superview !== views[parent] { views[parent]!.addSubview(view) }
    views[id] = view
    view.tag = Int(id)
    var n = ExactSceneNode()
    (n.node, n.kind) = (id, kind.rawValue)
    (n.x, n.y) = (Float(view.frame.minX), Float(view.frame.minY))
    (n.width, n.height) = (Float(view.bounds.width), Float(view.bounds.height))
    scene.nodes[id] = n
    scene.childIDs[parent] = [id]
  }

  func settle(_ id: UInt32) {
    settleRoundedClips(self, [id])
  }
}

@MainActor func cornerCurveHook(_ host: SessionView, _ id: UInt32) -> CALayerCornerCurve {
  let row: ExactSceneTransform? = host.snapshot?.row(id, .transform)
  return row?.continuous == 1 ? .continuous : .circular
}

@MainActor func paddedCards() -> SessionView {
  let host = SessionView(frame: CGRect(x: 0, y: 0, width: 400, height: 760))
  let scene = host.snapshot!
  for i in 0..<11 {
    let id = UInt32(i + 1)
    _ = host.card(id, CGRect(x: 20, y: 80 + i * 62, width: 350, height: 54))
    let label = UILabel(frame: CGRect(x: 20, y: 10, width: 280, height: 34))
    label.text = "Padded content \(id)"
    host.put(id + 20, label, in: id, kind: .text)
  }
  let ids = Set(scene.nodes.keys)
  settleRoundedClips(host, ids)
  return host
}

@MainActor func checkRevisions() {
  let host = paddedCards()
  let scene = host.snapshot!
  let box = host.views[1] as! SceneBox
  func mask(_ expected: Bool, _ step: String) {
    guard box.layer.masksToBounds == expected, box.layer.cornerRadius == 18 else {
      fputs("wrong rounded clip at \(step)", stderr)
      exit(6)
    }
  }
  for id: UInt32 in 1...11 {
    let card = host.views[id]!
    precondition(!card.layer.masksToBounds && card.clipsToBounds, "padded card \(id)")
  }
  precondition(inBoundsClipCutout(box, CGPoint(x: 1, y: 1)))
  precondition(!inBoundsClipCutout(box, CGPoint(x: 20, y: 20)))
  host.refreshStyles()
  mask(false, "appearance change")
  host.style(1)
  mask(true, "restyled before placement")
  host.settle(1)
  mask(false, "placed")
  let child = host.views[21]!
  var transition = ExactSceneTransform()
  (transition.node, transition.transitions) = (21, 1)
  scene.extra[21] = [.transform: transition]
  settleRoundedClips(host, [], [], [], Revision(transforms: [transition]))
  mask(true, "transition-only revision")
  var continuous = ExactSceneTransform()
  (continuous.node, continuous.continuous) = (1, 1)
  box.layoutIfNeeded()
  settleRoundedClips(host, [], [], [])
  precondition(!box.layer.needsLayout(), "idle transition requested layout")
  scene.extra[21] = nil
  var removal = ExactSceneRemoval()
  (removal.table, removal.key) = (SceneTable.transform.rawValue, 21)
  settleRoundedClips(host, [], [], [], Revision(removals: [removal]))
  mask(false, "removed transition")
  scene.extra[1] = [.transform: continuous]
  host.shapeCorners(1)
  settleRoundedClips(host, [], [], [], Revision(transforms: [continuous]))
  mask(true, "continuous corner")
  scene.extra[1] = nil
  host.shapeCorners(1)
  var tight = ExactSceneTextStyle()
  (tight.line_height_set, tight.line_height) = (1, 8)
  var loose = tight
  loose.line_height = Float(bitPattern: 0xa064_8000)
  scene.extra[21] = [.textstyle: loose]
  host.settle(1)
  mask(false, "loose leading")
  scene.extra[21] = nil
  var symbol = ExactSceneImageSource()
  symbol.kind = 2
  var fit = ExactSceneImageStyle()
  fit.fit = 4
  var extended = ExactSceneImageStyle()
  extended.extend = 1
  var press = ExactScenePressFeedback()
  (press.flags, press.scale) = (4, 1.2)
  var shift = ExactSceneTransform()
  shift.tx = 12
  func track(_ flags: UInt32) -> ExactSceneKeyframeAnim {
    var row = ExactSceneKeyframeAnim()
    row.flags = flags
    return row
  }
  scene.extra[1] = [.keyframeanim: track(1)]
  host.settle(1)
  mask(true, "card animation")
  scene.extra[1] = nil
  let cases: [(String, SceneTable, Any)] = [
    ("shadow", .boxshadow, ExactSceneBoxShadow()), ("transform", .transform, shift),
    ("gesture", .gesture, ExactSceneGesture()), ("press", .pressfeedback, press),
    ("keyframes", .keyframeanim, track(3)), ("enter", .keyframeanim, track(1)),
    ("exit", .keyframeanim, track(2)),
    // Timeline sources differ in the wire payload. Either row must keep the mask.
    ("scroll or drag timeline", .keyframeanim, track(1)),
    ("line height", .textstyle, tight), ("glass", .material, ExactSceneMaterial()),
  ]
  for (name, table, value) in cases {
    scene.extra[21] = [table: value]
    settleRoundedClips(host, [21], [1], [])
    mask(true, name)
    scene.extra[21] = nil
    host.settle(1)
    mask(false, "removed \(name)")
  }
  child.removeFromSuperview()
  let image = UIImageView(frame: CGRect(x: 0, y: 0, width: 24, height: 24))
  for (x, clipped) in [(0, true), (20, false), (0, true)] {
    image.frame.origin.x = CGFloat(x)
    host.put(21, image, in: 1, kind: .image)
    settleRoundedClips(host, [21], [1], [21])
    mask(clipped, "image x=\(x)")
  }
  image.frame = box.bounds.insetBy(dx: 16, dy: 16)
  host.put(21, image, in: 1, kind: .image)
  host.settle(1)
  mask(false, "padded image")
  image.contentMode = .center
  host.settle(1)
  mask(true, "unclipped centre image")
  image.contentMode = .scaleAspectFit
  host.put(21, image, in: 1, kind: .image)
  let imageCases: [(String, SceneTable, Any)] = [
    ("symbol", .imagesource, symbol), ("fit", .imagestyle, fit), ("edges", .imagestyle, extended),
  ]
  for (name, table, value) in imageCases {
    scene.extra[21] = [table: value]
    host.settle(1)
    mask(true, name)
  }
  scene.extra[21] = nil
  for extra in [CAShapeLayer(), CALayer()] {
    box.layer.addSublayer(extra)
    host.settle(1)
    mask(true, "outline, outside border or exit snapshot")
    extra.removeFromSuperlayer()
  }
  for kind: SceneKind in [.nativeview, .canvas, .scroll, .video] {
    scene.nodes[21]?.kind = kind.rawValue
    host.settle(1)
    mask(true, "kind \(kind)")
  }
  image.removeFromSuperview()
  let row = SceneBox(frame: box.bounds)
  host.put(21, row, in: 1, kind: .box)
  host.put(41, child, in: 21, kind: .text)
  var site = ExactSceneSite()
  site.grouped_edges = 1
  scene.extra[21] = [.site: site]
  host.settle(1)
  mask(false, "nested padded text")
  #if targetEnvironment(macCatalyst)
    let path = cardOutline(box, row)
  #else
    let window = UIWindow(frame: host.bounds)
    window.addSubview(host)
    let preview = rowPreview(host, LinkMenu(id: 41, view: child), scene, "open")
    let path = preview?.parameters.visiblePath
  #endif
  precondition(
    path?.contains(CGPoint(x: 1, y: 1)) == false && path?.contains(CGPoint(x: 40, y: 20)) == true)
  scene.extra[41] = [.keyframeanim: track(1)]
  settleRoundedClips(host, [41], [21, 1], [])
  mask(true, "nested motion")
}

@MainActor
func roundedCards(dark: Bool, reference: Bool) -> SessionView {
  let host = SessionView(frame: CGRect(x: 0, y: 0, width: 300, height: 216))
  host.backgroundColor = .gray
  for i in 0..<12 {
    let id = UInt32(i + 1)
    let frame = CGRect(x: i % 3 * 100 + 4, y: i / 3 * 54 + 3, width: 92, height: 48)
    let box = host.card(id, frame, dark: dark)
    let child: UIView
    let kind: SceneKind
    switch i {
    case 0:
      let text = UILabel()
      text.text = "Card"
      text.textColor = dark ? .white : .black
      (child, kind) = (text, .text)
    case 4: (child, kind) = (SceneControl(), .pressable)
    case 7: (child, kind) = (SceneBox(), .box)
    case 10: (child, kind) = (UIScrollView(), .scroll)
    default: (child, kind) = (UIImageView(), .image)
    }
    child.frame = CGRect(x: 20, y: 10, width: 50, height: 24)
    if i != 0 { child.backgroundColor = .orange }
    box.addSubview(child)
    switch i {
    case 1: child.frame.origin = .zero
    case 2:
      child.layer.shadowOpacity = 1
      child.layer.shadowOffset = CGSize(width: -20, height: -10)
    case 3: child.transform = CGAffineTransform(rotationAngle: 0.6)
    case 4:
      (child as! SceneControl).isHighlighted = true
      child.transform = CGAffineTransform(translationX: -20, y: -10)
    case 5:
      let track = CABasicAnimation(keyPath: "backgroundColor")
      track.fromValue = UIColor.blue.cgColor
      track.toValue = UIColor.red.cgColor
      track.duration = 60
      child.layer.speed = 0
      child.layer.add(track, forKey: "fill")
    case 6:
      child.frame.origin = .zero
      host.put(id + 20, child, in: id, kind: .image)
      host.settle(id)
      precondition(box.layer.masksToBounds)
      child.removeFromSuperview()
      child.frame.origin = CGPoint(x: 20, y: 10)
      box.addSubview(child)
    case 7:
      let inner = UIImageView(frame: child.bounds.insetBy(dx: -12, dy: -12))
      inner.backgroundColor = .blue
      child.addSubview(inner)
      child.clipsToBounds = true
    case 8: child.frame = CGRect(x: 0, y: 20, width: 92, height: 8)
    case 9: child.frame.origin.x = -1
    case 11: child.frame.origin = CGPoint(x: 6, y: 6)
    default: break
    }
    host.put(id + 20, child, in: id, kind: kind)
    if i == 7 { host.put(id + 40, child.subviews[0], in: id + 20, kind: .image) }
    host.settle(id)
    let clipped = ![0, 6, 8].contains(i)
    precondition(box.layer.masksToBounds == clipped, "unexpected mask on card \(i)")
    if reference { box.layer.masksToBounds = true }
  }
  host.layoutIfNeeded()
  return host
}

@MainActor
func checkRoundedCards() {
  for dark in [false, true] {
    func pixels(_ reference: Bool) -> [UInt32] {
      let host = roundedCards(dark: dark, reference: reference)
      var data = [UInt32](repeating: 0, count: 300 * 216)
      data.withUnsafeMutableBytes { bytes in
        let context = CGContext(
          data: bytes.baseAddress, width: 300, height: 216, bitsPerComponent: 8,
          bytesPerRow: 1200, space: CGColorSpaceCreateDeviceRGB(),
          bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue)!
        host.layer.render(in: context)
      }
      return data
    }
    let actual = pixels(false)
    let expected = pixels(true)
    for i in actual.indices where actual[i] != expected[i] {
      let x = abs(CGFloat(i % 100) - 49.5) - 28
      let y = abs(CGFloat(i / 300 % 54) - 26.5) - 6
      precondition(x > 0 && y > 0 && abs(hypot(x, y) - 18) <= 1, "pixel \(i), dark \(dark)")
    }
  }
}
