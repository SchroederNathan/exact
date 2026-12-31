class SceneTextArea: UITextView {
  var textInputHost: SessionView?
  let placeholderLabel = UILabel()
  func textInputApplyStyle(
    font: UIFont, adjustsFont: Bool, color: UIColor, alignment: NSTextAlignment?
  ) {
    self.font = font
  }
  func textInputSetPlaceholder(_ value: String, colour: UIColor?) {}
  var textInputText = ""
  func textDidChange() {}
  func textInputResetRecycled() {}
}

@MainActor func ignoreFallback(_: NSTextLayoutManager?, _: Bool) {}

// Lines of several fonts, and the lines of text editors.
extension MultilineLineHeightMain {
  /// The box that CSS gives a line of `fonts`, of which some can stand in for a missing glyph.
  private static func box(_ fonts: [UIFont]) -> (above: CGFloat, below: CGFloat) {
    let sides = fonts.map { font in
      let gap = font.leading.rounded()
      return (
        font.ascender.rounded() + floor(gap / 2), (-font.descender).rounded() + ceil(gap / 2)
      )
    }
    return (sides.map(\.0).max()!, sides.map(\.1).max()!)
  }

  static func mixedLines(_ view: SessionView) {
    let scale = UIScreen.main.scale
    let (large, normal) = (gapFont(8, 64), gapFont(8, 32))
    let (system, face) = (gapFont(0, 64), UIFont(name: "AppleColorEmoji", size: 32)!)
    func word(_ text: String, _ family: UInt32 = 8, _ size: Float = 32) -> GapRun {
      GapRun(text: text, family: family, size: size)
    }
    // The first run gives the paragraph its own font, so each line starts with a box of it.
    for (name, runs, clamp, lines): (String, [GapRun], UInt32, [[UIFont]]) in [
      ("a larger word", [word("H "), word("H", 8, 64)], 0, [[normal, large]]),
      (
        "a larger word in the second line", [word("H\nH "), word("H", 8, 64), word("\nH")], 0,
        [[normal], [normal, large], [normal]]
      ),
      ("a smaller word", [word("H ", 8, 64), word("H")], 0, [[large]]),
      ("a system word", [word("H "), word("H", 0, 64)], 0, [[normal, system]]),
      ("a word in a system line", [word("H ", 0), word("H")], 0, [[normal, gapFont(0, 32)]]),
      ("an emoji", [word("H 🧩")], 0, [[normal, face]]),
      (
        "an emoji in the second line", [word("H\n🧩 H\nH")], 0,
        [[normal], [normal, face], [normal]]
      ),
      (
        "an emoji in a run", [word("H "), word("🧩", 9), word("\nH")], 0,
        [[normal, face], [normal]]
      ),
      (
        "a hidden larger word", [word("H\nH\nH "), word("H", 8, 64)], 2, [[normal], [normal]]
      ),
      (
        "a larger word that wraps past one line", [word("H H H H "), word("H", 8, 64)], 1,
        [[normal]]
      ),
      ("a larger word below the only line", [word("H\n"), word("H", 8, 64)], 1, [[normal]]),
      (
        "a larger word that wraps to the hidden line", [word("H H H H "), word("H", 8, 64)], 2,
        [[normal], [normal]]
      ),
      (
        "a larger word that wraps in the middle of the hidden text",
        [word("H H H H "), word("H H H", 8, 64), word(" H H")], 2, [[normal], [normal]]
      ),
      (
        "a larger word that wraps out of sight", [word("H H H H H H "), word("H", 8, 64)], 2,
        [[normal], [normal]]
      ),
    ] {
      for (whitespace, overflow) in [
        (SceneKernelWhiteSpace.preline, SceneKernelTextOverflow.clip), (.preline, .ellipsis),
        (.prewrap, .ellipsis),
      ] {
        let name = "\(name) in \(whitespace) with \(overflow)"
        var p = ExactSceneMeasureParagraph()
        (p.clamp, p.whitespace, p.overflow) = (clamp, whitespace.rawValue, overflow.rawValue)
        let width: Float = name.contains("wraps") ? 80 : 200
        let boxes = lines.map(box)
        let height = boxes.reduce(0) { $0 + $1.above + $1.below }
        let on = gapMeasure(runs, p, width: width)
        check(
          on.height == Float(height) && on.baseline == Float(boxes[0].above),
          "mixed line over \(name) measured \(on.height) at \(on.baseline), not \(height)")
        let off = gapMeasure(runs, p, worker: true, width: width)
        check(
          off.height == on.height && off.baseline == on.baseline,
          "worker mixed line over \(name) measured \(off.height) at \(off.baseline), not \(height)")

        // Draw it and put a caret at the start of every line.
        gapRuns = runs
        (view.snapshot!.style.clamp, view.snapshot!.style.whitespace) = (clamp, p.whitespace)
        view.snapshot!.style.overflow = p.overflow
        let label = TypographyLabel()
        (label.font, label.textColor) = (gapFont(runs[0].family, CGFloat(runs[0].size)), .black)
        view.font = label.font
        view.applyTypography(label, 1, text: runs[0].text)
        let size = CGSize(width: CGFloat(width), height: .greatestFiniteMagnitude)
        check(label.sizeThatFits(size).height == height, "mixed line fitted \(name)")
        label.bounds = CGRect(x: 0, y: 0, width: CGFloat(width), height: height + 10)
        let shown = label.attributedText!
        let selection = SelectionLayout(label, shown)
        var (top, start) = (CGFloat.zero, 0)
        for (n, box) in boxes.enumerated() {
          let own = selection.storage.attribute(.font, at: start, effectiveRange: nil) as! UIFont
          let caret = selection.caret(start)
          check(
            abs(caret.minY + own.ascender - top - box.above) < 0.01,
            "mixed line \(n) of \(name) has its caret at \(caret)")
          top += box.above + box.below
          let rest = NSRange(start..<shown.length)
          let end = (shown.string as NSString).range(of: "\n", range: rest)
          if name.contains("wraps") || end.location == NSNotFound { break }
          start = NSMaxRange(end)
        }
        if !["emoji", "wraps"].contains(where: name.contains) {
          // The last line ends in "H", which stands on the baseline.
          let ink = inkEdge(label, scale)
          let want = inkEdge(label, scale, baseline: height - boxes.last!.below)
          check(want > 0 && ink == want, "mixed line drew \(name) at \(ink), not \(want)")
        }
      }
    }
    // Only nowrap counts words that would wrap beyond the first line.
    let long = "H H H H H H H H H "
    for (runs, full) in [
      ([word(long + "🧩")], box([normal, face])),
      ([word(long), word("H", 8, 64)], box([normal, large])),
    ] {
      for (whitespace, clamp, overflow) in [
        (SceneKernelWhiteSpace.nowrap, 0, SceneKernelTextOverflow.clip), (.nowrap, 0, .ellipsis),
        (.normal, 1, .ellipsis),
      ] {
        var p = ExactSceneMeasureParagraph()
        (p.whitespace, p.clamp, p.overflow) = (
          whitespace.rawValue, UInt32(clamp), overflow.rawValue
        )
        for worker in [false, true] {
          let box = clamp == 1 ? box([normal]) : full
          let m = gapMeasure(runs, p, worker: worker, width: 200)
          check(
            m.height == Float(box.above + box.below) && m.baseline == Float(box.above),
            "one line of mixed text in \(whitespace) measured \(m), worker \(worker)")
        }
      }
    }
    view.font = .systemFont(ofSize: 17)
    (view.snapshot!.style.whitespace, view.snapshot!.style.overflow) = (0, 0)
  }

