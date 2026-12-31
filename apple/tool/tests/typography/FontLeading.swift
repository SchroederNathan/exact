import SwiftUI

private struct BaselineProbe: Layout {
  let width: CGFloat
  let read: (CGFloat, CGFloat, CGFloat) -> Void

  func sizeThatFits(proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) -> CGSize {
    let d = subviews[0].dimensions(in: .init(width: width, height: nil))
    read(d.height, d[VerticalAlignment.firstTextBaseline], d[VerticalAlignment.lastTextBaseline])
    return .zero
  }

  func placeSubviews(
    in bounds: CGRect, proposal: ProposedViewSize, subviews: Subviews, cache: inout ()
  ) {}
}

@MainActor func systemLines(
  _ text: String, _ font: Font, _ width: CGFloat, _ clamp: Int, size: DynamicTypeSize = .large
) -> (height: CGFloat, baselines: [CGFloat]) {
  var measured: (CGFloat, [CGFloat])?
  let probe = BaselineProbe(
    width: width,
    read: { h, first, last in
      let lines =
        clamp == 1 ? [first] : clamp == 2 ? [first, last] : [first, (first + last) / 2, last]
      measured = (h, lines)
    }
  ) {
    Text(text).font(font).lineLimit(clamp == 0 ? nil : clamp)
  }
  #if os(macOS)
    _ = NSHostingView(rootView: probe).fittingSize
  #else
    let view = probe.dynamicTypeSize(size).environment(\.displayScale, 3)
    _ = UIHostingController(rootView: view).sizeThatFits(in: CGSize(width: width, height: 500))
  #endif
  return measured!
}

