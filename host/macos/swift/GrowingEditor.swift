@inline(__always) private func resizeEditorLines<T>(_: @autoclosure () -> T) {}
@inline(__always) private func editorFallback<T>(_: T, _: @autoclosure () -> Bool) {}

class MacGrowingArea: MacGrowingBase {
  override var growsWithText: Bool { growingHeight != nil }

  // Two scene heights can snap to the same clip. Recheck the document even
  // if AppKit leaves both the clip and the proposed document size alone.
  var growingHeight: CGFloat? {
    didSet {
      if (oldValue == nil) != (growingHeight == nil) {
        enclosingScrollView?.scrollerStyle = NSScroller.preferredScrollerStyle
      }
      if growingHeight != oldValue { refit() }
    }
  }

  override var minSize: NSSize {
    didSet { refit() }
  }

  private func refit() {
    let size = fitted(frame.size)
    if size != frame.size { super.setFrameSize(size) }
  }

  override func setFrameSize(_ size: NSSize) {
    super.setFrameSize(fitted(size))
    resizeEditorLines(textLayoutManager)
  }

  private func fitted(_ size: NSSize) -> NSSize {
    let visible = minSize.height
    guard let growingHeight, visible > 0, size.height >= visible,
      let clip = enclosingScrollView?.contentView
    else { return size }
    // Snapping both edges can cost a backing pixel. TextKit rounds the document up.
    let pixel = clip.convertFromBacking(NSSize(width: 1, height: 1)).height
    guard size.height < visible + pixel + 1,
      let used = textLayoutManager?.usageBoundsForTextContainer.height, used > 0
    else { return size }
    // Match the engine's 1/64-point grid before comparing against an authored cap.
    let content = CGFloat((Float(used) * 64).rounded()) / 64 + 2 * textContainerInset.height
    guard content <= visible + pixel else { return size }
    let insets = clip.contentInsets
    let limit = growingHeight - insets.top - insets.bottom
    let height = content <= max(visible, limit) ? visible : max(size.height, ceil(content))
    return NSSize(width: size.width, height: height)
  }

  // Layout owns the frame. TextKit owns the document and scrolls inside the frame.
  func applyGrowingEditor(_ style: ExactSceneTextStyle?, grows: Bool = true, size: CGFloat = 0) {
    guard !hasMarkedText() else { return }
    defer { selectionWatch.refresh() }
    let authored = style.flatMap { $0.line_height_set == 0 ? nil : CGFloat($0.line_height) }
    // The fonts of formatted text can have lines of different heights.
    let own = formatting == nil ? (authoredStyle?.font).flatMap { normalLine($0) } : nil
    let leading = authoredStyle.flatMap { macLeading(authored, $0.font) }
    let fixed = leading?.line ?? fixedLine(authored)
    let fallback = formatting == nil && fixed == nil
    let line = fallback ? own : nil
    // Keep ordinary lines at the same height when an edit adds a non-ASCII character.
    let height: CGFloat
    if fallback, line == nil, let font = authoredStyle?.font {
      height = naturalEditorHeight(font as CTFont)
    } else {
      height = fixed ?? line?.height ?? 0
    }
    editorFallback(textLayoutManager, fallback)
    resizeEditorLines(textLayoutManager)
    let leadingEnabled = !fallback && !(own != nil && height > 0)
    if textLayoutManager?.usesFontLeading != leadingEnabled {
      textLayoutManager?.usesFontLeading = leadingEnabled
    }
    let paragraph = NSMutableParagraphStyle()
    paragraph.lineSpacing = leading?.spacing ?? lineRoom(authored)
    paragraph.minimumLineHeight = height
    // A Markdown heading can be taller than a body line.
    if formatting == nil { paragraph.maximumLineHeight = height }
    paragraph.alignment = alignment
    let styled = formatting == nil || grows || authored != nil
    if styled, defaultParagraphStyle != paragraph {
      defaultParagraphStyle = paragraph
      formatting?.refresh()
    }
    // A zero kern disables the font's own kerning, which layout counts.
    let kern = style.flatMap { $0.spacing == 0 ? nil : CGFloat($0.spacing) as NSNumber }
    let attributes: [(NSAttributedString.Key, NSObject?)] =
      (styled ? [(.paragraphStyle, paragraph)] : [])
      + [(.kern, kern), (.baselineOffset, line.map { $0.offset as NSNumber })]
    func apply(
      _ key: NSAttributedString.Key, _ value: NSObject?, to text: NSMutableAttributedString
    ) {
      guard text.length > 0,
        text.attribute(key, at: 0, effectiveRange: nil) as? NSObject != value
      else { return }
      let whole = NSRange(location: 0, length: text.length)
      if let value {
        text.addAttribute(key, value: value, range: whole)
      } else {
        text.removeAttribute(key, range: whole)
      }
    }
    for (key, value) in attributes {
      // Markdown copies the line metrics into each paragraph's own indentation.
      if let storage = textStorage, key != .paragraphStyle || formatting == nil {
        apply(key, value, to: storage)
      }
      if typingAttributes[key] as? NSObject != value { typingAttributes[key] = value }
    }
    if let prompt = placeholderField, prompt.superview != nil, prompt.layer?.opacity == 1 {
      let label = NSMutableAttributedString(attributedString: prompt.attributedStringValue)
      if size > 0 && size != authoredStyle?.font.pointSize {
        // A fixed editor line can clip a larger hint or lower a smaller one.
        let hint = NSMutableParagraphStyle()
        hint.alignment = alignment
        apply(.paragraphStyle, hint, to: label)
        apply(.baselineOffset, nil, to: label)
        apply(.kern, kern, to: label)
      } else {
        for (key, value) in attributes { apply(key, value, to: label) }
      }
      if prompt.attributedStringValue != label { prompt.attributedStringValue = label }
    }
  }
}
