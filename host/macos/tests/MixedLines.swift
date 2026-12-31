// The drawing fixture supplies each run's font and the scene rows read by MacInlineRuns.
typealias MacAtoms = Void
typealias MacJoinedText = String
let macosHasLinks = false
enum SceneFlag { static let pressable: UInt32 = 1 }
enum Role { case text, link }
struct RunRoom: Hashable {}
struct MacHighlights: Hashable {
  init() {}
  init(_: SessionView, _: Snapshot, _: UInt32) {}
  var isEmpty: Bool { true }
  func collapse(_: String, to _: String) {}
  func apply(_: NSMutableAttributedString, _: Bool) {}
}
struct MacRunPill: Hashable { static var none: Self { Self() } }
enum MacPillRun { static let key = NSAttributedString.Key("pill") }
func macRunPill(_: Snapshot, _: UInt32, in outer: MacRunPill) -> MacRunPill { outer }
func macPillRun(_: MacRunPill, _: NSFont) -> Any? { nil }
func readRoom(_: Snapshot, _: UInt32) -> RunRoom { RunRoom() }
func textLanguage(_: Snapshot, _: UInt32) -> TextLanguage { TextLanguage() }
func macMarkdownRuns(_: SessionView, _: Snapshot, _: UInt32, _: String, _: inout MacUpdateFonts)
  -> [MacMarkdownSpan]
{ [] }
func snapshotTextStyleExtra(_ row: ExactSceneTextStyle) -> ExactSceneTextStyle { row }
struct MacUpdateFonts {
  func textFont(
    _: SessionView, _ scene: Snapshot, _ id: UInt32, _: ExactSceneTextStyle?,
    _: ExactSceneTextStyle?
  ) -> NSFont { scene.runs[Int(id) - 1].font }
}
extension Snapshot {
  func children(_ id: UInt32) -> [UInt32] { id == 0 ? runs.indices.map { UInt32($0 + 1) } : [] }
  func displayNone(_: UInt32) -> Bool { false }
  func role(_: UInt32) -> Role { .text }
  func parent(_: UInt32) -> Int64 { 0 }
  func text(_ id: UInt32) -> String { runs[Int(id) - 1].text }
  func row(_ id: UInt32, _: SceneTable) -> ExactSceneTextStyle? {
    ExactSceneTextStyle(decoration: raw?.pointee.node == id ? 3 : 0)
  }
  func row(_: UInt32, _: SceneTable) -> ExactSceneTextColour? { nil }
  func textInk(_: UInt32) -> (UInt32, UInt32)? { nil }
}

// Labels and editors draw each line on the box that CSS gives its fonts. Arial has a line gap.
private func face(_ family: UInt32, _ size: CGFloat) -> NSFont {
  family == 8 ? NSFont(name: "ArialMT", size: size)! : .systemFont(ofSize: size)
}

func resolveMacCustomFont(
  _ host: SessionView?, _ family: UInt32, _ size: CGFloat, _ weight: UInt32, _ slant: UInt32,
  _ numeric: UInt32
) -> NSFont? { family == 8 ? face(family, size) : nil }

private func box(_ fonts: [NSFont]) -> (above: CGFloat, below: CGFloat) {
  let sides = fonts.map { font in
    let gap = font.leading.rounded()
    return (font.ascender.rounded() + floor(gap / 2), (-font.descender).rounded() + ceil(gap / 2))
  }
  return (sides.map(\.0).max()!, sides.map(\.1).max()!)
}

