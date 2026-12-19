import UIKit

@MainActor
func paragraphOwner(_ host: SessionView, _ id: UInt32) -> Bool {
  guard let snapshot = host.snapshot else { return false }
  return !paragraphChildren(snapshot, id).isEmpty
}

@MainActor
private func paragraphChildren(_ snapshot: Snapshot, _ id: UInt32) -> [UInt32] {
  guard let node = snapshot.node(id), node.kind == SceneKind.text.rawValue,
    node.flags & SceneFlag.pressable != 0
      || snapshot.node(snapshot.parent(id))?.kind != SceneKind.text.rawValue
  else { return [] }
  return snapshot.children(id)
}

@inline(__always) private func truncatedControl<T: UIView>(_: T?) -> Bool { false }
@MainActor
func spokenByParagraph(_ host: SessionView, _ id: UInt32, _ automation: Bool) -> Bool {
  if truncatedControl(host.views[id]) { return true }
  guard let snapshot = host.snapshot, host.views[id] is UILabel,
    snapshot.role(id) == .text, !(automation && host.testIdentifier(id) != nil)
  else { return false }
  var parent = snapshot.parent(id)
  while let at = UInt32(exactly: parent), snapshot.node(at)?.kind == SceneKind.text.rawValue {
    let next = snapshot.parent(at)
    let role = snapshot.role(at)
    if (role != .none && role != .text) || snapshot.node(next)?.kind != SceneKind.text.rawValue {
      return host.views[at]?.isAccessibilityElement == true
    }
    parent = next
  }
  return false
}

// Read the committed scene. Sibling labels can still hold the preceding revision.
@MainActor
func inlineParagraph(
  _ host: SessionView, _ id: UInt32, _ label: UILabel?, _ height: CGFloat?,
  _ direction: NSWritingDirection, _ hyphenate: Bool, _ white: UInt32
) -> NSAttributedString? {
  guard let snapshot = host.snapshot else { return nil }
  let children = paragraphChildren(snapshot, id)
  guard !children.isEmpty else { return nil }
  func isLink(_ node: UInt32) -> Bool {
    #if HREFS
      return snapshot.row(node, .href) as ExactSceneHref? != nil
    #else
      return false
    #endif
  }
  func ink(_ child: UInt32, _ linked: Bool) -> UIColor {
    #if HREFS
      if linked {
        let run: ExactSceneTextColour? = snapshot.row(child, .textcolour)
        return run.map { host.packedControlColour($0.light, $0.dark) } ?? .link
      }
    #endif
    #if APPEARANCE
      return host.labelInk(snapshot.row(child, .textcolour))
    #else
      return .label
    #endif
  }
  let content = NSMutableAttributedString(string: "")
  var spoken: String?
  let ownerIsLink = isLink(id)
  var stack = children.reversed().map { ($0, true, ownerIsLink, UInt32?.none) }
  while let (child, include, parentIsLink, parentControl) = stack.popLast() {
    guard let node = snapshot.node(child), node.kind == SceneKind.text.rawValue else { continue }
    let linked = parentIsLink || isLink(child)
    let control = node.flags & SceneFlag.pressable != 0 ? child : parentControl
    var speak = include
    if speak {
      var hidden = node.flags & SceneFlag.authoredInert != 0
      #if ACCESSIBILITY
        hidden = hidden || host.accessState(child) & SceneState.hidden != 0
      #endif
      if hidden || exact_snapshot_row(snapshot.raw, SceneTable.label.rawValue, UInt64(child)) != nil
      {
        // Copy the prefix only when the accessible text diverges from the visible runs.
        if spoken == nil { spoken = content.string }
        if !hidden { spoken?.append(snapshot.name(child)) }
        speak = false
      }
    }
    let nested = snapshot.children(child)
    if !nested.isEmpty {
      for run in nested.reversed() { stack.append((run, speak, linked, control)) }
      continue
    }
    let text = snapshot.text(child)
    if speak { spoken?.append(text) }
    if text.isEmpty { continue }
    guard let label else {
      content.mutableString.append(text)
      continue
    }
    let run = host.textStyle(child)
    var attributes = lineAttributes(
      host.platformFont(child), height, label.textAlignment, label.lineBreakMode,
      CGFloat(run?.spacing ?? 0), direction, hyphenate: hyphenate)
    attributes.merge(textDecoration(run?.decoration ?? 0)) { _, new in new }
    attributes[.foregroundColor] = ink(child, linked)
    #if APPEARANCE
      if let paint: ExactScenePaint = snapshot.row(child, .paint) {
        let fill = host.packedColour(paint.background_light, paint.background_dark)
        attributes[.backgroundColor] = fill
        if let height, height > 0, fill.cgColor.alpha > 0 {
          (label as? TypographyLabel)?.inlineFillHeight = height
        }
      }
    #endif
    // Keep ownership through whitespace collapse, styled descendants and repeated words.
    if let control { attributes[inlineTarget] = NSNumber(value: control) }
    content.append(NSAttributedString(string: text, attributes: attributes))
  }
  let final = paragraphText(content, white)
  if let owner = host.views[id], snapshot.role(id) != .none,
    exact_snapshot_row(snapshot.raw, SceneTable.label.rawValue, UInt64(id)) == nil
  {
    host.accessCustom.insert(id)
    owner.accessibilityLabel =
      spoken.map {
        paragraphText(NSAttributedString(string: $0), white).string
      } ?? final.string
  }
  return final
}

