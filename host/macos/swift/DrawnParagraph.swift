import AppKit

// A text with links, which the uniform renderer draws (LLP 1172.023.007 D11). AppKit's text view follows
// them, and has their menu, the selection and what assistive technology reads.

/// Lays the reader's text out in the renderer's lines, and draws none of it but what a selection covers.
private final class DrawnLines: NSObject, NSTextLayoutManagerDelegate {
  static let key = Unmanaged.passUnretained(DrawnLines.self as AnyObject).toOpaque()

  weak var host: SessionView?
  weak var reader: MacParagraph?
  var wire = ""
  var document = ExglWire.DecodedDocument.empty
  var ink: (light: UInt32, dark: UInt32)?
  var links: ParagraphLinks?
  var inks: [ExglWire.Ink] = []
  var starts = Set<Int>() {
    didSet {
      guard starts != oldValue, let layout = reader?.textLayoutManager else { return }
      layout.invalidateLayout(for: layout.documentRange)
    }
  }

  static func of(_ reader: NSTextView) -> DrawnLines? {
    objc_getAssociatedObject(reader, key) as? DrawnLines
  }

  func textLayoutManager(
    _: NSTextLayoutManager, textLayoutFragmentFor _: NSTextLocation, in element: NSTextElement
  ) -> NSTextLayoutFragment {
    let fragment = Fragment(textElement: element, range: element.elementRange)
    fragment.lines = self
    return fragment
  }

  func textLayoutManager(
    _ manager: NSTextLayoutManager, shouldBreakLineBefore location: NSTextLocation,
    hyphenating _: Bool
  ) -> Bool { manager.starts(starts, at: location) }

  /// AppKit draws a fragment again when the selection in it changes.
  private final class Fragment: NSTextLayoutFragment {
    weak var lines: DrawnLines?

    override func draw(at point: CGPoint, in context: CGContext) {
      guard let layout = textLayoutManager else { return }
      var covered: [CGRect] = []
      for range in layout.textSelections.lazy.flatMap(\.textRanges) {
        guard let range = range.intersection(rangeInElement), !range.isEmpty else { continue }
        layout.enumerateTextSegments(in: range, type: .selection) { _, area, _, _ in
          covered.append(area)
          return true
        }
      }
      guard !covered.isEmpty else { return }
      let frame = layoutFragmentFrame
      context.saveGState()
      context.translateBy(x: point.x - frame.minX, y: point.y - frame.minY)
      context.clip(to: covered)
      MainActor.assumeIsolated { lines?.draw(frame, in: context) }
      context.restoreGState()
    }
  }

  @MainActor private func draw(_ part: CGRect, in context: CGContext) {
    guard let reader, let pages = host.flatMap(UniformPages.of) else { return }
    let drawing = macViewAppearance(reader)
    let dark = macAppearanceIsDark(drawing)
    context.setShouldSmoothFonts(false)
    ExglWire.draw(
      document.lines.filter { part.minY <= $0.originY && $0.originY < part.maxY }, in: context,
      origin: .zero, height: reader.bounds.height, font: { pages.font($0, $1) },
      ink: ink.map { packedCGColor(dark ? $0.dark : $0.light) } ?? macLabelInk(drawing),
      inks: inks, dark: dark, color: packedCGColor)
  }
}

/// Takes the lines and the links that the renderer draws, and says whether the text needs them set.
@MainActor func takeDrawnLines(
  _ reader: MacParagraph, _ host: SessionView, _ scene: Snapshot, _ id: UInt32,
  _ links: ParagraphLinks
) -> Bool {
  let lines = DrawnLines.of(reader) ?? DrawnLines()
  if lines.reader == nil {
    lines.reader = reader
    objc_setAssociatedObject(reader, DrawnLines.key, lines, .OBJC_ASSOCIATION_RETAIN_NONATOMIC)
    reader.textLayoutManager?.delegate = lines
  }
  (lines.host, lines.ink) = (host, scene.textInk(id))
  let wire = scene.sideText(id, .glyphlines)
  guard !macSameUTF8(wire, lines.wire) || links != lines.links else { return false }
  (lines.wire, lines.links, lines.inks) = (wire, links, [])
  lines.document = ExglWire.decodeWire(wire) ?? .empty
  let text = lines.document.sourceText
  let linked = links.applying(.link, to: NSAttributedString(string: text))
  linked.enumerateAttribute(.link, in: NSRange(location: 0, length: linked.length)) {
    link, range, _ in
    guard link != nil, let range = Range(range, in: text) else { return }
    let bytes = [range.lowerBound, range.upperBound].map {
      text.utf8.distance(from: text.startIndex, to: $0)
    }
    // CSS's `LinkText`, as the renderer has it.
    lines.inks.append(
      .init(
        bytes: bytes[0]..<bytes[1], light: 0x0000_eeff, dark: 0x9e9e_ffff,
        decorations: ExglWire.decoUnderline))
  }
  return true
}

@MainActor func drawnLines(_ source: NSAttributedString, _ reader: NSTextView)
  -> NSAttributedString?
{
  guard let lines = DrawnLines.of(reader), let pages = lines.host.flatMap(UniformPages.of),
    let text = lines.document.measured(source, font: { pages.font($0, $1) })
  else { return nil }
  let content = NSMutableAttributedString(attributedString: text)
  lines.starts = takeLineStarts(content)
  return content
}