@MainActor func checkMixedLines() {
  let (small, large, system) = (face(8, 32), face(8, 64), face(0, 64))
  let emoji = NSFont(name: "AppleColorEmoji", size: 32)!
  typealias Run = (text: String, family: UInt32, size: CGFloat)
  let cases: [([Run], CGFloat?, [[NSFont]])] = [
    ([("H", 8, 32)], nil, [[small]]),
    ([("H\nH\nH", 8, 32)], nil, [[small], [small], [small]]),
    ([("H ", 8, 32), ("H", 8, 64)], nil, [[small, large]]),
    ([("H\nH ", 8, 32), ("H", 8, 64), ("\nH", 8, 32)], nil, [[small], [small, large], [small]]),
    ([("H\nH ", 0, 32), ("H", 0, 64)], nil, []),
    ([("H ", 8, 32), ("H", 0, 64)], nil, [[small, system]]),
    ([("🧩", 8, 32)], nil, [[small, emoji]]),
    ([("H\n🧩\nH", 8, 32)], nil, [[small], [small, emoji], [small]]),
    ([("H\nH ", 8, 32), ("H", 8, 64)], 4, [[small], [small, large]]),
  ]
  for (runs, room, fonts) in cases where !fonts.isEmpty {
    let name = runs.map { "\($0.text.debugDescription) \($0.size)" }.joined(separator: ", ")
    let boxes = fonts.map(box)
    let lineHeight = room.map { CGFloat(-Float(bitPattern: UInt32($0 * 64))) }
    var bytes: [UInt8] = []
    let records = runs.map { run in
      defer { bytes += Array(run.text.utf8) }
      var record = ExactSceneMeasureRun()
      (record.style.size, record.style.family) = (Float(run.size), run.family)
      record.text_offset = UInt32(bytes.count)
      record.text_count = UInt32(run.text.utf8.count)
      return record
    }
    let view = SceneTextView(frame: NSRect(x: 0, y: 0, width: 200, height: 400))
    view.wantsLayer = true
    let scene = Snapshot()
    scene.runs = runs.map { ($0.text, face($0.family, $0.size)) }
    var fonts = MacUpdateFonts()
    view.configure(
      text: runs[0].text, font: face(runs[0].family, runs[0].size), lightInk: 0, darkInk: 0,
      hasInk: false, alignment: .left, decoration: 0, spacing: 0, lineHeight: lineHeight,
      clamp: 0, ellipsis: false, whitespace: 3,
      runs: runs.count == 1
        ? MacInlineRuns()
        : MacInlineRuns(SessionView(), scene, 0, "", &fonts))
    let label = view.label!
    let origins = view.textLines(label, view.readerText(label)).1
    var (top, expected) = (CGFloat.zero, [CGFloat]())
    for box in boxes {
      expected.append(top + box.above)
      top += box.above + box.below + (room ?? 0)
    }
    precondition(origins.map(\.y) == expected, "\(name) stands on \(origins), not \(expected)")

    for trim in [false, true] {
      var paragraph = ExactSceneMeasureParagraph()
      paragraph.strut = records[0].style
      paragraph.whitespace = 3
      if let lineHeight {
        (paragraph.strut.line_height_set, paragraph.strut.line_height) = (1, Float(lineHeight))
      }
      if trim {
        guard runs.count == 1 else { continue }
        paragraph.trim = SceneKernelTextBoxTrim.trimend.rawValue
        paragraph.edge = SceneKernelTextBoxEdge.textalphabetic.rawValue
      }
      var result = ExactSceneMetrics()
      measureStyledTextMac(
        records, records.count, &paragraph, bytes, bytes.count, 200, &result)
      let height = trim ? expected.last! : top - (room ?? 0)
      precondition(
        CGFloat(result.height) == height && CGFloat(result.baseline) == expected[0],
        "\(name) measured \(result), not \(height)")
    }
  }
}

final class SelectionDouble { func refresh() {} }
class MacGrowingBase: NSTextView {
  var growsWithText: Bool { false }
  var formatting: SelectionDouble?
  var authoredStyle: (font: NSFont, color: NSColor)?
  var placeholderField: NSTextField?
  let selectionWatch = SelectionDouble()
}

