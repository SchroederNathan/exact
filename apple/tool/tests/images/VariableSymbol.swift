extension ImageLoadMain {
  static func checkVariableSymbol() {
    checkSymbolModes()
    checkSymbol("wifi", variable: true)
    checkSymbol("star", variable: false)
  }

  /// A scale draws the symbol larger or smaller around the same line, and keeps the text style
  /// that makes the symbol follow the reader's text size.
  static func checkSymbolScale() {
    let font = UIFont.preferredFont(forTextStyle: .body)
    let config = UIImage.SymbolConfiguration(font: font)
    func image(_ scale: UInt32, grouped: Bool = false) -> UIImage {
      let view = SceneImageView(frame: CGRect(x: 0, y: 0, width: 48, height: 48))
      let host = SessionView(frame: view.bounds)
      host.addSubview(view)
      host.views[1] = view
      let snap = host.snapshot!
      snap.grouped = grouped
      snap.nodes[1] = ExactSceneNode(node: 1, generation: 1)
      snap.setSource(1, kind: 2, source: "star")
      snap.fonts[1] = font
      snap.styles[1] = ExactSceneImageStyle(fit: 2, symbol_rendering: 3 << 3 & ~(scale << 3))
      host.imageFace(1)
      snap.styles[1] = ExactSceneImageStyle(fit: 2, symbol_rendering: scale << 3)
      host.imageFace(1)
      if grouped {
        let list = UIListContentConfiguration.cell().imageProperties.preferredSymbolConfiguration!
        let expected =
          scale == 0
          ? list
          : list.applying(
            UIImage.SymbolConfiguration(scale: UIImage.SymbolScale(rawValue: Int(scale))!))
        check(view.preferredSymbolConfiguration == expected, "list overrode scale \(scale)")
        let reference = UIImageView(frame: view.frame)
        reference.contentMode = .center
        reference.preferredSymbolConfiguration = expected
        reference.image = view.displayedImage
        let renderer = UIGraphicsImageRenderer(size: view.bounds.size)
        func pixels(_ image: UIImageView) -> Data? {
          image.layoutIfNeeded()
          return renderer.image { image.layer.render(in: $0.cgContext) }.pngData()
        }
        check(pixels(view) == pixels(reference), "list drew another scale")
        check(
          host.pendingImageSizes[1]!.0.width == Float(view.displayedImage!.size.width),
          "list reported the wrong symbol width")
      }
      return view.displayedImage!
    }
    let plain = image(0)
    _ = image(0, grouped: true)
    check(
      plain.symbolConfiguration
        == UIImage(systemName: "star", withConfiguration: config)!
        .symbolConfiguration, "an omitted scale changed the symbol")
    let middle = { (image: UIImage) in image.size.height / 2 - image.baselineOffsetFromBottom! }
    for (raw, scale) in [(1, UIImage.SymbolScale.small), (2, .medium), (3, .large)] {
      let shown = image(UInt32(raw))
      let native = UIImage(
        systemName: "star", withConfiguration: UIImage.SymbolConfiguration(font: font, scale: scale)
      )!
      check(image(UInt32(raw), grouped: true).size == native.size, "list measured another scale")
      check(shown.size == native.size && shown.pngData() == native.pngData(), "wrong scale \(raw)")
      check(shown.symbolConfiguration == native.symbolConfiguration, "scale \(raw) lost its font")
      check(abs(middle(shown) - middle(plain)) <= 0.5, "scale \(raw) moved from the baseline")
    }
    check(image(1).size.height < image(2).size.height, "small is not smaller")
    check(image(2).size.height < image(3).size.height, "large is not larger")
  }

  @MainActor static func checkSymbolModes() {
    guard #available(iOS 26, macOS 26, *) else {
      var style = ExactSceneImageStyle()
      style.symbol_rendering = 2 << 5 | 2 << 7
      precondition(symbolPaint(style, .red, "heart", nil) == nil)
      return
    }
    let frame = CGRect(x: 0, y: 0, width: 64, height: 64)
    let host = SessionView(frame: frame)
    let snap = host.snapshot!
    let view = SceneImageView(frame: frame)
    host.addSubview(view)
    host.views[1] = view
    snap.nodes[1] = ExactSceneNode(node: 1, generation: 1)
    snap.names[1] = "Progress"
    snap.fonts[1] = .systemFont(ofSize: 48)
    let renderer = UIGraphicsImageRenderer(size: frame.size)
    func pixels(_ name: String, _ level: Float, _ flags: UInt32) -> Data {
      snap.setSource(1, kind: 2, source: name)
      snap.styles[1] = ExactSceneImageStyle(
        tint: 1, light: 0xff00_00ff, dark: 0x00ff_00ff, symbol_rendering: flags,
        palette_count: (level.bitPattern + 1) << 2)
      if name == "flame.fill" {
        snap.styles[1]?.tint = 0
        snap.styles[1]?.symbol_ink = (1...255).map { UInt32($0) }.first {
          nativeSymbolInk($0) == .systemOrange
        }!
      }
      host.imageFace(1)
      check(host.views[1] === view && view.frame == frame, "mode replaced or moved the image")
      check(view.accessibilityLabel == "Progress", "mode lost the label")
      return renderer.image { view.layer.render(in: $0.cgContext) }.pngData()!
    }
    let draw: UInt32 = 2 << 5
    let first = SceneButton(type: .system)
    let second = SceneButton(type: .system)
    func update(_ button: SceneButton, _ name: String, _ value: Float) {
      snap.setSource(1, kind: 2, source: name)
      snap.styles[1] = ExactSceneImageStyle(
        tint: 1, light: 0xff00_00ff, dark: 0xff00_00ff, symbol_rendering: draw,
        palette_count: (value.bitPattern + 1) << 2)
      var ids: [UInt32] = [100, 1]
      check(host.buttonSymbolUpdate(snap, &ids, button), "button lost the level")
      check(!button.symbolPainted && button.symbolTint != nil, "draw took over button ink")
    }
    update(first, "heart", 0)
    let probe = SymbolDrawingSupport.check("heart", host)
    update(second, "wifi", 0.5)
    update(first, "heart", 1)
    check(
      SymbolDrawingSupport.check("heart", host) === probe,
      "a level change repeated the draw probe")
    let frames = [Float(0), 1, 0.5].map { pixels("heart", $0, draw) }
    precondition(Set(frames).count == 3, "draw ignored progress")
    precondition(pixels("heart", 0.5, 1 << 5) != frames.last!, "mode kept the drawn heart")
    precondition(pixels("heart", 0.5, draw) == frames.last!, "draw did not return")
    let wifi = pixels("wifi", 0.5, 1 << 5)
    precondition(pixels("wifi", 0.5, draw) == wifi, "a color-only symbol lost its level")
    for appearance in [UIUserInterfaceStyle.light, .dark] {
      host.traitOverrides.userInterfaceStyle = appearance
      host.updateTraitsIfNeeded()
      view.updateTraitsIfNeeded()
      check(view.traitCollection.userInterfaceStyle == appearance, "wrong symbol appearance")
      let flat = pixels("flame.fill", 0.5, 1 << 7)
      precondition(pixels("flame.fill", 0.5, 2 << 7) != flat, "gradient stayed flat")
      precondition(pixels("flame.fill", 0.5, 1 << 7) == flat, "flat kept the gradient")
    }
  }

  static func checkSymbol(_ name: String, variable: Bool) {
    let host = SessionView(frame: CGRect(x: 0, y: 0, width: 48, height: 48))
    let snap = host.snapshot!
    let view = SceneImageView(frame: host.bounds)
    host.addSubview(view)
    host.views[1] = view
    snap.nodes[1] = ExactSceneNode(node: 1, generation: 1)
    snap.setSource(1, kind: 2, source: name)
    let font = UIFont.systemFont(ofSize: 32)
    snap.fonts[1] = font
    let config = UIImage.SymbolConfiguration(font: font)
    let reference = UIImageView(frame: view.frame)
    reference.contentMode = .scaleAspectFit
    reference.tintColor = .red
    let format = UIGraphicsImageRendererFormat()
    format.scale = 1
    let renderer = UIGraphicsImageRenderer(size: view.bounds.size, format: format)
    func pixels(_ image: UIImageView) -> Data {
      renderer.image { image.layer.render(in: $0.cgContext) }.pngData()!
    }
    var first: Data?
    for level: Float? in [0, 1, 0, 0.375, 0.625, nil] {
      let value = level.map { ($0.bitPattern + 1) << 2 } ?? 0
      snap.styles[1] = ExactSceneImageStyle(
        tint: 1, light: 0xff00_00ff, dark: 0xff00_00ff,
        palette_count: value)
      host.imageFace(1)
      let deadline = Date().addingTimeInterval(3)
      while host.eventLog.isEmpty && Date() < deadline {
        RunLoop.main.run(mode: .default, before: deadline)
      }
      reference.image =
        level.map {
          UIImage(systemName: name, variableValue: Double($0), configuration: config)!
        } ?? UIImage(systemName: name, withConfiguration: config)!
      let expected = pixels(reference)
      if level == 1 { check((expected != first) == variable, "unexpected layers for \(name)") }
      let frame = "\(name) at \(String(describing: level))"
      check(pixels(view) == expected, "wrong pixels for \(frame)")
      check(host.pendingImageSizes.isEmpty && host.sizeReports.count == 1, "\(frame) resized")
      check(host.eventLog.count == 1 && host.eventLog[0].3 == .load, "\(frame) reloaded")
      first = first ?? expected
    }
  }
}
