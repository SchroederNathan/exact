import CoreText
import ExactAppModules

import enum ExactModules.ModuleCallError

#if os(iOS)
  import UIKit
  typealias Ink = UIColor
#else
  import AppKit
  typealias Ink = NSColor
#endif

final class ReadingTextModule: ExactModule {
  override class var views: [String: ExactNativeFactory] {
    [Sentence.tag: Sentence.factory { _, events in Sentence(events: events) }]
  }
}

private struct Part: Equatable {
  let id: String
  let range: NSRange
}

private final class Document {
  let text: String
  var bases: [Part] = []
  var spans: [Part] = []
  var readings: [(Part, String)] = []

  init(_ runs: [ReadingRun]) throws {
    text = runs.map(\.base).joined()
    var edges = Set(text.indices.map { $0.utf16Offset(in: text) })
    edges.insert(text.utf16.count)
    var start = 0
    for run in runs {
      let length = run.base.utf16.count
      guard edges.contains(start + length) else {
        throw ModuleCallError.invalidArgument(
          field: "runs",
          detail: "Run \(run.id) ends inside a character. Keep the whole character in one run.")
      }
      let base = Part(id: run.id, range: NSRange(location: start, length: length))
      bases.append(base)
      if let ruby = run.reading, !ruby.isEmpty, length > 0 { readings.append((base, ruby)) }
      defer { start += length }
      guard !run.spans.isEmpty else { continue }
      var last = 0
      for span in run.spans.sorted(by: { $0.start < $1.start }) {
        guard let a = Int(exactly: span.start), let b = Int(exactly: span.end),
          a >= last, b > a, b <= length, edges.contains(start + a), edges.contains(start + b)
        else {
          throw ModuleCallError.invalidArgument(
            field: "spans",
            detail:
              "Give span \(span.id) of run \(run.id) whole characters in UTF-16 offsets without overlap."
          )
        }
        spans.append(Part(id: span.id, range: NSRange((start + a)..<(start + b))))
        last = b
      }
    }
  }
}

// TextKit lays out the original paragraph. Selection and accessibility read the backing
// store, which has a square for each hidden UTF-16 unit to preserve range offsets.
private final class Blanks: NSObject, NSTextContentStorageDelegate {
  let source: NSString
  let parts: [Part]
  let placeholder: String

  init(_ document: Document, parts: [Part], placeholder: String) {
    source = document.text as NSString
    self.parts = parts
    self.placeholder = placeholder
  }

  var storageText: String {
    var units = Array((source as String).utf16)
    for part in parts {
      for index in part.range.location..<NSMaxRange(part.range) {
        // Keep the paragraph boundaries that TextKit requests from its delegate.
        if let scalar = UnicodeScalar(units[index]), CharacterSet.newlines.contains(scalar) {
          continue
        }
        units[index] = 0x25A1
      }
    }
    return String(decoding: units, as: UTF16.self)
  }

  func textContentStorage(_ storage: NSTextContentStorage, textParagraphWith range: NSRange)
    -> NSTextParagraph?
  {
    guard NSMaxRange(range) <= source.length, let text = storage.textStorage else { return nil }
    let paragraph = NSMutableAttributedString(string: source.substring(with: range))
    text.enumerateAttributes(in: range) { attributes, subrange, _ in
      paragraph.setAttributes(
        attributes,
        range: NSRange(
          location: subrange.location - range.location, length: subrange.length))
    }
    return NSTextParagraph(attributedString: paragraph)
  }

  func label(_ range: NSRange) -> String {
    guard range.location != NSNotFound, NSMaxRange(range) <= source.length else { return "" }
    let result = NSMutableString(string: source.substring(with: range))
    for part in parts.reversed() {
      let overlap = NSIntersectionRange(part.range, range)
      if overlap.length > 0 {
        result.replaceCharacters(
          in: NSRange(
            location: overlap.location - range.location, length: overlap.length), with: placeholder)
      }
    }
    return result as String
  }
}

final class Sentence: LocalReadingText_ReadingText {
  private let page = ReadingView()
  private var props: Props?
  private var document: Document?
  private var typography = ReadingFont()
  private var foreground: Ink?
  #if os(iOS)
    private var preferred: UIContentSizeCategory?
    private var textSize: UIContentSizeCategory {
      page.traitCollection.preferredContentSizeCategory
    }
  #else
    private var preferred: BodyFont?
    private var textSize: BodyFont { page.bodyFont }
  #endif
  private var body: BodyFont?
  private var label: (line: NSAttributedString, visible: Int)?
  private var reported = CGSize.zero
  private var blanks: Blanks?
  private var marks: [Part] = []
  private var color: Ink?
  override var view: ExactNativeView { page }
  #if os(macOS)
    override var keyView: NSView? { page.text.isSelectable ? page.text : nil }
  #endif

