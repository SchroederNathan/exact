extension ExactMacAppDelegate {
  @MainActor func exerciseWindow() {
    applicationDidFinishLaunching(Notification(name: NSApplication.didFinishLaunchingNotification))
    guard let window, let host = sessionView else { fatalError("missing window") }
    func id(_ name: String) -> UInt32 { host.testIds.first { $0.value == name }!.key }
    func view(_ name: String) -> NSView { host.views[id(name)]! }
    let sheet = view("sheet")

    func check(_ lit: Bool) {
      window.displayIfNeeded()
      let image = sheet.bitmapImageRepForCachingDisplay(in: sheet.bounds)!
      sheet.cacheDisplay(in: sheet.bounds, to: image)
      let scale = CGFloat(image.pixelsWide) / sheet.bounds.width
      for name in lit ? ["caption", "trim", "reader", "corners"] : ["caption"] {
        let label = view(name)
        let row = sheet.convert(label.bounds, from: label)
        var red = 0
        var soft = 0
        var black = 0
        var inkY = 0
        var shadowY = 0
        for y in Int(row.minY * scale)..<Int(row.maxY * scale) {
          for x in 0..<image.pixelsWide {
            let pixel = image.colorAt(x: x, y: y)!.usingColorSpace(.sRGB)!
            if pixel.redComponent < 0.5 {
              black += 1
              inkY += y
            }
            let strength = pixel.redComponent - pixel.greenComponent
            if strength > 0.1 && CGFloat(x) > 60 * scale {
              red += 1
              shadowY += y
              if strength < 0.5 { soft += 1 }
            }
          }
        }
        precondition(black > 100, "no digits on \(name)")
        if !lit {
          precondition(red == 0, "shadow left after none")
          continue
        }
        // The shadow lies entirely outside the narrow label with uneven corners.
        let dy = (CGFloat(shadowY) / CGFloat(red) - CGFloat(inkY) / CGFloat(black)) / scale
        if red < 100 || soft < 80 || abs(dy - 28) > 2 {
          fatalError("\(name) ink=\(black) red=\(red) soft=\(soft) dy=\(dy)")
        }
      }
    }
    check(true)
    CATransaction.flush()
    CATransaction.begin()
    CATransaction.setDisableActions(false)
    let layers = view("caption").layer!.sublayers!
    for ink in (layers + layers.flatMap { $0.sublayers ?? [] }) where ink.contents != nil {
      for key in ["contents", "shadowColor", "shadowOpacity", "shadowOffset", "shadowRadius"] {
        precondition(ink.action(forKey: key) == nil, "implicit animation for \(key)")
      }
    }
    CATransaction.commit()
    precondition(host.performAccessiblePress(id("clear")))
    check(false)
    let trim = view("trim") as! SceneTextView
    trim.applyTextBox(nil)
    trim.updateLayer()
    var style = ExactSceneTextStyle()
    style.trim = SceneKernelTextBoxTrim.trimend.rawValue
    style.edge = SceneKernelTextBoxEdge.textalphabetic.rawValue
    trim.applyTextBox(style)
    trim.updateLayer()
    let faces = trim.layer!.sublayers!.filter { $0.contents != nil }
    precondition(faces.count == 1, "trim left a second copy of the digits")
    var pool = MacRetiredViews()
    pool.save(view("reuse"))
    precondition(!pool.isEmpty, "shadow prevented label reuse")
  }
}