  /// Hints for line breaks make a label draw and measure through another one, which must cut its
  /// last line in the same way.
  static func projectedLines(_ view: SessionView) {
    gapRuns = []
    view.font = gapFont(8, 32)
    view.snapshot!.style.whitespace = SceneKernelWhiteSpace.prewrap.rawValue
    view.snapshot!.style.clamp = 2
    for overflow in [SceneKernelTextOverflow.clip, .ellipsis] {
      view.snapshot!.style.overflow = overflow.rawValue
      let label = TypographyLabel()
      (label.font, label.textColor) = (view.font, .black)
      view.applyTypography(label, 1, text: "🧩/H H H H H H H H H H")
      check(label.projectsText, "the fixture needs a hint")
      let direct = PlainTypographyLabel()
      (direct.font, direct.textColor) = (view.font, .black)
      (direct.numberOfLines, direct.lineBreakMode) = (2, label.lineBreakMode)
      direct.attributedText = prewrappedLayout(label.attributedText!)
      let images = [label, direct].map { label -> Data in
        label.frame = CGRect(x: 0, y: 0, width: 80, height: 100)
        return UIGraphicsImageRenderer(size: label.bounds.size).pngData { _ in
          label.drawText(in: label.bounds)
        }
      }
      check(images[0] == images[1], "projected lines with \(overflow) end in another way")
    }
    view.snapshot!.style = ExactSceneTextStyle()
  }

