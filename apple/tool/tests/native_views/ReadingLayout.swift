import ExactAppModules
import UIKit

@main struct ReadingLayout {
  @MainActor static func main() throws {
    var size = CGSize.zero
    var messages: [String] = []
    let instance = Sentence(
      events: ExactNativeEvents(
        emit: { _, value in messages.append(value) }, onIntrinsicSize: { size = $0 }))
    let page = instance.view as! ReadingView
    let text = page.text
    let root = UIViewController()
    let window = UIWindow(frame: UIScreen.main.bounds)
    window.rootViewController = root
    let scroll = UIScrollView(frame: CGRect(x: 0, y: 0, width: 90, height: 60))
    root.view.addSubview(scroll)
    scroll.addSubview(page)
    window.makeKeyAndVisible()
    var runs = [
      ReadingRun(id: "start", base: "明日は", reading: nil, spans: []),
      ReadingRun(
        id: "tokyo", base: "東京", reading: "とうきょう",
        spans: [
          ReadingSpan(id: "capital", start: 1, end: 2)
        ]),
      ReadingRun(id: "end", base: "に行きます。", reading: nil, spans: []),
    ]
    page.frame = scroll.bounds
    var fill = "light-dark(#ffe08a, #6b5200)"
    var styled = false
    func show(_ visible: Bool, blanks: [String]? = nil, placeholder: String? = nil) throws
      -> [CGRect]
    {
      try instance.update(
        .init(
          runs: runs, revealed: visible ? ["tokyo", "today"] : [],
          hiddenSpans: blanks, placeholder: placeholder,
          highlighted: visible ? ["capital"] : [], highlightColor: fill,
          lang: styled ? "ja" : nil, fontFamily: styled ? "Missing Reading Face" : nil,
          fontSize: styled ? "-exact-scaled(21px, -exact-headline)" : nil,
          color: styled ? "-exact-secondary-label" : nil, scale: 0.45,
          singleLine: false))
      page.layoutIfNeeded()
      page.frame.size = size
      page.layoutIfNeeded()
      scroll.contentSize = size
      let manager = text.textLayoutManager!
      var lines: [CGRect] = []
      manager.enumerateTextSegments(in: manager.documentRange, type: .standard, options: []) {
        _, box, _, _ in
        lines.append(box)
        return true
      }
      return lines
    }
    let hidden = try show(false)
    let actions = text.accessibilityCustomActions ?? []
    precondition(actions.map(\.name) == ["京 1"])
    let lookup = actions[0]
    let initial = size
    precondition(initial.width == 90 && initial.height > 72 && text.accessibilityHint == nil)
    let word = NSRange(3..<5)
    text.selectedRange = word
    scroll.contentOffset.y = 12
    for visible in [true, false, true] {
      let lines = try show(visible)
      precondition(lines == hidden && size == initial)
      precondition(text.accessibilityHint == (visible ? "東京 とうきょう" : nil))
      precondition(text.selectedRange == word && scroll.contentOffset.y == 12)
    }
    // Compare the background alone, with no selection or glyphs over the highlight.
    text.isHidden = true
    func background(_ color: String) throws -> Data {
      fill = color
      _ = try show(true)
      return UIGraphicsImageRenderer(size: size).pngData { page.layer.render(in: $0.cgContext) }
    }
    let pair = fill
    for (style, expected) in [(UIUserInterfaceStyle.light, "#ffe08a"), (.dark, "#6b5200")] {
      page.overrideUserInterfaceStyle = style
      let actual = try background(pair)
      let solid = try background(expected)
      let clear = try background("#0000")
      precondition(actual == solid && actual != clear)
    }
    text.isHidden = false
    styled = true
    _ = try show(true)
    func checkFont() {
      let font = text.textStorage.attribute(.font, at: 3, effectiveRange: nil) as! UIFont
      let expected = UIFontMetrics(forTextStyle: .headline).scaledFont(
        for: .systemFont(ofSize: 21), compatibleWith: page.traitCollection)
      precondition(font == expected && text.selectedRange == word)
    }
    checkFont()
    text.selectAll(nil)
    precondition(text.text(in: text.selectedTextRange!) == "明日は東京に行きます。")
    precondition(messages.isEmpty)
    precondition(lookup.actionHandler?(lookup) == true)
    precondition(messages.count == 1 && messages[0].contains("capital"))
    text.selectedRange = word
    let font = page.bodyFont.pointSize
    root.traitOverrides.preferredContentSizeCategory = .accessibilityLarge
    root.view.updateTraitsIfNeeded()
    page.updateTraitsIfNeeded()
    page.layoutIfNeeded()
    checkFont()
    let larger = try show(true)
    precondition(
      page.bodyFont.pointSize > font && larger.count > hidden.count && size.height > initial.height)
    runs[1] = ReadingRun(id: "today", base: "今日", reading: "きょう", spans: [])
    _ = try show(false)
    precondition(text.selectedRange.length == 0)
    precondition(lookup.actionHandler?(lookup) == false && messages.count == 1)
    precondition(text.accessibilityCustomActions?.isEmpty != false)
    runs = [("東京", "とうきょう"), ("駅から", nil), ("新宿", "しんじゅく"), ("駅まで", nil)]
      .map { ReadingRun(id: $0.0, base: $0.0, reading: $0.1, spans: []) }
    try instance.update(
      .init(
        runs: runs, revealed: ["東京", "新宿"], hiddenSpans: nil, placeholder: nil, highlighted: nil,
        highlightColor: nil,
        lang: "ja", fontFamily: "Hiragino Sans", fontSize: "-exact-scaled(21px, -exact-headline)",
        color: "-exact-secondary-label", scale: 0.5,
        singleLine: true))
    precondition(text.accessibilityCustomActions?.isEmpty != false)
    let largeFont = text.textStorage.attribute(.font, at: 0, effectiveRange: nil) as! UIFont
    precondition(largeFont.familyName == "Hiragino Sans")
    page.frame.size.width = largeFont.pointSize * 6.5
    page.layoutIfNeeded()
    let narrow = size
    precondition(text.text.hasPrefix("東京") && text.text.hasSuffix("…") && !text.text.contains("新"))
    precondition(
      !text.isSelectable && page.accessibilityElementsHidden
        && page.hitTest(.zero, with: nil) == nil)
    precondition(text.accessibilityHint == nil)
    root.traitOverrides.preferredContentSizeCategory = .large
    root.view.updateTraitsIfNeeded()
    page.updateTraitsIfNeeded()
    page.layoutIfNeeded()
    precondition(text.text == "東京駅から新宿駅まで" && size.height < narrow.height)
    root.traitOverrides.preferredContentSizeCategory = .accessibilityLarge
    root.view.updateTraitsIfNeeded()
    page.updateTraitsIfNeeded()
    page.layoutIfNeeded()
    precondition(text.text.hasSuffix("…"))
    page.frame.size.width = 1
    page.layoutIfNeeded()
    precondition(size.height == narrow.height && !text.text.contains("…"))
    page.frame.size.width = narrow.width * 3
    page.layoutIfNeeded()
    precondition(text.text == "東京駅から新宿駅まで" && size.height == narrow.height)
    try instance.update(
      .init(
        runs: runs, revealed: [], hiddenSpans: nil, placeholder: nil, highlighted: nil,
        highlightColor: nil, lang: "ja",
        fontFamily: nil, fontSize: "21px", color: nil, scale: 0.5, singleLine: true))
    page.layoutIfNeeded()
    let marker = NSAttributedString.Key("fixed")
    text.textStorage.addAttribute(marker, value: true, range: NSRange(0..<1))
    root.traitOverrides.preferredContentSizeCategory = .large
    root.view.updateTraitsIfNeeded()
    page.updateTraitsIfNeeded()
    page.layoutIfNeeded()
    precondition(text.textStorage.attribute(marker, at: 0, effectiveRange: nil) != nil)
    messages.removeAll()
    page.frame = scroll.bounds
    styled = false
    runs = [
      ReadingRun(
        id: "today", base: "今日", reading: "きょう",
        spans: [
          ReadingSpan(id: "first", start: 0, end: 1),
          ReadingSpan(id: "second", start: 1, end: 2),
        ]),
      ReadingRun(
        id: "read", base: "読む", reading: nil,
        spans: [
          ReadingSpan(id: "verb", start: 0, end: 1)
        ]),
    ]
    func places() -> [CGRect] {
      let manager = text.textLayoutManager!
      return (0..<4).map { offset in
        let a = manager.location(manager.documentRange.location, offsetBy: offset)!
        let b = manager.location(a, offsetBy: 1)!
        var rect = CGRect.zero
        manager.enumerateTextSegments(
          in: NSTextRange(location: a, end: b)!, type: .standard, options: []
        ) {
          _, box, _, _ in
          rect = box.offsetBy(dx: page.origin.x, dy: page.origin.y)
          return false
        }
        return rect
      }
    }
    _ = try show(true)
    let full = places()
    // Compare the pixels covered. TextKit can composite a ruby edge more than once.
    func ink(_ rect: CGRect) -> [Bool] {
      let width = Int(rect.width * 3)
      let height = Int(rect.height * 3)
      let image = CGContext(
        data: nil, width: width, height: height, bitsPerComponent: 8,
        bytesPerRow: width * 4, space: CGColorSpaceCreateDeviceRGB(),
        bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue)!
      image.translateBy(x: 0, y: CGFloat(height))
      image.scaleBy(x: 3, y: -3)
      image.translateBy(x: -rect.minX, y: -rect.minY)
      text.layer.render(in: image)
      let pixels = image.data!.assumingMemoryBound(to: UInt8.self)
      return (0..<(width * height)).map { pixels[$0 * 4 + 3] != 0 }
    }
    let ruby = CGRect(x: 0, y: 0, width: size.width, height: page.origin.y)
    let reading = ink(ruby)
    precondition(reading.contains(true))
    let first = ink(full[0])
    _ = try show(true, blanks: ["first", "second", "verb"], placeholder: "空欄")
    precondition(places() == full && text.accessibilityHint == "空欄空欄 きょう")
    precondition(text.accessibilityValue == "空欄空欄空欄む")
    precondition(ink(ruby) == reading && ink(full[0]) != first)
    let second = ink(full[1])
    let blank = text.accessibilityCustomActions!.first!
    precondition(blank.name == "空欄 1" && blank.actionHandler?(blank) == true)
    precondition(messages.count == 1 && messages[0].contains("first"))
    messages.removeAll()
    let hit = CGPoint(x: full[0].midX, y: full[0].midY)
    precondition(instance.span(at: hit) == "first")
    _ = try show(true, blanks: ["second", "verb"], placeholder: "空欄")
    precondition(places() == full && text.accessibilityValue == "今空欄空欄む")
    precondition(ink(ruby) == reading, "ruby")
    precondition(ink(full[0]) == first, "first")
    precondition(ink(full[1]) == second, "second")
    text.selectAll(nil)
    text.copy(nil)
    _ = try show(true, blanks: ["verb", "second"], placeholder: "空欄")
    precondition(text.selectedRange == NSRange(0..<4))
    runs[0] = ReadingRun(
      id: "today", base: "今日", reading: "きょう",
      spans: [ReadingSpan(id: "word", start: 0, end: 2)])
    for placeholder in [nil, ""] {
      _ = try show(true, blanks: ["word"], placeholder: placeholder)
      precondition(text.accessibilityValue == "□読む" && text.accessibilityHint == "□ きょう")
      precondition(text.accessibilityCustomActions?.first?.name == "□ 1")
    }
    print("passed")
  }
}
