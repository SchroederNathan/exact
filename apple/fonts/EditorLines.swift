import CoreText

#if canImport(UIKit)
  import UIKit
#else
  import AppKit
#endif

/// TextKit draws fallback glyphs but sizes a line from the fonts named in its attributes.
/// Name the fallback fonts in the layout copy only, so typing and Undo keep the author's font.
private final class EditorLines: NSObject, NSTextContentStorageDelegate {
  var width: CGFloat?
  var available: CGFloat = .infinity

  func textContentStorage(_ content: NSTextContentStorage, textParagraphWith range: NSRange)
    -> NSTextParagraph?
  {
    guard range.length > 0, let text = content.textStorage?.attributedSubstring(from: range),
      !text.string.utf8.allSatisfy({ $0 < 128 }),
      let font = text.attribute(.font, at: 0, effectiveRange: nil),
      let base = text.attribute(.paragraphStyle, at: 0, effectiveRange: nil) as? NSParagraphStyle
    else { return nil }
    let strut = font as! CTFont
    let own = lineBox([strut])
    guard lineBox(lineFonts(text) + [strut]) != own,
      let container = content.textLayoutManagers.first?.textContainer
    else { return nil }
    let width = container.size.width - 2 * container.lineFragmentPadding
    let typesetter = CTTypesetterCreateWithAttributedString(text)
    var raised: NSMutableAttributedString?
    var start = 0
    while start < text.length {
      // A container without a width does not wrap its lines.
      let wraps = width > 0 && width.isFinite
      let count = wraps ? CTTypesetterSuggestLineBreak(typesetter, start, width) : text.length
      let row = NSRange(location: start, length: min(max(1, count), text.length - start))
      start = NSMaxRange(row)
      let line = CTTypesetterCreateLine(
        typesetter, CFRange(location: row.location, length: row.length))
      let box = lineBox(lineFonts(line).fonts + [strut])
      guard box != own else { continue }
      // Raising a line beyond the viewport can push its marks out of reach even after scrolling.
      guard box.above + box.below <= available else { continue }
      let copy = raised ?? NSMutableAttributedString(attributedString: text)
      raised = copy
      let style = base.mutableCopy() as! NSMutableParagraphStyle
      style.maximumLineHeight = box.above + box.below
      copy.addAttribute(.paragraphStyle, value: style, range: row)
      copy.removeAttribute(.baselineOffset, range: row)
      for run in CTLineGetGlyphRuns(line) as! [CTRun] {
        let span = CTRunGetStringRange(run)
        if let face = (CTRunGetAttributes(run) as NSDictionary)[kCTFontAttributeName] {
          copy.addAttribute(
            .font, value: face, range: NSRange(location: span.location, length: span.length))
        }
      }
    }
    return raised.map { NSTextParagraph(attributedString: $0) }
  }
}

@MainActor @inline(__always) func editorFallback(_ manager: NSTextLayoutManager?, _ enabled: Bool) {
  installLines(manager, enabled, EditorLines(), width: \.width)
}

@MainActor @inline(__always) func resizeEditorLines(
  _ manager: NSTextLayoutManager?, available: @autoclosure () -> CGFloat
) {
  guard let content = manager?.textContentManager as? NSTextContentStorage,
    let lines = content.delegate as? EditorLines
  else { return }
  let height = available()
  if lines.available != height {
    lines.available = height
    lines.width = nil
  }
  resizeLines(manager, \EditorLines.width)
}