/// The lines of ink of a view, by their lower edges.
@MainActor private func inkEdges(_ view: NSView) -> [CGFloat] {
  let image = view.bitmapImageRepForCachingDisplay(in: view.bounds)!
  view.cacheDisplay(in: view.bounds, to: image)
  let scale = CGFloat(image.pixelsHigh) / view.bounds.height
  var (edges, inside) = ([CGFloat](), false)
  for y in 0..<image.pixelsHigh {
    let ink = (0..<image.pixelsWide).contains { image.colorAt(x: $0, y: y)!.alphaComponent > 0.5 }
    if inside && !ink { edges.append(CGFloat(y) / scale) }
    inside = ink
  }
  return edges
}

@MainActor func checkEditorLines() {
  for size: CGFloat in [28, 32, 64] {
    let font = face(8, size)
    let own = box([font])
    let line = own.above + own.below
    for (kind, room): (String, CGFloat) in [
      ("fixed", 0), ("growing", 0), ("growing", 4), ("reader", 0),
    ] {
      let area = MacGrowingArea(usingTextLayoutManager: true)
      area.frame = NSRect(x: 0, y: 0, width: 200, height: 3 * line + 2 * room)
      (area.textContainerInset, area.textContainer!.lineFragmentPadding) = (.zero, 0)
      (area.isVerticallyResizable, area.drawsBackground) = (false, false)
      let middle = box([font, NSFont(name: "AppleColorEmoji", size: size)!])
      let extra = kind != "reader" ? middle.above + middle.below - line : 0
      area.frame.size.height += extra
      let text = kind == "reader" ? "H\nH\nH" : "H\n🧩H\nH"
      if kind == "reader" {
        let label = NSAttributedString(
          string: text, attributes: [.font: font, .paragraphStyle: NSParagraphStyle()])
        area.textStorage!.setAttributedString(readerLines(strutted(label, font as CTFont), area))
      } else {
        (area.font, area.authoredStyle) = (font, (font, .black))
        area.string = text
        var style = ExactSceneTextStyle()
        if room > 0 {
          (style.line_height_set, style.line_height) = (1, -Float(bitPattern: UInt32(room * 64)))
        }
        if kind == "growing" { area.growingHeight = area.frame.height }
        area.applyGrowingEditor(style, grows: kind == "growing")
        if kind == "fixed" {
          let manager = area.textLayoutManager!
          area.minSize.height = 0
          manager.ensureLayout(for: manager.documentRange)
          precondition(
            manager.usageBoundsForTextContainer.height == 3 * line, "fixed editor raised at zero")
          area.minSize.height = area.frame.height
        }
      }
      let layout = area.textLayoutManager!
      layout.ensureLayout(for: layout.documentRange)
      let edges = inkEdges(area)
      var expected = (0..<3).map { CGFloat($0) * (line + room) + own.above }
      expected[2] += extra
      if extra > 0 { expected[1] = line + room + middle.above }
      precondition(
        layout.usageBoundsForTextContainer.height == 3 * line + 2 * room + extra
          && edges.count == 3
          && (kind == "reader" ? [0, 1, 2] : [0, 2]).allSatisfy {
            abs(edges[$0] - expected[$0]) <= 0.5
          },
        "\(kind) editor of \(size) stands on \(edges), not \(expected)")
      var selected: [CGRect] = []
      layout.enumerateTextSegments(in: layout.documentRange, type: .selection, options: []) {
        _, rect, _, _ in
        selected.append(rect)
        return true
      }
      precondition(
        selected.count == 3
          && zip(selected, 0...).allSatisfy {
            $0.minY <= expected[$1] - font.capHeight
              && $0.maxY >= expected[$1]
          },
        "\(kind) editor of \(size) selects \(selected)")
      if kind == "fixed" {
        area.minSize.height = line + 16
        area.textContainerInset.height = 8
        layout.ensureLayout(for: layout.documentRange)
        precondition(
          layout.usageBoundsForTextContainer.height == 3 * line,
          "fixed editor ignored padding")
        let content = layout.textContentManager as! NSTextContentStorage
        let paragraph = content.delegate?.textContentStorage?(
          content, textParagraphWith: NSRange(location: 2, length: 4))
        precondition(paragraph == nil, "fixed editor copied an unchanged paragraph")
        area.growingHeight = area.frame.height
        layout.ensureLayout(for: layout.documentRange)
        precondition(
          layout.usageBoundsForTextContainer.height == 3 * line + extra,
          "growing mode kept fixed limit")
        area.growingHeight = nil
        layout.ensureLayout(for: layout.documentRange)
        precondition(
          layout.usageBoundsForTextContainer.height == 3 * line, "fixed mode ignored padding")
        area.textContainerInset = .zero
        for height in [line, area.frame.height] {
          area.minSize.height = height
          layout.ensureLayout(for: layout.documentRange)
          let expected = 3 * line + (height == line ? 0 : extra)
          precondition(
            layout.usageBoundsForTextContainer.height == expected,
            "fixed editor of \(size) ignored a resize to \(height)")
        }
        var style = ExactSceneTextStyle()
        style.line_height_set = 1
        for height in [Float(line), -Float(bitPattern: 4 * 64)] {
          style.line_height = height
          area.applyGrowingEditor(style, grows: false)
          let content = layout.textContentManager as! NSTextContentStorage
          precondition(content.delegate == nil, "fixed editor overrode authored height")
        }
      }
      if kind != "reader" && room == 0 {
        area.frame.size.width = size * 2.2
        area.string = "HH H🧩 HH"
        area.applyGrowingEditor(ExactSceneTextStyle(), grows: kind == "growing")
        layout.ensureLayout(for: layout.documentRange)
        let wrapped = inkEdges(area)
        precondition(
          layout.usageBoundsForTextContainer.height == 3 * line + extra && wrapped.count == 3
            && abs(wrapped[0] - own.above) <= 0.5
            && abs(wrapped[2] - 2 * line - extra - own.above) <= 0.5,
          "wrapped editor of \(size) stands on \(wrapped), not \(own.above) and "
            + "\(2 * line + extra + own.above)")
        area.frame.size.width = 500
        layout.ensureLayout(for: layout.documentRange)
        precondition(
          layout.usageBoundsForTextContainer.height == line + extra,
          "widened editor of \(size) kept its wrapped height")
      }
    }
  }
}

