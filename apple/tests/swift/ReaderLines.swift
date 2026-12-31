// Chromium, Arial at 40 and 80 px. A zero-height inline block marks each baseline.
// At 40 px the descent of a pill would add 0.48 pt to the line if left unrounded on macOS.
#if canImport(UIKit)
  import UIKit

  extension SessionView {
    func labelInk(_: ExactSceneTextColour?) -> UIColor { .black }
  }
#else
  import AppKit

  final class SessionView {}
  typealias MacParagraphBase = NSTextView
  struct MacReadingOrder {}
  struct MacDocumentSelection {}
  func passMacDoubleClick(_: NSTextView, _: NSEvent) {}
  struct ExactSceneFieldInsets {
    var left, right, bottom, top: Float
  }
  struct Snapshot {
    func row(_: UInt32, _: SceneTable) -> ExactSceneFieldInsets? { nil }
  }
  enum SceneTable: UInt32 { case markdownruns, fieldinsets }
  struct ExactSceneMeasureRun { var text_offset: UInt32 }
#endif

extension Snapshot { var raw: Int { fatalError() } }
func stringBytes(_ read: (Int) -> Int) -> String { fatalError() }
func exact_snapshot_side_text(_: Int, _: UInt32, _: UInt64, _: Int) -> Int { fatalError() }
func readsRightToLeft(_: AtomView) -> Bool { false }
func redrawAtoms(_: AtomView) { fatalError() }
func atomColour(_: UInt32) -> AtomColor { fatalError() }
extension AtomPill {
  #if canImport(AppKit)
    func image(_ size: CGSize, _ ink: NSColor?) -> NSImage? {
      NSImage(size: size, flipped: true) { [weak self] box in
        MainActor.assumeIsolated {
          self?.draw(
            box, in: NSGraphicsContext.current!.cgContext, SessionView(), ink ?? .black,
            dark: false, 2)
        }
        return true
      }
    }
  #else
    func image(_: CGSize, _: AtomColor?) -> AtomImage? { nil }
  #endif
}
extension AtomImage {
  func paint(_: CGRect, rtl: Bool) { fatalError() }
}
extension SessionView {
  func atomSymbol(_: String, _: CGFloat, _: AtomFont, _: AtomColor) -> AtomImage? { fatalError() }
  func loadAtomPicture(_: AtomPaint, _: CGFloat, _: CGFloat, done: (AtomImage?) -> Void) {
    done(nil)
  }
}

@MainActor private func baselines(
  _ view: AtomView, from x: CGFloat = 0, minimumInk: CGFloat = 0, scale: CGFloat = 2
)
  -> [CGFloat]
{
  #if canImport(UIKit)
    view.layoutIfNeeded()
    let format = UIGraphicsImageRendererFormat()
    (format.scale, format.preferredRange) = (scale, .standard)
    let image = UIGraphicsImageRenderer(size: view.bounds.size, format: format).image {
      $0.cgContext.translateBy(x: -view.bounds.minX, y: -view.bounds.minY)
      view.layer.render(in: $0.cgContext)
    }.cgImage!
  #else
    // The pill can shift half a point even on a Mac with a 1x display.
    let bitmap = NSBitmapImageRep(
      bitmapDataPlanes: nil, pixelsWide: Int(2 * view.bounds.width),
      pixelsHigh: Int(2 * view.bounds.height), bitsPerSample: 8, samplesPerPixel: 4,
      hasAlpha: true, isPlanar: false, colorSpaceName: .deviceRGB, bytesPerRow: 0, bitsPerPixel: 32)!
    bitmap.size = view.bounds.size
    view.cacheDisplay(in: view.bounds, to: bitmap)
    let image = bitmap.cgImage!
    let scale = CGFloat(image.height) / view.bounds.height
  #endif
  let bytes = [UInt8](image.dataProvider!.data! as Data)
  var edges = [CGFloat]()
  var rows = 0
  let columns = Int(x * scale)..<Int((x + 20) * scale)
  for y in 0...image.height {
    let ink =
      y < image.height && columns.contains { bytes[y * image.bytesPerRow + 4 * $0 + 3] >= 128 }
    if !ink, rows > 0, CGFloat(rows) / scale >= minimumInk { edges.append(CGFloat(y) / scale) }
    rows = ink ? rows + 1 : 0
  }
  return edges
}

