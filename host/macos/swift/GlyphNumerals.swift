import AppKit

@MainActor func presentMacGlyphNumber(
  _ view: MacGlyphTextView, _ ink: @autoclosure () -> CGColor
) -> Bool {
  guard let number = macNumber(view), let line = view.decodedLines.first,
    let run = line.runs.first,
    let ref = view.font(run.faceIndex, run.sizeBits)
  else { return false }
  let font = Unmanaged<CTFont>.fromOpaque(ref).takeUnretainedValue()
  number.show(
    view.sourceText, font as NSFont, ink(),
    CGPoint(x: line.originX, y: line.originY + line.baseline))
  return true
}