  override init(events: ExactNativeEvents) {
    super.init(events: events)
    page.prepare(self)
  }

  override func update(_ next: Props) throws {
    guard next.scale > 0, next.scale <= 1 else {
      throw ModuleCallError.invalidArgument(
        field: "scale", detail: "Use a number above 0 and up to 1.")
    }
    let fill = try next.highlightColor.map { try paint($0, field: "highlightColor") }
    let nextFont = try ReadingFont(family: next.fontFamily, size: next.fontSize, lang: next.lang)
    let ink: Ink?
    switch next.color?.trimmingCharacters(in: .whitespacesAndNewlines).lowercased() {
    case nil, "-exact-label": ink = nil
    case "-exact-secondary-label":
      #if os(iOS)
        ink = .secondaryLabel
      #else
        ink = .secondaryLabelColor
      #endif
    case let raw?: ink = try paint(raw, field: "color")
    }
    // Contract keys preserve their bytes. Span offsets refer to the original UTF-16 base.
    let sameRuns = props?.runs.elementsEqual(next.runs) { old, new in
      old.id.utf8.elementsEqual(new.id.utf8) && old.base.utf16.elementsEqual(new.base.utf16)
        && old.reading == new.reading
        && old.spans.elementsEqual(new.spans) {
          $0.start == $1.start && $0.end == $1.end && $0.id.utf8.elementsEqual($1.id.utf8)
        }
    }
    let replace = sameRuns != true || props?.singleLine != next.singleLine
    if replace { document = try Document(next.runs) }
    let previousBlanks = blanks
    updateBlanks(next, replace: replace)
    let replaceText = replace || blanks !== previousBlanks
    let restyle =
      replaceText || props?.scale != next.scale || typography != nextFont
      || props?.color != next.color
    typography = nextFont
    foreground = ink
    let reveal =
      restyle
      || props?.revealed.elementsEqual(next.revealed) {
        $0.utf8.elementsEqual($1.utf8)
      } != true
    props = next
    guard let document else { return }
    let marked = Set((next.highlighted ?? []).map { Data($0.utf8) })
    marks =
      marked.isEmpty
      ? [] : (document.bases + document.spans).filter { marked.contains(Data($0.id.utf8)) }
    color = fill
    if restyle || (reveal && next.singleLine) {
      style(replace: replaceText)
    } else if reveal {
      annotate()
    }
    page.refresh()
  }

  private func updateBlanks(_ next: Props, replace: Bool) {
    guard let document, let hidden = next.hiddenSpans, !hidden.isEmpty else {
      blanks = nil
      return
    }
    let sameIDs = props?.hiddenSpans?.elementsEqual(hidden) { $0.utf8.elementsEqual($1.utf8) }
    if !replace, sameIDs == true, props?.placeholder == next.placeholder { return }
    let ids = Set(hidden.map { Data($0.utf8) })
    let parts = document.spans.filter { ids.contains(Data($0.id.utf8)) }
    let placeholder = next.placeholder.flatMap { $0.isEmpty ? nil : $0 } ?? "□"
    if parts.isEmpty {
      blanks = nil
    } else if replace || blanks?.parts != parts || blanks?.placeholder != placeholder {
      blanks = Blanks(document, parts: parts, placeholder: placeholder)
    }
  }

  private func style(replace: Bool, traitsChanged: Bool = false) {
    guard let document, let props else { return }
    preferred = textSize
    let font = typography.resolve(in: page)
    if traitsChanged && font == body { return }
    body = font
    let paragraph = NSMutableParagraphStyle()
    // TextKit reserves the horizontal advance of ruby but uses the base font for line height.
    let room = document.readings.isEmpty ? 0 : ceil((font.ascender - font.descender) * props.scale)
    paragraph.lineSpacing = room
    page.inset(room)
    let storage = page.storage
    if replace {
      page.clearSelection()
      let content = page.text.textLayoutManager?.textContentManager as? NSTextContentStorage
      content?.delegate = props.singleLine ? nil : blanks
    }
    page.setSingleLine(props.singleLine)
    storage.beginEditing()
    if props.singleLine {
      // Keep UTF-16 offsets intact when flattening hard line breaks.
      storage.mutableString.setString(
        String(
          decoding: document.text.utf16.map { unit in
            if let scalar = UnicodeScalar(unit), CharacterSet.newlines.contains(scalar) {
              return 32
            }
            return unit
          }, as: UTF16.self))
    } else if replace {
      storage.mutableString.setString(blanks?.storageText ?? document.text)
    }
    var attributes: [NSAttributedString.Key: Any] = [
      .font: font, .foregroundColor: foreground ?? page.ink, .paragraphStyle: paragraph,
    ]
    attributes[.init(kCTLanguageAttributeName as String)] = props.lang
    storage.setAttributes(
      attributes,
      range: NSRange(location: 0, length: storage.length))
    annotate()
    storage.endEditing()
    label = props.singleLine ? (NSAttributedString(attributedString: storage), storage.length) : nil
    if props.singleLine { reported.width = 0 }
  }