let inlineTarget = NSAttributedString.Key("ExactInlineTarget")

#if APPEARANCE
  // UILabel draws an attributed background at the line top, ignoring half-leading.
  // Only the drawing copy loses the fill. Selection and copy keep the source runs.
  @MainActor func paintInlineFills(_ label: UILabel, in box: CGRect, height: CGFloat) {
    guard let source = label.attributedText, source.length > 0,
      let context = UIGraphicsGetCurrentContext()
    else { return }
    let ink = NSTextStorage(attributedString: source)
    let all = NSRange(location: 0, length: source.length)
    ink.removeAttribute(.backgroundColor, range: all)
    label.attributedText = ink
    let layout = NSLayoutManager()
    let container = NSTextContainer(
      size: CGSize(width: box.width, height: .greatestFiniteMagnitude))
    container.lineFragmentPadding = 0
    container.maximumNumberOfLines = label.numberOfLines
    let style = source.attribute(.paragraphStyle, at: 0, effectiveRange: nil) as? NSParagraphStyle
    container.lineBreakMode = style?.lineBreakMode ?? label.lineBreakMode
    // UILabel wraps before it truncates the final line. TextKit needs separate modes.
    if label.numberOfLines > 1 && container.lineBreakMode == .byTruncatingTail {
      source.enumerateAttribute(.paragraphStyle, in: all) { value, range, _ in
        guard let p = (value as? NSParagraphStyle)?.mutableCopy() as? NSMutableParagraphStyle
        else { return }
        p.lineBreakMode = .byWordWrapping
        ink.addAttribute(.paragraphStyle, value: p, range: range)
      }
    }
    layout.addTextContainer(container)
    ink.addLayoutManager(layout)
    layout.ensureLayout(for: container)
    context.saveGState()
    defer { context.restoreGState() }
    var top = box.minY
    layout.enumerateLineFragments(forGlyphRange: layout.glyphRange(for: container)) {
      _, used, _, row, _ in
      defer { top += height }
      guard row.length > 0, used.width > 0 else { return }
      let cut = layout.truncatedGlyphRange(inLineFragmentForGlyphAt: row.location)
      let end = min(NSMaxRange(row), cut.location)
      guard end > row.location else { return }
      let visible = NSRange(row.location..<end)
      let range = layout.characterRange(forGlyphRange: visible, actualGlyphRange: nil)
      source.enumerateAttributes(in: range, options: []) { attrs, span, _ in
        guard let fill = attrs[.backgroundColor] as? UIColor, fill.cgColor.alpha > 0,
          let font = attrs[.font] as? UIFont
        else { return }
        let glyphs = layout.glyphRange(forCharacterRange: span, actualCharacterRange: nil)
        let shown = NSIntersectionRange(glyphs, visible)
        guard shown.length > 0 else { return }
        let above = font.ascender.rounded()
        let y = top + typographyBaseline(font, height) - above
        context.setFillColor(fill.cgColor)
        // A logical span can contain several disjoint visual runs in a bidi line.
        layout.enumerateEnclosingRects(
          forGlyphRange: shown,
          withinSelectedGlyphRange: NSRange(location: NSNotFound, length: 0), in: container
        ) { rect, _ in
          let fragment = rect.intersection(used)
          guard !fragment.isEmpty else { return }
          context.fill(
            CGRect(
              x: box.minX + fragment.minX, y: y, width: fragment.width,
              height: above - font.descender.rounded()))
        }
      }
    }
    ink.removeLayoutManager(layout)
  }
#endif
