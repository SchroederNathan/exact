import CoreText
import UIKit

func usesColumns(_ paragraph: ExactSceneMeasureParagraph) -> Bool {
  paragraph.direction & 4 != 0
}

private func columns(
  _ text: NSAttributedString, _ font: CTFont, _ height: CGFloat?, _ length: CGFloat,
  wrap: UInt32 = 0, direction: UInt32? = nil, ink: ((UIColor?) -> UIColor)? = nil
) -> VerticalText {
  // UILabel offsets a horizontal baseline within a fixed line box. Core Text
  // centers upright glyphs itself when it shapes a vertical line.
  let source = NSMutableAttributedString(attributedString: text)
  let all = NSRange(location: 0, length: source.length)
  source.removeAttribute(.baselineOffset, range: all)
  // The worker supplies font runs without a paragraph style.
  if let direction, source.length > 0,
    source.attribute(.paragraphStyle, at: 0, effectiveRange: nil) == nil
  {
    let style = NSMutableParagraphStyle()
    style.baseWritingDirection =
      direction & 3 == SceneKernelDirection.rtl.rawValue ? .rightToLeft : .leftToRight
    source.addAttribute(.paragraphStyle, value: style, range: all)
  }
  if let ink {
    text.enumerateAttribute(.foregroundColor, in: all) { color, range, _ in
      source.addAttribute(.foregroundColor, value: ink(color as? UIColor), range: range)
    }
  }
  let line = fontLine(height, font)?.pitch ?? fixedLine(height) ?? normalLineHeight(font as UIFont)
  return VerticalText(source, font, line, lineRoom(height), length, wrap: wrap)
}

func measureColumns(
  _ paragraph: ExactSceneMeasureParagraph, _ text: NSAttributedString,
  _ font: CTFont, _ height: CGFloat?, _ offer: Float
) -> ExactSceneMetrics {
  let white = SceneKernelWhiteSpace(rawValue: paragraph.whitespace)
  let length = white == .nowrap || white == .pre ? CGFloat.infinity : CGFloat(offer)
  let layout = columns(
    text, font, height, length, wrap: paragraph.wrap, direction: paragraph.direction)
  return ExactSceneMetrics(
    width: Float(layout.advance), height: Float(layout.extent),
    baseline: layout.lines.isEmpty ? 0 : Float(layout.pitch / 2))
}

@MainActor private final class ColumnStyle {
  let height: CGFloat?
  init(_ height: CGFloat?) { self.height = height }
}

@MainActor private var columnKey: UnsafeRawPointer {
  UnsafeRawPointer(Unmanaged.passUnretained(ColumnStyle.self as AnyObject).toOpaque())
}

@MainActor func selectionColumnHeight(_ label: UILabel) -> CGFloat? {
  objc_getAssociatedObject(label, columnKey) == nil ? nil : label.bounds.height
}

@MainActor func setColumns(_ label: UILabel, _ decoration: UInt32, _ height: CGFloat?) {
  let vertical = decoration & 4 != 0
  let old = objc_getAssociatedObject(label, columnKey) as? ColumnStyle
  guard vertical != (old != nil) || vertical && old?.height != height else { return }
  objc_setAssociatedObject(
    label, columnKey, vertical ? ColumnStyle(height) : nil, .OBJC_ASSOCIATION_RETAIN_NONATOMIC)
  label.setNeedsDisplay()
}

@MainActor struct ColumnLayout {
  let text: NSAttributedString
  let rect: CGRect
  let layout: VerticalText
  let flush: CGFloat

  init?(_ label: PlainTypographyLabel) {
    guard let style = objc_getAssociatedObject(label, columnKey) as? ColumnStyle,
      let source = label.attributedText, source.length > 0
    else { return nil }
    text = source
    rect = label.textContentBounds
    let length = label.lineBreakMode == .byClipping ? CGFloat.infinity : rect.height
    layout = columns(source, label.font as CTFont, style.height, length) { color in
      (color ?? label.textColor).resolvedColor(with: label.traitCollection)
    }
    flush = label.textAlignment == .center ? 0.5 : (label.textAlignment == .right ? 1 : 0)
  }
}

@MainActor func drawColumns(_ label: PlainTypographyLabel) -> Bool {
  guard let ctx = UIGraphicsGetCurrentContext(), let columns = ColumnLayout(label)
  else { return false }
  let rect = columns.rect
  ctx.saveGState()
  ctx.translateBy(x: 0, y: rect.minY + rect.maxY)
  ctx.scaleBy(x: 1, y: -1)
  columns.layout.draw(ctx, in: rect, flush: columns.flush)
  ctx.restoreGState()
  return true
}