  private func annotate() {
    guard let document, let props else { return }
    let visible = Set(props.revealed.map { Data($0.utf8) })
    let storage = page.storage
    storage.beginEditing()
    var spoken: [String] = []
    for (base, reading) in document.readings {
      var attributes: [CFString: Any] = [kCTRubyAnnotationSizeFactorAttributeName: props.scale]
      if !visible.isEmpty && visible.contains(Data(base.id.utf8)) {
        if !props.singleLine {
          let name =
            blanks?.label(base.range) ?? (document.text as NSString).substring(with: base.range)
          spoken.append("\(name) \(reading)")
        }
      } else {
        attributes[kCTForegroundColorAttributeName] = Ink.clear.cgColor
      }
      let ruby = CTRubyAnnotationCreateWithAttributes(
        .auto, props.singleLine ? .none : .auto, .before, reading as CFString,
        attributes as CFDictionary)
      storage.addAttribute(
        NSAttributedString.Key(kCTRubyAnnotationAttributeName as String),
        value: ruby, range: base.range)
    }
    storage.endEditing()
    page.describe(spoken.isEmpty ? nil : spoken.joined(separator: ", "))
  }

  // Measure the ellipsis with the prefix. A break may divide plain text, never a ruby base.
  private func fit(_ line: NSAttributedString, document: Document, width: CGFloat) -> Int {
    func fits(_ value: NSAttributedString) -> Bool {
      CTLineGetTypographicBounds(CTLineCreateWithAttributedString(value), nil, nil, nil) <= width
    }
    let storage = page.storage
    if fits(line) {
      storage.setAttributedString(line)
      return line.length
    }
    var attributes = line.attributes(at: 0, effectiveRange: nil)
    attributes.removeValue(forKey: NSAttributedString.Key(kCTRubyAnnotationAttributeName as String))
    let ellipsis = NSAttributedString(string: "…", attributes: attributes)
    let text = line.string
    var readings = document.readings[...]
    let cuts = text.indices.compactMap { index -> Int? in
      let offset = index.utf16Offset(in: text)
      while let first = readings.first, NSMaxRange(first.0.range) <= offset {
        readings.removeFirst()
      }
      if let first = readings.first, first.0.range.location < offset { return nil }
      return offset
    }
    var low = 0
    var high = cuts.count
    // Preserve a line fragment even when the ellipsis itself cannot fit.
    var best = NSAttributedString(string: "\u{200B}", attributes: attributes)
    while low < high {
      let mid = (low + high) / 2
      let candidate = NSMutableAttributedString(
        attributedString: line.attributedSubstring(from: NSRange(0..<cuts[mid])))
      candidate.append(ellipsis)
      if fits(candidate) {
        best = candidate
        low = mid + 1
      } else {
        high = mid
      }
    }
    storage.setAttributedString(best)
    return max(0, best.length - 1)
  }

  func layout() {
    guard page.bounds.width > 0 else { return }
    if typography.followsBody && preferred != textSize {
      style(replace: false, traitsChanged: true)
    }
    if let line = label?.line, let document, reported.width != page.bounds.width {
      let visible = fit(line, document: document, width: page.bounds.width)
      label?.visible = visible
    }
    if let blanks, let manager = page.text.textLayoutManager {
      // A foreground attribute in storage would break one ruby into separate annotations.
      for part in blanks.parts {
        if let range = textRange(part, manager) {
          manager.addRenderingAttribute(.foregroundColor, value: Ink.clear, for: range)
        }
      }
    }
    let size = CGSize(width: page.bounds.width, height: max(1, ceil(page.measuredHeight)))
    if reported != size {
      reported = size
      events.intrinsicSize(size)
    }
  }

