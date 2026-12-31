import UIKit

@inline(__always) private func resizeEditorLines<T>(
  _: @autoclosure () -> T, available: @autoclosure () -> CGFloat
) {}
@inline(__always) private func needsDismissalPan(_: some UITextView) -> Bool { false }

class GrowingTextArea: SceneTextArea {
  #if TYPOGRAPHY
    private struct Line: Equatable {
      let font: UIFont
      let height: CGFloat?
      let spacing: CGFloat
      let alignment: NSTextAlignment
    }
    private var line: Line?

    override func textInputApplyStyle(
      font: UIFont, adjustsFont: Bool, color: UIColor, alignment: NSTextAlignment?
    ) {
      super.textInputApplyStyle(
        font: font, adjustsFont: adjustsFont, color: color, alignment: alignment)
      guard markedTextRange == nil else { return }
      let id = UInt32(clamping: tag)
      let scene = textInputHost?.snapshot
      let hints: ExactSceneFieldHints? = scene?.row(id, .fieldhints)
      let row: ExactSceneTextStyle? = scene?.row(id, .textstyle)
      let next = row.flatMap { r -> Line? in
        let authored = hints?.content_sizing == 1 ? CGFloat(r.line_height) : nil
        let height = r.line_height_set == 0 ? normalLineHeight(font) : authored
        guard height != nil || r.spacing != 0 else { return nil }
        return Line(
          font: font, height: height, spacing: CGFloat(r.spacing), alignment: textAlignment)
      }
      let normal = row.map { style in
        let height: CGFloat? = CGFloat(style.line_height)
        return style.line_height_set == 0
          || (hints?.content_sizing == 1 && lineRoom(height) > 0 && fixedLine(height) == nil)
      }
      editorFallback(
        textLayoutManager,
        (hints?.markdown ?? 0) == 0 && normal == true && normalLineHeight(font) != nil)
      resizeLinesToViewport(hints)
      if line != next {
        // TextKit places the caret and glyphs together when the first line moves by an inset.
        let leading = fontLine(next?.height, font)
        if leading != nil || fontLine(line?.height, font) != nil {
          contentInset.top = leading.map { max(0, $0.height - $0.pitch) } ?? 0
        }
        line = next
        applyEditorLineMetrics(self, font, next?.height, next?.spacing ?? 0)
        let value = placeholderLabel.text ?? ""
        if next == nil { placeholderLabel.attributedText = nil }
        textInputSetPlaceholder(value, colour: placeholderLabel.textColor)
      }
    }

    override var text: String! {
      didSet {
        if let line, let font, markedTextRange == nil {
          applyEditorLineMetrics(self, font, line.height, line.spacing)
        }
      }
    }

    override func textInputSetPlaceholder(_ value: String, colour: UIColor?) {
      super.textInputSetPlaceholder(value, colour: colour)
      guard let line else { return }
      var attributes = editorLineAttributes(line.font, line.height, line.alignment, line.spacing)
      if fontLine(line.height, line.font) != nil { attributes.removeValue(forKey: .baselineOffset) }
      placeholderLabel.attributedText = NSAttributedString(string: value, attributes: attributes)
    }
  #endif

  private var laidOutHeight: CGFloat?
  private struct Viewport: Equatable {
    let height: CGFloat
    let inset: UIEdgeInsets
    func contains(_ caret: CGRect, at y: CGFloat) -> Bool {
      caret.minY >= y + inset.top && caret.maxY <= y + height - inset.bottom
    }
  }
  private var viewport: Viewport?
  private enum Pending {
    case reveal
    case preserve(CGFloat)
  }
  private var pending: Pending?

  override var textInputText: String {
    get { super.textInputText }
    set {
      // The app restores the selection after the write. Read its new caret at layout.
      if isFirstResponder, pending == nil, let end = selectedTextRange?.end {
        let caret = caretRect(for: end)
        let visible = Viewport(height: bounds.height, inset: adjustedContentInset)
        pending =
          visible.contains(caret, at: contentOffset.y) ? .reveal : .preserve(contentOffset.y)
      }
      super.textInputText = newValue
      if pending != nil { setNeedsLayout() }
    }
  }

  override func textDidChange() {
    super.textDidChange()
    if isFirstResponder {
      pending = .reveal
      setNeedsLayout()
    }
  }

  override func adjustedContentInsetDidChange() {
    super.adjustedContentInsetDidChange()
    setNeedsLayout()
  }