@MainActor func checkReaderLines() -> [String] {
  let font = AtomFont(name: "ArialMT", size: 40)!
  let large = AtomFont(name: "ArialMT", size: 80)!
  #if canImport(UIKit)
    let host = SessionView()
    host.font = font
    let white = SceneKernelWhiteSpace.preline.rawValue
    host.snapshot!.style.whitespace = white
    let reader = SelectableParagraph(frame: .zero, textContainer: nil)
  #else
    _ = NSApplication.shared
    let reader = MacParagraph(frame: .zero)
    reader.isVerticallyResizable = false
    reader.drawsBackground = false
    reader.textContainerInset = .zero
    reader.textContainer!.lineFragmentPadding = 0
  #endif
  var failures = [String]()
  let brace = String(Unicode.Scalar(UInt32(0xFDD0))!)
  let symbol = brace + "16 0" + brace + "\u{2060}"
  for three in [false, true] {
    for (name, token, mixed) in [
      ("plain", "H", false), ("symbol", symbol, false), ("button", "Go", false),
      ("larger word", "H", true),
      ("picture", "\u{FFFC}4 12 2 H", false), ("pill button", "\u{FFFC}4 0 0 H", true),
    ] {
      let expected: [CGFloat] =
        three ? [36, mixed ? 118 : 81, mixed ? 173 : 126] : [mixed ? 73 : 36]
      let height: CGFloat = (three ? 90 : 0) + (mixed ? 92 : 45)
      let frame = CGRect(x: 0, y: 0, width: 240, height: height)
      let parts =
        name == "plain"
        ? [(three ? "H\nH H\nH" : "H H", font)]
        : [
          (three ? "H\nH " : "H ", font), (token, mixed ? large : font), (three ? "\nH" : "", font),
        ]
      let content = NSMutableAttributedString()
      for (s, face) in parts where !s.isEmpty {
        let run = NSMutableAttributedString(
          string: s,
          attributes: [
            .font: face, .paragraphStyle: NSParagraphStyle(), .foregroundColor: AtomColor.black,
          ])
        if name == "button" && s == token {
          run.addAttribute(
            NSAttributedString.Key("ExactInlineTarget"), value: 2, range: NSRange(0..<run.length))
        }
        content.append(atomRun(roomRun(run, content.length)))
      }
      let text = placeRooms(content)
      func check(_ path: String, _ h: CGFloat, _ ink: [CGFloat]) {
        print(path, name, h, ink)
        if h != height || ink != expected {
          failures.append(
            "\(path) \(name) measured \(h) at \(ink), expected \(height) at \(expected)")
        }
      }
      reader.frame = frame
      #if canImport(UIKit)
        let runs = parts.filter { !$0.0.isEmpty }.map {
          GapRun(text: $0.0, size: Float($0.1.pointSize), button: name == "button" && $0.0 == token)
        }
        let p = ExactSceneMeasureParagraph(whitespace: white)
        for worker in [false, true] {
          let m = MultilineLineHeightMain.gapMeasure(runs, p, worker: worker, width: 240)
          if m.height != Float(height) || m.baseline != Float(expected[0]) {
            failures.append("worker \(worker) \(name) measured \(m)")
          }
        }
        gapRuns = runs
        let label = TypographyLabel(frame: frame)
        (label.font, label.textColor) = (font, .black)
        host.applyTypography(label, 1, text: runs[0].text)
        check("label", label.sizeThatFits(frame.size).height, baselines(label))
        if name == "plain" {
          host.snapshot!.words = text.string
          applySelectableParagraph(host, 1, reader)
        } else {
          reader.display(reader.formatted(text, host, 1, white))
        }
      #else
        let source = strutted(text, font as CTFont)
        let frameText = atomAdvances(source)
        let frameSetter = CTFramesetterCreateWithAttributedString(frameText)
        let path = CGPath(rect: CGRect(x: 0, y: 0, width: 240, height: 500), transform: nil)
        let frameLines =
          CTFrameGetLines(CTFramesetterCreateFrame(frameSetter, CFRange(), path, nil)) as! [CTLine]
        var top: CGFloat = 0
        let origins = frameLines.map { line -> CGFloat in
          let box = normalBox(line)!
          defer { top += box.above + box.below }
          return top + box.above
        }
        check("label", top, origins)
        MacParagraph.display(reader, source)
      #endif
      let layout = reader.textLayoutManager!
      layout.ensureLayout(for: layout.documentRange)
      check("reader", layout.usageBoundsForTextContainer.height, baselines(reader))
      #if canImport(AppKit)
        if name == "picture", !three {
          let ink = baselines(reader, from: 60)
          if ink != expected { failures.append("pill ink at \(ink), expected \(expected)") }
        }
      #endif
    }
  }
  // A paragraph style on the storage would raise every wrapped line to the largest size.
  let wrapped = NSMutableAttributedString(
    string: "HH H HH",
    attributes: [
      .font: font, .paragraphStyle: NSParagraphStyle(), .foregroundColor: AtomColor.black,
    ])
  wrapped.addAttribute(.font, value: large, range: NSRange(3..<4))
  reader.frame = CGRect(x: 0, y: 0, width: 75, height: 190)
  #if canImport(UIKit)
    reader.display(reader.formatted(wrapped, host, 1, white))
    reader.selectedRange = NSRange(3..<4)
  #else
    MacParagraph.display(reader, strutted(wrapped, font as CTFont))
    reader.setSelectedRange(NSRange(3..<4))
  #endif
  for width: CGFloat in [75, 240, 75] {
    reader.frame.size.width = width
    #if canImport(UIKit)
      reader.layoutIfNeeded()
      let selected = reader.selectedRange
    #else
      let selected = reader.selectedRange()
      // AppKit draws the selection behind the letter whose ink we read.
      reader.setSelectedRange(NSRange())
    #endif
    let layout = reader.textLayoutManager!
    layout.ensureLayout(for: layout.documentRange)
    let h = layout.usageBoundsForTextContainer.height
    let ink = baselines(reader)
    #if canImport(AppKit)
      reader.setSelectedRange(selected)
    #endif
    print("wrapped", width, h, ink)
    if h != (width == 75 ? 182 : 92) || ink != (width == 75 ? [36, 118, 173] : [73])
      || selected != NSRange(3..<4)
    {
      failures.append("wrapped at \(width) got \(h) at \(ink), selected \(selected)")
    }
  }
  #if canImport(UIKit)
    reader.resetForReuse()
    let manager = reader.textLayoutManager!
    if !manager.usesFontLeading
      || (manager.textContentManager as? NSTextContentStorage)?.delegate != nil
    {
      failures.append("recycled reader kept the horizontal layout")
    }
    let scene = host.snapshot!
    let original = (scene.style, scene.words)
    reader.frame = CGRect(x: 0, y: 0, width: 110, height: 140)
    for (words, mode, clamp) in [
      ("H 😀/H", SceneKernelWhiteSpace.prewrap, 0), ("H H H 😀", .preline, 1),
      ("H H H 😀", .nowrap, 1),
    ] {
      scene.words = words
      scene.style.whitespace = mode.rawValue
      scene.style.clamp = UInt32(clamp)
      scene.style.overflow = SceneKernelTextOverflow.ellipsis.rawValue
      applySelectableParagraph(host, 1, reader)
      gapRuns = []
      let label = TypographyLabel(frame: reader.frame)
      (label.font, label.textColor) = (font, .black)
      host.applyTypography(label, 1, text: words)
      let expected = label.sizeThatFits(reader.bounds.size).height
      let ink = baselines(reader)
      let height = manager.usageBoundsForTextContainer.height
      if height != expected || ink != baselines(label) || reader.text != words {
        failures.append(
          "\(mode) reader \(height) at \(ink), label \(expected) at \(baselines(label))")
      }
    }

    scene.words = "H H H H H 😀"
    scene.style.whitespace = white
    scene.style.clamp = 2
    for fixed in [false, true] {
      scene.style.line_height_set = fixed ? 1 : 0
      scene.style.line_height = 60
      let height: CGFloat = fixed ? 120 : 90
      let expected: [CGFloat] = fixed ? [44, 104] : [36, 81]
      var settings = ExactSceneMeasureParagraph(whitespace: white)
      (settings.clamp, settings.overflow) = (2, scene.style.overflow)
      for worker in [false, true] {
        let m = MultilineLineHeightMain.gapMeasure(
          [GapRun(text: scene.words, size: 40)], settings, height: fixed ? 60 : nil,
          worker: worker, width: 110)
        if m.height != Float(height) || m.baseline != Float(expected[0]) {
          failures.append("two lines at \(height), worker \(worker) measured \(m)")
        }
      }
      reader.frame.size.height = height
      applySelectableParagraph(host, 1, reader)
      let label = TypographyLabel(frame: reader.frame)
      (label.font, label.textColor) = (font, .black)
      host.applyTypography(label, 1, text: scene.words)
      for view in [label as UIView, reader] {
        // Arial fits three Hs, then two Hs and an ellipsis. Only the dots are under 10 pt tall.
        let first = baselines(view)
        let second = baselines(view, from: 40, minimumInk: 10)
        let tail = baselines(view, from: 85)
        let letters = baselines(view, from: 85, minimumInk: 10)
        if first != expected || second != expected || tail != expected || letters != [expected[0]] {
          failures.append(
            "two lines at \(height) in \(type(of: view)) got \(first), \(second), \(tail), \(letters)"
          )
        }
      }
      let used = manager.usageBoundsForTextContainer.height
      let fitted = label.sizeThatFits(reader.bounds.size).height
      if used != height || fitted != height || reader.text != scene.words {
        failures.append(
          "two lines at \(height) got reader \(used), label \(fitted), text \(reader.text ?? "")")
      }
    }

    reader.frame.size.height = 240
    scene.words = "H H H H H H H H"
    for clamp: UInt32 in [2, 3, 2, 0] {
      scene.style.clamp = clamp
      applySelectableParagraph(host, 1, reader)
      let expected: [CGFloat] = clamp == 2 ? [44, 104] : [44, 104, 164]
      let ink = baselines(reader)
      if ink != expected { failures.append("changing clamp to \(clamp) gave \(ink)") }
    }
    scene.style.clamp = 2
    scene.words = "H H H H H"
    scene.style.whitespace = SceneKernelWhiteSpace.pre.rawValue
    applySelectableParagraph(host, 1, reader)
    if baselines(reader) != [44] { failures.append("pre wrapped a single line") }

    (scene.style, scene.words) = original

    // The pill leaves no room for the larger word on the clamped line.
    let runs = [
      GapRun(text: "H ", size: 40), GapRun(text: "\u{FFFC}6 0 0 HH", size: 40),
      GapRun(text: " H", size: 80),
    ]
    var p = ExactSceneMeasureParagraph(whitespace: white)
    (p.clamp, p.overflow) = (1, SceneKernelTextOverflow.ellipsis.rawValue)
    for worker in [false, true] {
      let m = MultilineLineHeightMain.gapMeasure(runs, p, worker: worker, width: 100)
      if m.height != 45 || m.baseline != 36 { failures.append("clamped pill \(worker) \(m)") }
    }
  #endif
  return failures
}