  /// The edges of a trimmed box come from the paragraph's own font. Its label holds complete lines.
  static func trimmedLines(_ view: SessionView) {
    let font = gapFont(8, 32)
    for (name, runs): (String, [GapRun]) in [
      ("one font", [GapRun(text: "H\nH", size: 32)]),
      ("an emoji", [GapRun(text: "H 🧩\nH", size: 32)]),
      ("an emoji in a run", [GapRun(text: "H 🧩\n", size: 32), GapRun(text: "H", size: 32)]),
      (
        "wrapped words",
        [
          GapRun(text: "H H H H H H ", size: 32), GapRun(text: "HH", size: 64),
          GapRun(text: " H H H H H H", size: 32),
        ]
      ),
      ("a larger word", [GapRun(text: "H\n", size: 32), GapRun(text: "H", size: 64)]),
    ] {
      view.snapshot!.style = ExactSceneTextStyle()
      view.snapshot!.style.whitespace = SceneKernelWhiteSpace.preline.rawValue
      view.snapshot!.style.edge = SceneKernelTextBoxEdge.capalphabetic.rawValue
      gapRuns = runs
      view.font = font
      let label = textBoxType(view, 1, TypographyLabel.self).init() as! TypographyLabel
      let trimmed = textBoxLabel(view)
      let worker = WorkerCoreTextMeasurer()
      var reference: Data?
      let full = gapMeasure(
        runs, ExactSceneMeasureParagraph(whitespace: view.snapshot!.style.whitespace), width: 200)
      for (label, trim) in [
        (label, SceneKernelTextBoxTrim.none), (trimmed, .trimstart), (trimmed, .trimend),
        (trimmed, .none),
        (trimmed, .trimboth),
      ] {
        (label.font, label.textColor) = (font, .black)
        view.snapshot!.style.trim = trim.rawValue
        view.applyTypography(label, 1, text: runs[0].text)
        var p = ExactSceneMeasureParagraph()
        p.whitespace = view.snapshot!.style.whitespace
        (p.trim, p.edge) = (trim.rawValue, view.snapshot!.style.edge)
        let box = gapMeasure(runs, p, width: 200)
        let frame = labelFrame(
          view, 1, label, CGRect(x: 0, y: 0, width: 200, height: CGFloat(box.height)))
        let fit = label.sizeThatFits(CGSize(width: 200, height: CGFloat.greatestFiniteMagnitude))
        check(
          abs(frame.height - fit.height) <= 1 / UIScreen.main.scale,
          "trimmed lines of \(name) in \(trim) measured \(frame.height), drew \(fit.height)")
        label.bounds = CGRect(origin: .zero, size: frame.size)
        let ink = UIGraphicsImageRenderer(size: frame.size).pngData { _ in
          label.drawText(in: label.bounds)
        }
        if let reference {
          check(ink == reference, "trimmed lines of \(name) in \(trim) moved the ink")
        } else {
          reference = ink
        }
        let off = gapMeasure(runs, p, worker: true, width: 200, on: worker)
        let sides = Self.box([font])
        let top = trim == .trimstart || trim == .trimboth ? sides.above - font.capHeight : 0
        let bottom = trim == .trimend || trim == .trimboth ? sides.below : 0
        check(
          abs(box.height - full.height + Float(top + bottom)) < 0.01
            && abs(box.baseline - full.baseline + Float(top)) < 0.01
            && abs(frame.height - CGFloat(full.height)) < 0.01,
          "trimmed lines of \(name) in \(trim) changed internal lines \(box) from \(full)")
        check(
          off.height == box.height && off.baseline == box.baseline,
          "worker trim of \(name) in \(trim) measured \(off) instead of \(box)")
      }
    }
    view.snapshot!.style = ExactSceneTextStyle()
  }

  private static func textBoxLabel(_ view: SessionView) -> TypographyLabel {
    view.snapshot!.style.trim = SceneKernelTextBoxTrim.trimboth.rawValue
    return textBoxType(view, 1, TypographyLabel.self).init() as! TypographyLabel
  }