  override func textInputResetRecycled() {
    super.textInputResetRecycled()
    laidOutHeight = nil
    viewport = nil
    pending = nil
  }

  private var textHeight: CGFloat {
    sizeThatFits(CGSize(width: bounds.width, height: .greatestFiniteMagnitude)).height
  }

  fileprivate var changesLines: Bool {
    guard let laidOutHeight, window != nil, markedTextRange == nil else { return false }
    let pixel = 1 / max(1, traitCollection.displayScale)
    let height = textHeight
    // Once the editor overflows, only a return below its box can shrink it.
    if laidOutHeight > bounds.height + pixel { return height < bounds.height - pixel }
    return abs(height - laidOutHeight) > pixel
  }

  private func resizeLinesToViewport(_ hints: ExactSceneFieldHints?) {
    resizeEditorLines(
      textLayoutManager,
      available: hints?.content_sizing == 1
        ? .infinity
        : bounds.height - textContainerInset.top - textContainerInset.bottom
          - adjustedContentInset.top - adjustedContentInset.bottom)
  }

  override func sizeThatFits(_ size: CGSize) -> CGSize {
    // The first measurement can follow a frame change before layout runs.
    resizeLinesToViewport(textInputHost?.snapshot?.row(UInt32(clamping: tag), .fieldhints))
    return super.sizeThatFits(size)
  }

  override func layoutSubviews() {
    super.layoutSubviews()
    let hints: ExactSceneFieldHints? = textInputHost?.snapshot?.row(
      UInt32(clamping: tag), .fieldhints)
    resizeLinesToViewport(hints)
    // A non-scrolling UITextView can retain its old contentSize after an assignment.
    laidOutHeight = hints?.content_sizing == 1 ? textHeight : nil
    guard let height = laidOutHeight else {
      viewport = nil
      pending = nil
      if !isScrollEnabled { isScrollEnabled = true }
      return
    }
    let pixel = 1 / max(1, traitCollection.displayScale)
    let room = bounds.height - adjustedContentInset.top - adjustedContentInset.bottom
    let scroll = height - room > pixel || needsDismissalPan(self)
    let toggled = isScrollEnabled != scroll
    if toggled { isScrollEnabled = scroll }

    // Enabling scrolling can change UIKit's automatic insets on the following pass.
    let next = Viewport(height: bounds.height, inset: adjustedContentInset)
    let previous = viewport
    let changed = viewport != next || toggled
    viewport = next
    let request = pending
    if changed && request != nil {
      setNeedsLayout()
    } else {
      pending = nil
    }
    let top = next.inset.top
    let bottom = next.height - next.inset.bottom
    if !scroll {
      let origin = CGPoint(x: 0, y: -top)
      if contentOffset != origin { contentOffset = origin }
      return
    }
    // UIKit can try to reveal a new line before scrolling is enabled.
    // Leave a reader's position alone between edits.
    guard changed || request != nil else { return }
    var y = contentOffset.y
    if case .preserve(let offset) = request {
      y = offset
    } else if isFirstResponder, let end = selectedTextRange?.end {
      let caret = caretRect(for: end)
      let wasVisible = previous?.contains(caret, at: y) == true
      if (request != nil || wasVisible) && caret.minY.isFinite && caret.maxY.isFinite {
        var pad = textContainerInset
        if caret.height + pad.top + pad.bottom > bottom - top { pad = .zero }
        y = min(max(y, caret.maxY + pad.bottom - bottom), caret.minY - pad.top - top)
      }
    }
    y = max(-top, min(y, max(height, contentSize.height) - bottom))
    if contentOffset.y != y { contentOffset.y = y }
  }
}

extension SessionView {
  func runFieldEdit(_ id: UInt32) {
    // UIKit can commit the new line before a queued turn resizes its box.
    guard postedRuns == 0, acknowledgement == nil, !publication.unapplied, !applyingRevision,
      composingFields[id] == nil, let area = views[id] as? GrowingTextArea, area.changesLines
    else { return runPosted(shown: true) }
    guard UIView.areAnimationsEnabled, !UIAccessibility.isReduceMotionEnabled else {
      return runPosted(shown: true, immediately: true)
    }
    UIViewPropertyAnimator(
      duration: 0.25, controlPoint1: CGPoint(x: 0.2, y: 0.9), controlPoint2: CGPoint(x: 0.3, y: 1)
    ) {
      self.joining(true) { self.runPosted(shown: true, immediately: true) }
    }.startAnimation()
  }
}
