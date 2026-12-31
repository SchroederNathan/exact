#if canImport(UIKit)
  import UIKit
  private typealias Face = UIFont
#else
  import AppKit
  private typealias Face = NSFont
#endif

/// Marks where a line starts, through whitespace collapse and without a character of its own.
private let lineStart = NSAttributedString.Key("ExactLineStart")

extension ExglWire.DecodedDocument {
  /// `source` with the fonts and the heights of these lines, and with marks for `takeLineStarts`.
  /// None when the lines are of another text.
  func measured(_ source: NSAttributedString, font: (UInt32, UInt32) -> UnsafeRawPointer?)
    -> NSAttributedString?
  {
    guard source.length > 0, let first = lines.first,
      sourceText.utf8.elementsEqual(source.string.utf8),
      let base = source.attribute(.paragraphStyle, at: 0, effectiveRange: nil) as? NSParagraphStyle,
      let style = base.mutableCopy() as? NSMutableParagraphStyle
    else { return nil }
    let bytes = sourceText.utf8
    func position(_ offset: Int) -> Int {
      bytes.index(bytes.startIndex, offsetBy: offset).utf16Offset(in: sourceText)
    }
    let content = NSMutableAttributedString(attributedString: source)
    let all = NSRange(location: 0, length: source.length)
    style.minimumLineHeight = first.height
    style.maximumLineHeight = first.height
    for (i, line) in lines.enumerated() {
      // A fallback glyph can be taller than the surrounding text.
      style.minimumLineHeight = min(style.minimumLineHeight, line.height)
      style.maximumLineHeight = max(style.maximumLineHeight, line.height)
      for run in line.runs {
        guard let start = run.sourceStarts.min(), let end = run.sourceEnds.max(),
          let ref = font(run.faceIndex, run.sizeBits)
        else { continue }
        let face = Unmanaged<Face>.fromOpaque(ref).takeUnretainedValue()
        content.addAttribute(.font, value: face, range: NSRange(position(start)..<position(end)))
      }
      if i > 0, let start = line.runs.lazy.flatMap(\.sourceStarts).min(), start < bytes.count {
        content.addAttribute(
          lineStart, value: i, range: NSRange(location: position(start), length: 1))
      }
    }
    content.addAttribute(.paragraphStyle, value: style, range: all)
    // A baseline offset shortens TextKit’s line fragment even with a fixed height.
    content.removeAttribute(.baselineOffset, range: all)
    return content
  }
}

/// Takes the marks out of `text`, and gives where they were.
func takeLineStarts(_ text: NSMutableAttributedString) -> Set<Int> {
  var starts = Set<Int>()
  let range = NSRange(location: 0, length: text.length)
  text.enumerateAttribute(lineStart, in: range) { value, range, _ in
    if value != nil { starts.insert(range.location) }
  }
  text.removeAttribute(lineStart, range: range)
  return starts
}

extension NSTextLayoutManager {
  /// Whether `location` is that of one of `starts`.
  func starts(_ starts: Set<Int>, at location: NSTextLocation) -> Bool {
    starts.contains(offset(from: documentRange.location, to: location))
  }
}