@MainActor func checkFontLeading() {
  _ = NSApplication.shared
  let text = "HHHH HHHH HHHH"
  let bytes = Array(text.utf8)
  for (index, style, reference): (UInt32, NSFont.TextStyle, Font) in [
    (8, .footnote, .footnote), (5, .body, .body), (1, .title1, .title),
  ] {
    let size = NSFont.preferredFont(forTextStyle: style).pointSize
    let font = NSFont.systemFont(ofSize: size)
    let width = 4 * size
    let view = SceneTextView(frame: NSRect(x: 0, y: 0, width: width, height: 100))
    let reader = NSTextView(usingTextLayoutManager: true)
    reader.frame = view.bounds
    reader.textContainer?.lineFragmentPadding = 0
    reader.isVerticallyResizable = false
    reader.drawsBackground = false
    let scene = Snapshot()
    scene.runs = [("HHHH ", font), ("HHHH HHHH", font)]
    var fonts = MacUpdateFonts()
    let inline = MacInlineRuns(SessionView(), scene, 0, "", &fonts)
    for loose in [false, true] {
      let height = Float(bitPattern: 0xa000_0000 | (index + 1) << 20 | (loose ? 0x8000 : 0))
      var run = ExactSceneMeasureRun()
      run.style.size = Float(size)
      var paragraph = ExactSceneMeasureParagraph()
      paragraph.strut = run.style
      (paragraph.strut.line_height_set, paragraph.strut.line_height) = (1, height)
      let chosen = reference.leading(loose ? .loose : .tight)
      let single = systemLines("HHHH", chosen, width, 1)
      var one = ExactSceneMetrics()
      run.text_count = 4
      measureStyledTextMac(&run, 1, &paragraph, bytes, bytes.count, Float(width), &one)
      precondition(
        CGFloat(one.height) == single.height && CGFloat(one.baseline) == single.baselines[0],
        "single line measured \(one), expected \(single)")
      run.text_count = UInt32(bytes.count)
      for clamp in [1, 2, 0] {
        let (_, expected) = systemLines(text, chosen, width, clamp)
        let h = single.height + expected.last! - single.baselines[0]
        let name = "leading at \(size) pt, loose \(loose), clamp \(clamp)"
        var result = ExactSceneMetrics()
        paragraph.clamp = UInt32(clamp)
        measureStyledTextMac(&run, 1, &paragraph, bytes, bytes.count, Float(width), &result)
        precondition(
          CGFloat(result.baseline) == expected[0] && CGFloat(result.height) == h,
          "\(name) expected \(expected) in \(h), measured \(result)")
        for runs in [MacInlineRuns(), inline] {
          view.configure(
            text: text, font: font, lightInk: 0, darkInk: 0,
            hasInk: false, alignment: .left, decoration: 0, spacing: 0, lineHeight: CGFloat(height),
            clamp: clamp, ellipsis: false, whitespace: 0, runs: runs)
          let label = view.label!
          let content = view.readerText(label)
          let positions = view.textLines(label, content).1.map(\.y)
          reader.frame.size.height = CGFloat(result.height)
          reader.textContainer?.maximumNumberOfLines = clamp
          reader.textStorage!.setAttributedString(content)
          reader.textLayoutManager!.ensureLayout(for: reader.textLayoutManager!.documentRange)
          let selection = inkEdges(reader)
          precondition(
            positions == expected && selection == expected,
            "\(name) inline \(runs.joined != nil) expected \(expected), drew \(positions) and selected \(selection)"
          )
        }
        paragraph.trim = SceneKernelTextBoxTrim.trimend.rawValue
        paragraph.edge = SceneKernelTextBoxEdge.textalphabetic.rawValue
        measureStyledTextMac(&run, 1, &paragraph, bytes, bytes.count, Float(width), &result)
        precondition(CGFloat(result.height) == expected.last!, "\(name) trimmed to \(result)")
        paragraph.trim = 0
      }
      let editor = MacGrowingArea(usingTextLayoutManager: true)
      editor.frame = view.bounds
      editor.isVerticallyResizable = false
      editor.drawsBackground = false
      editor.textContainer!.lineFragmentPadding = 0
      editor.font = font
      editor.string = text
      editor.authoredStyle = (font, .black)
      editor.applyGrowingEditor(paragraph.strut)
      editor.textLayoutManager!.ensureLayout(for: editor.textLayoutManager!.documentRange)
      let style = editor.defaultParagraphStyle!
      let (_, lines) = systemLines(text, chosen, width, 0)
      precondition(
        inkEdges(editor) == lines
          && style.minimumLineHeight + style.lineSpacing == lines[1] - lines[0],
        "editor leading \(inkEdges(editor)), expected \(lines)")
      paragraph.direction = 4
      var vertical = ExactSceneMetrics()
      measureStyledTextMac(&run, 1, &paragraph, bytes, bytes.count, Float(width), &vertical)
      let columns = macColumns(view.readerText(view.label!), font, CGFloat(height), width)
      precondition(
        columns.pitch == lines[1] - lines[0] && vertical.height == Float(columns.extent)
          && vertical.baseline == Float(columns.pitch / 2),
        "vertical leading measured \(vertical), drew \(columns.pitch)")
      precondition(fixedLine(Optional(CGFloat(height))) == nil, "leading became a fixed line")
    }
  }
}