  private func textRange(_ part: Part, _ manager: NSTextLayoutManager) -> NSTextRange? {
    let end = label?.visible ?? page.storage.length
    guard part.range.location < end,
      let a = manager.location(manager.documentRange.location, offsetBy: part.range.location),
      let b = manager.location(a, offsetBy: min(part.range.length, end - part.range.location))
    else { return nil }
    return NSTextRange(location: a, end: b)
  }

  private func boxes(_ part: Part, _ visit: (CGRect) -> Void) {
    guard let manager = page.text.textLayoutManager, let range = textRange(part, manager) else {
      return
    }
    manager.enumerateTextSegments(in: range, type: .standard, options: .rangeNotRequired) {
      _, rect, _, _ in
      visit(rect.offsetBy(dx: self.page.origin.x, dy: self.page.origin.y))
      return true
    }
  }

  func draw(_ context: CGContext, accent: Ink) {
    drawHighlights(context, accent: accent)
    if let blanks {
      context.setFillColor((foreground ?? page.ink).cgColor)
      for part in blanks.parts {
        boxes(part) { rect in
          context.fill(
            CGRect(x: rect.minX + 1, y: rect.maxY - 2, width: max(0, rect.width - 2), height: 1))
        }
      }
    }
  }

  private func drawHighlights(_ context: CGContext, accent: Ink) {
    guard !marks.isEmpty, let font = body else { return }
    context.setFillColor((color ?? accent.withAlphaComponent(0.25)).cgColor)
    for part in marks {
      boxes(part) { rect in
        context.addRect(
          CGRect(
            x: rect.minX, y: rect.midY - font.pointSize / 2, width: rect.width,
            height: font.pointSize))
      }
    }
    context.fillPath()
  }

  var accessibleText: String? {
    blanks.map { $0.label(NSRange(location: 0, length: $0.source.length)) }
  }

  var maskedText: ((NSRange) -> String)? { blanks?.label }

  func lookupActions<Action>(
    addingTo actions: [Action]?, make: (String, @escaping () -> Bool) -> Action
  ) -> [Action]? {
    guard let document, props?.singleLine == false, !document.spans.isEmpty else { return actions }
    let text = document.text as NSString
    var result = actions ?? []
    for (index, span) in document.spans.enumerated() {
      let name = "\(blanks?.label(span.range) ?? text.substring(with: span.range)) \(index + 1)"
      result.append(
        make(name) { [weak self, weak document] in
          // VoiceOver can keep an action after the view has changed sentences.
          guard let self, let document, self.document === document else { return false }
          do {
            try self.emitActivated(span.id)
            return true
          } catch {
            return false
          }
        })
    }
    return result
  }

  func span(at point: CGPoint) -> String? {
    guard let document else { return nil }
    for span in document.spans {
      var hit = false
      boxes(span) { hit = hit || $0.contains(point) }
      if hit { return span.id }
    }
    return nil
  }
}

private func paint(_ raw: String, field: String) throws -> Ink {
  let value = raw.lowercased().trimmingCharacters(in: .whitespacesAndNewlines)
  func hex(_ text: String) -> Ink? {
    let digits = text.trimmingCharacters(in: .whitespacesAndNewlines)
    guard digits.first == "#", [4, 5, 7, 9].contains(digits.count),
      digits.dropFirst().allSatisfy(\.isHexDigit)
    else { return nil }
    var bytes = String(digits.dropFirst())
    if bytes.count < 6 { bytes = bytes.map { "\($0)\($0)" }.joined() }
    guard let rgba = UInt32(bytes + (bytes.count == 6 ? "ff" : ""), radix: 16) else { return nil }
    func component(_ shift: Int) -> CGFloat { CGFloat((rgba >> shift) & 255) / 255 }
    return Ink(red: component(24), green: component(16), blue: component(8), alpha: component(0))
  }
  if let single = hex(value) { return single }
  let pair = value.dropFirst("light-dark(".count).dropLast().components(separatedBy: ",")
  guard value.hasPrefix("light-dark("), value.hasSuffix(")"), pair.count == 2,
    let light = hex(pair[0]), let dark = hex(pair[1])
  else {
    throw ModuleCallError.invalidArgument(
      field: field,
      detail: "Use a hex color or light-dark() with two hex colors.")
  }
  #if os(iOS)
    return Ink { $0.userInterfaceStyle == .dark ? dark : light }
  #else
    return Ink(name: nil) { $0.bestMatch(from: [.darkAqua, .aqua]) == .darkAqua ? dark : light }
  #endif
}