#if canImport(UIKit)
  @MainActor func checkFontLeading() {
    let words = "HHHH HHHH HHHH"
    let host = SessionView()
    let label = TextBoxLabel()
    let reader = SelectableParagraph(frame: .zero, textContainer: nil)
    let worker = WorkerCoreTextMeasurer()
    let editor = GrowingTextArea(frame: .zero)
    editor.textInputHost = host
    editor.backgroundColor = .clear
    editor.textContainer.lineFragmentPadding = 0
    editor.textContainerInset = .zero
    editor.text = words
    host.snapshot!.words = words
    host.snapshot!.style.line_height_set = 1
    for (category, size): (UInt32, DynamicTypeSize) in [
      (4, .large), (8, .accessibility1), (12, .accessibility5),
    ] {
      for (index, style, reference): (UInt32, UIFont.TextStyle, Font) in [
        (8, .footnote, .footnote), (5, .body, .body), (1, .title1, .title),
      ] {
        let traits = UITraitCollection(preferredContentSizeCategory: textSizeCategory(category)!)
        let font = UIFont.preferredFont(forTextStyle: style, compatibleWith: traits)
        let width = 4 * font.pointSize
        let run = GapRun(text: words, family: 0, size: Float(font.pointSize))
        host.font = .systemFont(ofSize: font.pointSize)
        label.font = host.font
        for loose in [false, true] {
          let key = (index + 1) << 5 | category << 1 | (loose ? 1 : 0)
          let height = Float(bitPattern: 0xa000_0000 | key << 15)
          host.snapshot!.style.line_height = height
          let reference = reference.leading(loose ? .loose : .tight)
          let single = systemLines("HHHH", reference, width, 1, size: size)
          let pixel = 1.0 / 3 + 0.0001
          for workerThread in [false, true] {
            let one = MultilineLineHeightMain.gapMeasure(
              [GapRun(text: "HHHH", family: 0, size: run.size)], ExactSceneMeasureParagraph(),
              height: height, worker: workerThread, width: Float(width), on: worker)
            MultilineLineHeightMain.check(
              abs(CGFloat(one.height) - single.height) <= pixel
                && abs(CGFloat(one.baseline) - single.baselines[0]) <= pixel,
              "single line at \(size) measured \(one), expected \(single)")
          }
          for clamp in [0, 1, 2] {
            let (h, expected) = systemLines(words, reference, width, clamp, size: size)
            let name = "\(style) at \(size), loose \(loose), clamp \(clamp)"
            var p = ExactSceneMeasureParagraph()
            p.clamp = UInt32(clamp)
            host.snapshot!.style.clamp = p.clamp
            let measures = [false, true].map {
              MultilineLineHeightMain.gapMeasure(
                [run], p, height: height, worker: $0, width: Float(width), on: worker)
            }
            let frame = CGRect(x: 0, y: 0, width: width, height: CGFloat(measures[0].height))
            label.frame = frame
            host.applyTypography(label, 1, text: words)
            reader.frame = frame
            applySelectableParagraph(host, 1, reader)
            let plain = baselines(label, scale: 3)
            if clamp == 0 {
              editor.frame = frame
              editor.textInputApplyStyle(
                font: host.font, adjustsFont: false, color: .black, alignment: nil)
              let edges = baselines(editor, scale: 3)
              MultilineLineHeightMain.check(
                edges.count == expected.count
                  && zip(edges, expected).allSatisfy { abs($0 - $1) <= pixel },
                "leading \(name), expected \(expected), editor drew \(edges)")
              p.direction = 4
              host.snapshot!.style.decoration = 4
              label.frame.size.height = width
              host.applyTypography(label, 1, text: words)
              let columns = ColumnLayout(label)!.layout
              let pitch = expected[1] - expected[0]
              for off in [false, true] {
                let m = MultilineLineHeightMain.gapMeasure(
                  [run], p, height: height, worker: off, width: Float(width), on: worker)
                MultilineLineHeightMain.check(
                  abs(columns.pitch - pitch) <= pixel && m.height == Float(columns.extent)
                    && m.baseline == Float(columns.pitch / 2),
                  "leading \(name), vertical worker \(off) measured \(m), drew \(columns.pitch)")
              }
              host.snapshot!.style.decoration = 0
              label.frame = frame
              p.direction = 0
            }
            gapRuns = [
              GapRun(text: "HHHH ", family: 0, size: run.size),
              GapRun(text: "HHHH HHHH", family: 0, size: run.size),
            ]
            host.applyTypography(label, 1, text: words)
            gapRuns = []
            for actual in [plain, baselines(label, scale: 3), baselines(reader, scale: 3)] {
              MultilineLineHeightMain.check(
                actual.count == expected.count
                  && zip(expected, actual).allSatisfy { abs($0 - $1) <= pixel },
                "leading \(name), expected \(expected), drew \(actual)")
            }
            for m in measures {
              MultilineLineHeightMain.check(
                abs(CGFloat(m.baseline) - expected[0]) <= pixel
                  && abs(CGFloat(m.height) - h) <= pixel,
                "leading \(name), expected \(expected) in \(h), measured \(m)")
            }
            p.trim = SceneKernelTextBoxTrim.trimend.rawValue
            p.edge = SceneKernelTextBoxEdge.textalphabetic.rawValue
            let trimmed = MultilineLineHeightMain.gapMeasure(
              [run], p, height: height, width: Float(width))
            host.snapshot!.style.trim = p.trim
            host.snapshot!.style.edge = p.edge
            var box = frame
            box.size.height = floor(CGFloat(trimmed.height) * 64) / 64
            let restored = labelFrame(host, 1, label, box)
            MultilineLineHeightMain.check(
              abs(CGFloat(trimmed.height) - expected.last!) <= pixel
                && abs(restored.height - frame.height) < 0.001,
              "trimmed \(name) restored \(restored.height) from \(trimmed), expected \(frame.height)"
            )
            host.snapshot!.style.trim = 0
          }
          MultilineLineHeightMain.check(
            fixedLine(Optional(CGFloat(height))) == nil, "leading became a fixed line")
        }
      }
    }
  }
#endif