  static func editors() {
    let scale = UIScreen.main.scale
    // One worker measures the same text as a label, an input and a text area.
    let worker = WorkerCoreTextMeasurer()
    let sides = box([gapFont(8, 32)])
    for (text, lines) in [("H 🧩", 1), ("H\n🧩H\nH", 3)] {
      for field: UInt32 in [0, 1, 2, 0] {
        var p = ExactSceneMeasureParagraph()
        (p.field, p.whitespace) = (field, SceneKernelWhiteSpace.prewrap.rawValue)
        let run = GapRun(text: text, size: 32)
        let (on, off) = (
          gapMeasure([run], p, width: 200),
          gapMeasure([run], p, worker: true, width: 200, on: worker)
        )
        let line = Float(sides.above + sides.below)
        check(
          off.height == on.height && off.baseline == on.baseline
            && (on.height == Float(lines) * line) == (field == 1),
          "field \(field) of \(text.debugDescription) measured \(on), off-main \(off)")
      }
    }
    for size: Float in [28, 32, 64] {
      let font = gapFont(8, CGFloat(size))
      let sides = box([font])
      let line = sides.above + sides.below
      var p = ExactSceneMeasureParagraph()
      p.field = 1
      check(
        gapMeasure([GapRun(text: "H", size: size)], p).height == Float(line),
        "input of \(size) is not one line high")
      check(
        gapMeasure([GapRun(text: "H 🧩", size: size)], p, width: 200).height == Float(line),
        "input of \(size) with an emoji is not one line high")

      (p.field, p.whitespace) = (2, SceneKernelWhiteSpace.prewrap.rawValue)
      let text = "H\nH\nH"
      check(
        gapMeasure([GapRun(text: text, size: size)], p).height == Float(3 * line),
        "text area of \(size) measured lines without the gap")
      func editor(_ height: CGFloat?, _ text: String = "H\nH\nH") -> UITextView {
        let area = UITextView(frame: CGRect(x: 0, y: 0, width: 200, height: 3 * line))
        area.textContainer.lineFragmentPadding = 0
        (area.font, area.text, area.textContainerInset) = (font, text, .zero)
        applyEditorLineMetrics(area, font, height, 0)
        area.layoutIfNeeded()
        return area
      }
      let (area, own) = (editor(normalLineHeight(font)), editor(nil))
      let host = SessionView()
      let emoji = GrowingTextArea(frame: area.frame)
      emoji.textInputHost = host
      emoji.textContainer.lineFragmentPadding = 0
      emoji.textContainerInset = .zero
      func style(_ face: UIFont) {
        emoji.textInputApplyStyle(font: face, adjustsFont: false, color: .black, alignment: nil)
      }
      emoji.text = "H\n🧩H\nH"
      style(font)
      let middle = box([font, UIFont(name: "AppleColorEmoji", size: CGFloat(size))!])
      let whole = emoji.sizeThatFits(CGSize(width: 200, height: CGFloat.greatestFiniteMagnitude))
      check(
        abs(whole.height - 2 * line - middle.above - middle.below) < 0.01,
        "text area of \(size) with an emoji drew \(whole.height)")
      let offer = CGSize(width: 200, height: CGFloat.greatestFiniteMagnitude)
      emoji.text = "H\nH\nH"
      check(emoji.sizeThatFits(offer).height == 3 * line, "text area kept a removed emoji")
      emoji.selectedRange = NSRange(location: 2, length: 0)
      emoji.insertText("🧩")
      check(emoji.sizeThatFits(offer).height == whole.height, "text area missed a typed emoji")
      let width = CGFloat(size) * 2.2
      emoji.frame.size = CGSize(width: width, height: 5 * line)
      emoji.text = "HH H🧩 HH"
      emoji.layoutIfNeeded()
      let tall = 2 * line + middle.above + middle.below
      for end in [line, tall] {
        let bottom = editorInk(emoji, scale, through: end)
        let expected = end - sides.below
        check(
          abs(bottom - expected) <= 1 / scale,
          "text area wrapped and drew at \(bottom) vs \(expected)")
      }
      for worker in [false, true] {
        let measured = gapMeasure(
          [GapRun(text: emoji.text, size: size)], p, worker: worker, width: Float(width))
        check(
          measured.height == Float(tall), "text area wrapped and measured \(measured.height)")
      }
      let wide = CGSize(width: 500, height: CGFloat.greatestFiniteMagnitude)
      emoji.frame.size.width = wide.width
      emoji.layoutIfNeeded()
      check(emoji.sizeThatFits(wide).height == middle.above + middle.below, "widened text area")
      if size == 32 {
        // TextKit wraps the original string. Hints for labels can split the two emoji.
        emoji.frame.size.width = 80
        for value in ["H foo/bar 🧩🧩 HH", "H release-123 🧩🧩 HH"] {
          emoji.text = value
          emoji.layoutIfNeeded()
          let manager = emoji.textLayoutManager!
          manager.ensureLayout(for: manager.documentRange)
          let drawn = manager.usageBoundsForTextContainer.height
          for worker in [false, true] {
            let measured = gapMeasure(
              [GapRun(text: value, size: size)], p, worker: worker, width: 80)
            check(
              measured.height == Float(drawn),
              "text area breaks in \(value) gave \(measured.height) for \(drawn), worker \(worker)")
          }
        }
      }
      emoji.frame = area.frame
      emoji.text = "H\n🧩H\nH"
      emoji.frame.size.height = line + 16
      emoji.textContainerInset = UIEdgeInsets(top: 6, left: 0, bottom: 10, right: 0)
      emoji.layoutIfNeeded()
      host.snapshot!.hints.content_sizing = 0
      style(font)
      check(emoji.sizeThatFits(offer).height == 3 * line + 16, "fixed text area ignored padding")
      host.snapshot!.omitHints = true
      emoji.frame = area.frame
      emoji.textContainerInset = .zero
      emoji.layoutIfNeeded()
      style(font)
      let content = emoji.textLayoutManager!.textContentManager as! NSTextContentStorage
      check(content.delegate != nil, "fixed text area missing hints")
      emoji.frame.size.height = 0
      style(font)
      emoji.frame = area.frame
      check(emoji.sizeThatFits(offer).height == whole.height, "fixed text area mounted at zero")
      emoji.frame.size.height = line + 16
      emoji.layoutIfNeeded()
      emoji.contentInset = UIEdgeInsets(top: 6, left: 0, bottom: 10, right: 0)
      emoji.layoutIfNeeded()
      let layout = emoji.textLayoutManager!
      layout.ensureLayout(for: layout.documentRange)
      check(
        ceil(layout.usageBoundsForTextContainer.height) == 3 * line,
        "fixed text area ignored scroll insets")
      emoji.contentInset = .zero
      emoji.frame = area.frame
      emoji.layoutIfNeeded()
      let fixedFrame = emoji.frame
      emoji.selectedRange = NSRange(location: 2, length: 2)
      emoji.insertText("H")
      check(emoji.sizeThatFits(offer).height == 3 * line, "fixed text area kept a removed emoji")
      emoji.insertText("🧩")
      check(
        emoji.sizeThatFits(offer).height == whole.height && emoji.frame == fixedFrame,
        "fixed text area missed a typed emoji or changed its frame")
      for height in [line, fixedFrame.height] {
        emoji.frame.size.height = height
        emoji.layoutIfNeeded()
        let expected = height == line ? 3 * line : whole.height
        check(emoji.sizeThatFits(offer).height == expected, "fixed text area ignored a resize")
      }
      host.snapshot!.omitHints = false
      host.snapshot!.style.line_height_set = 1
      for height in [Float(line), -Float(bitPattern: 4 * 64)] {
        host.snapshot!.style.line_height = height
        style(font)
        check(content.delegate == nil, "fixed text area overrode authored height")
      }
      host.snapshot!.hints.content_sizing = 1
      host.snapshot!.style.line_height_set = 1
      host.snapshot!.style.line_height = Float(line)
      style(font)
      check(emoji.sizeThatFits(offer).height == 3 * line, "text area lost its authored height")
      host.snapshot!.style.line_height = -Float(bitPattern: 4 * 64)
      emoji.text = "Hส"
      style(.systemFont(ofSize: CGFloat(size)))
      check(content.delegate == nil, "system font with a gap uses a fallback delegate")
      host.snapshot!.style.line_height_set = 0
      host.snapshot!.hints.markdown = 1
      emoji.text = "# Café"
      style(font)
      check(content.delegate == nil, "Markdown heading uses a fallback delegate")
      let fit = area.sizeThatFits(CGSize(width: 200, height: CGFloat.greatestFiniteMagnitude))
      check(abs(fit.height - 3 * line) < 0.01, "text area of \(size) drew \(fit.height)")
      for n in 0..<3 {
        let at = area.position(from: area.beginningOfDocument, offset: 2 * n)!
        let native = own.position(from: own.beginningOfDocument, offset: 2 * n)!
        let (caret, plain) = (area.caretRect(for: at), own.caretRect(for: native))
        let top = CGFloat(n) * line
        check(
          abs(caret.height - plain.height) <= 1 && caret.minY >= top - 2
            && caret.minY <= top + sides.above - font.capHeight
            && caret.maxY >= top + sides.above,
          "text area of \(size) has caret \(n) at \(caret), its control at \(plain)")
      }
      // The last line of text stands on the baseline of the last line box.
      let format = UIGraphicsImageRendererFormat()
      (format.scale, format.preferredRange) = (scale, .standard)
      let label = UILabel(frame: area.bounds)
      label.font = font
      let want = inkEdge(label, scale, baseline: 2 * line + sides.above)
      let drawn = editorInk(area, scale)
      check(
        abs(drawn - want) <= 1 / scale, "text area of \(size) drew text at \(drawn), not \(want)")
    }
  }

