import UIKit

@MainActor func paragraphType(_ host: SessionView, _: UInt32, _ base: UIView.Type) -> UIView.Type {
  base == GlyphTextView.self ? MeasuredParagraph.self : SelectableParagraph.self
}

#if UNIFORM
  /// Text that the renderer draws. The view shows only the selection. Its text keeps its colours, which
  /// a copy takes along.
  private final class DrawnFragment: NSTextLayoutFragment {
    override func draw(at _: CGPoint, in _: CGContext) {}
  }
#endif

private final class MeasuredParagraph: SelectableParagraph, NSTextLayoutManagerDelegate {
  private var starts = Set<Int>() {
    didSet {
      guard starts != oldValue, let manager = textLayoutManager else { return }
      #if !UNIFORM
        manager.delegate = starts.isEmpty ? nil : self
      #endif
      manager.invalidateLayout(for: manager.documentRange)
    }
  }

  #if UNIFORM
    override init(frame: CGRect, textContainer: NSTextContainer?) {
      super.init(frame: frame, textContainer: textContainer)
      textLayoutManager?.delegate = self
    }

    required init?(coder: NSCoder) { nil }

    func textLayoutManager(
      _: NSTextLayoutManager, textLayoutFragmentFor _: NSTextLocation, in element: NSTextElement
    ) -> NSTextLayoutFragment { DrawnFragment(textElement: element, range: element.elementRange) }
  #endif

  override func resetForReuse() {
    starts = []
    super.resetForReuse()
  }

  override func formatted(
    _ source: NSAttributedString, _ host: SessionView, _ id: UInt32, _ white: UInt32
  )
    -> NSAttributedString
  {
    var breaks = Set<Int>()
    defer { starts = breaks }
    guard source.length > 0, host.session != nil, let snapshot = host.snapshot else {
      return super.formatted(source, host, id, white)
    }
    let wire = stringBytes {
      exact_snapshot_side_text(snapshot.raw, SceneTable.glyphlines.rawValue, UInt64(id), $0)
    }
    let document = ExglWire.decodeWire(wire)
    #if UNIFORM
      let pages = UniformPages.of(host)
      let font = { pages?.font($0, $1) }
    #else
      let session = host.session
      let font = { exact_session_font_ref(session, $0, $1) }
    #endif
    guard let content = document?.measured(source, font: font) else {
      return super.formatted(source, host, id, white)
    }
    host.ensureTier2EnvironmentObserver()
    let result = super.formatted(content, host, id, white)
    let formatted =
      result as? NSMutableAttributedString ?? NSMutableAttributedString(attributedString: result)
    breaks = takeLineStarts(formatted)
    return formatted
  }

  func textLayoutManager(
    _ manager: NSTextLayoutManager, shouldBreakLineBefore location: NSTextLocation,
    hyphenating: Bool
  ) -> Bool { manager.starts(starts, at: location) }
}
