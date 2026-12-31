import CoreText

#if canImport(UIKit)
  import UIKit
#else
  import AppKit
#endif

// When the app also uses gaps, LineRoom supplies the concrete overloads.
func fixedLine<T: BinaryFloatingPoint>(_ height: T?) -> T? {
  height.flatMap { $0 < 0 ? nil : $0 }
}

func lineRoom(_ paragraph: some NSParagraphStyle) -> CGFloat { paragraph.lineSpacing }

/// The scene reserves negative line heights with zero gap for a font request.
private func leadingBits(_ height: Float) -> UInt32? {
  let bits = height.bitPattern
  return bits & 0xf800_7fff == 0xa000_0000 ? bits : nil
}

func looseLeading(_ height: Float) -> Bool {
  (leadingBits(height) ?? 0) & 0x8000 != 0
}

/// Use the category that sized the run, including a local Dynamic Type limit.
func fontLine(_ height: CGFloat?, _ face: @autoclosure () -> CTFont)
  -> (pitch: CGFloat, first: CGFloat, height: CGFloat)?
{
  guard let height, let bits = leadingBits(Float(height)) else { return nil }
  let index = Int(bits >> 20 & 127) - 1
  let loose = bits & 0x8000 != 0
  let font = face()
  var base = font
  let size = CTFontGetSize(font)
  #if canImport(UIKit)
    if leadingStyles.indices.contains(index), let category = textSizeCategory(bits >> 16 & 15) {
      let traits = UITraitCollection(preferredContentSizeCategory: category)
      base = UIFont.preferredFont(forTextStyle: leadingStyles[index], compatibleWith: traits)
    }
    let trait: UIFontDescriptor.SymbolicTraits = loose ? .traitLooseLeading : .traitTightLeading
    let first = CTFontGetAscent(font)
    let natural = first + CTFontGetDescent(font)
  #else
    if leadingStyles.indices.contains(index) {
      base = NSFont.preferredFont(forTextStyle: leadingStyles[index])
    }
    let trait: NSFontDescriptor.SymbolicTraits = loose ? .looseLeading : .tightLeading
    let first = CTFontGetAscent(font).rounded()
    let natural = first + ceil(CTFontGetDescent(font))
  #endif
  let request = CTFontSymbolicTraits(rawValue: UInt32(trait.rawValue))
  let chosen = CTFontCreateCopyWithSymbolicTraits(base, 0, nil, request, request) ?? base
  let pitch = CTFontGetAscent(chosen) + CTFontGetDescent(chosen) + CTFontGetLeading(chosen)
  return ((pitch * size / CTFontGetSize(chosen)).rounded(), first, natural)
}

/// A fixed pitch lets the existing line breaker count wrapped and clamped lines.
/// The first line has only the font's ascent and descent.
func measureLeading(
  _ p: ExactSceneMeasureParagraph, _ face: @autoclosure () -> CTFont,
  _ measure: (ExactSceneMeasureParagraph) -> ExactSceneMetrics
) -> ExactSceneMetrics {
  guard p.strut.line_height_set != 0,
    let line = fontLine(Optional(CGFloat(p.strut.line_height)), face())
  else { return measure(p) }
  var resolved = p
  resolved.strut.line_height = Float(line.pitch)
  var metrics = measure(resolved)
  if metrics.height > 0 {
    #if os(macOS)
      if MacTextBox.endsAtBaseline(p) {
        metrics.height += Float(line.first) - metrics.baseline
        metrics.baseline = Float(line.first)
        return metrics
      }
    #else
      // A vertical line occupies a whole column, with its baseline at the center.
      if p.direction & 4 != 0 { return metrics }
    #endif
    metrics.baseline = Float(line.first)
    metrics.height += Float(line.height - line.pitch)
  }
  return metrics
}
