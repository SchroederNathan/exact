import CoreText

#if canImport(UIKit)
  import UIKit
#else
  import AppKit
#endif

/// Holds a paragraph's own font. CSS starts every line with a box of it. On iOS it also marks the
/// paragraphs that take the height of each line from its fonts.
let lineStrut = NSAttributedString.Key("ExactLineStrut")

/// A single-line input takes its height from this font.
let editorStrut = NSAttributedString.Key("ExactEditorStrut")

/// The room above and below the baseline that a line needs for `fonts` without a `line-height`:
/// the rounded ascent and descent, and half of the rounded line gap on each side, the smaller half
/// above (CSS Inline 3 §4.1).
func lineBox(_ fonts: [CTFont]) -> (above: CGFloat, below: CGFloat) {
  fonts.reduce((0, 0)) { box, font in
    let gap = CTFontGetLeading(font).rounded()
    return (
      max(box.above, CTFontGetAscent(font).rounded() + floor(gap / 2)),
      max(box.below, CTFontGetDescent(font).rounded() + ceil(gap / 2))
    )
  }
}

private func bundledLineFont<T>(_: T) -> Bool { false }

private func needsLineBox(_ font: CTFont) -> Bool {
  CTFontGetLeading(font) > 0 || bundledLineFont(font)
}

func normalBox(_ font: CTFont) -> (above: CGFloat, below: CGFloat)? {
  needsLineBox(font) ? lineBox([font]) : nil
}

/// The fonts that draw `line`, also those that stand in for a missing glyph, and its strut.
func lineFonts(_ line: CTLine) -> (fonts: [CTFont], strut: Bool) {
  var (fonts, strut) = ([CTFont](), false)
  for run in CTLineGetGlyphRuns(line) as! [CTRun] {
    let style = CTRunGetAttributes(run) as NSDictionary
    // Pass the string keys directly to avoid bridging typed keys on every run.
    if let font = style.object(forKey: editorStrut.rawValue as NSString) {
      return ([font as! CTFont], true)
    }
    if let font = style.object(forKey: kCTFontAttributeName as NSString) {
      fonts.append(font as! CTFont)
    }
    if !strut, let font = style.object(forKey: lineStrut.rawValue as NSString) {
      fonts.append(font as! CTFont)
      strut = true
    }
  }
  return (fonts, strut)
}

/// Use platform metrics unless a run or its paragraph needs a CSS line box.
func normalBox(_ line: CTLine) -> (above: CGFloat, below: CGFloat)? {
  let (fonts, strut) = lineFonts(line)
  return strut || fonts.contains(where: needsLineBox) ? lineBox(fonts) : nil
}

@inline(__always) func lineAdvances(_ text: some NSAttributedString, within _: CGFloat)
  -> NSAttributedString
{ text }

/// The fonts of all of `text`. Only text beyond ASCII can need others than its own.
func lineFonts(_ text: NSAttributedString) -> [CTFont] {
  if !text.string.utf8.allSatisfy({ $0 < 128 }) {
    return lineFonts(CTLineCreateWithAttributedString(lineAdvances(text, within: .infinity))).fonts
  }
  var fonts: [CTFont] = []
  text.enumerateAttribute(.font, in: NSRange(location: 0, length: text.length)) { font, _, _ in
    if let font { fonts.append(font as! CTFont) }
  }
  return fonts
}

/// The height of every line of `text`, or nil where its lines can differ: in runs of fonts with
/// different boxes, and for a glyph that comes from another font, such as an emoji.
func normalLineHeight(_ text: NSAttributedString, _ strut: CTFont) -> CGFloat? {
  let fonts = lineFonts(text)
  guard let first = fonts.first, let box = normalBox(first) else { return nil }
  return lineBox(fonts + [strut]) == box && fonts.allSatisfy { lineBox([$0]) == box }
    ? box.above + box.below : nil
}

/// A pill has the font of its label and takes part in the same line box.
/// A single-line input keeps the height of its own font.
func strutted(_ text: NSAttributedString, _ strut: CTFont, field: Bool = false)
  -> NSAttributedString
{
  let fonts = field ? [strut] : lineFonts(text) + [strut]
  guard text.length > 0, fonts.contains(where: needsLineBox) else { return text }
  let result = NSMutableAttributedString(attributedString: text)
  result.addAttribute(
    field ? editorStrut : lineStrut, value: strut, range: NSRange(location: 0, length: text.length))
  return result
}