  /// An input keeps the height of its font and shows the ink of a taller script past its line.
  static func inputs() {
    let scale = UIScreen.main.scale
    let format = UIGraphicsImageRendererFormat()
    (format.scale, format.preferredRange) = (scale, .standard)
    func ink(_ view: UIView) -> Int {
      let area = view.frame.insetBy(dx: -20, dy: -40)
      let image = UIGraphicsImageRenderer(bounds: area, format: format).image {
        $0.cgContext.translateBy(x: view.frame.minX, y: view.frame.minY)
        view.layer.render(in: $0.cgContext)
      }.cgImage!
      let bytes = CFDataGetBytePtr(image.dataProvider!.data!)!
      return (0..<image.height).reduce(0) { sum, y in
        sum
          + (0..<image.width).filter { bytes[y * image.bytesPerRow + $0 * 4 + 3] >= 128 }.count
      }
    }
    let window = UIWindow(frame: UIScreen.main.bounds)
    window.rootViewController = UIViewController()
    window.makeKeyAndVisible()
    defer { window.isHidden = true }
    for font in [UIFont.systemFont(ofSize: 32), gapFont(8, 32)] {
      for text in ["Hg", "ปู่ฎุ๋", "བརྒྱུད་སྤྱིཧཱུྃ"] {
        for pad: CGFloat in [0, 8] {
          let field = InsetTextField()
          (field.font, field.text) = (font, "Hg")
          let line = field.intrinsicContentSize.height
          field.text = text
          check(field.intrinsicContentSize.height == line, "input of \(text) is not one line high")
          field.frame = CGRect(x: 100, y: 100, width: 300, height: line + 2 * pad)
          field.contentInsets = UIEdgeInsets(top: pad, left: pad, bottom: pad, right: pad)
          field.layoutIfNeeded()
          let label = UILabel(frame: CGRect(x: 100, y: 100, width: 300, height: 200))
          (label.font, label.text) = (font, text)
          let whole = ink(label)
          field.tintColor = .clear
          window.rootViewController!.view.addSubview(field)
          func verify(_ state: String) {
            field.layoutIfNeeded()
            let shown = ink(field)
            check(
              whole > 0 && abs(shown - whole) <= whole / 200,
              "input cuts \(state) \(text) at \(pad): \(shown) of \(whole) pixels")
          }
          verify("text")
          field.text = ""
          field.attributedPlaceholder = NSAttributedString(
            string: text, attributes: [.font: font, .foregroundColor: UIColor.black])
          verify("placeholder")
          check(field.becomeFirstResponder() && field.isEditing, "input did not begin editing")
          verify("focused placeholder")
          field.insertText(text)
          verify("editing")
          field.resignFirstResponder()
          field.removeFromSuperview()
        }
      }
    }
  }

  private static func editorInk(_ area: UITextView, _ scale: CGFloat, through: CGFloat? = nil)
    -> CGFloat
  {
    let format = UIGraphicsImageRendererFormat()
    (format.scale, format.preferredRange) = (scale, .standard)
    (area.textColor, area.backgroundColor) = (.black, .clear)
    let image = UIGraphicsImageRenderer(size: area.bounds.size, format: format).image {
      area.layer.render(in: $0.cgContext)
    }.cgImage!
    let bytes = CFDataGetBytePtr(image.dataProvider!.data!)!
    let end = through.map { Int($0 * scale) } ?? image.height
    for y in (0..<end).reversed() {
      let row = bytes + y * image.bytesPerRow
      if (0..<image.width).contains(where: { row[$0 * 4 + 3] >= 128 }) {
        return CGFloat(y + 1) / scale
      }
    }
    return 0
  }
}
