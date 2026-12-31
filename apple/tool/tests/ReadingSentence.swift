import AppKit
import ExactAppModules

@main struct ReadingSentence {
  @MainActor static func main() throws {
    _ = NSApplication.shared
    var sizes: [CGSize] = []
    var messages: [String] = []
    let events = ExactNativeEvents(
      emit: { _, value in messages.append(value) }, onIntrinsicSize: { sizes.append($0) })
    let module = ReadingTextModule(context: ExactModuleContext())
    let runs = [
      ReadingRun(id: "tomorrow", base: "明日", reading: "あした", spans: []),
      ReadingRun(id: "topic", base: "は", reading: nil, spans: []),
      ReadingRun(
        id: "tokyo", base: "東京", reading: "とうきょう",
        spans: [
          ReadingSpan(id: "east", start: 0, end: 1),
          ReadingSpan(id: "capital", start: 1, end: 2),
        ]),
      ReadingRun(id: "rest", base: "に行きます。", reading: nil, spans: []),
    ]
    var props = [
      "runs": String(decoding: try JSONEncoder().encode(runs), as: UTF8.self),
      "revealed": "[]", "scale": "0.45", "singleLine": "false",
    ]
    let instance = try ReadingTextModule.views["reading-text"]!.create(
      module: module, props: props, events: events)
    let page = instance.view as! ReadingView
    let text = page.text
    let window = NSWindow(
      contentRect: CGRect(x: 0, y: 0, width: 320, height: 320),
      styleMask: [.titled], backing: .buffered, defer: false)
    window.contentView!.addSubview(page)
    defer { window.orderOut(nil) }
    func fit(_ width: CGFloat) {
      page.frame.size = CGSize(width: width, height: 1)
      page.layoutSubtreeIfNeeded()
      precondition(sizes.last!.width == width && sizes.last!.height > 1)
      page.frame.size = sizes.last!
      page.layoutSubtreeIfNeeded()
    }
    fit(320)
    let wide = sizes.last!
    fit(75)
    precondition(sizes.last!.height > wide.height)
    let manager = text.textLayoutManager!
    func lines() -> [CGRect] {
      var boxes: [CGRect] = []
      manager.enumerateTextSegments(in: manager.documentRange, type: .standard, options: []) {
        _, box, _, _ in
        boxes.append(box)
        return true
      }
      return boxes
    }
    let hidden = lines()
    precondition(hidden.count > 1 && text.accessibilityHelp() == nil)
    precondition(instance.keyView === text)
    text.setSelectedRange(NSRange(location: 3, length: 0))
    text.moveRightAndModifySelection(nil)
    text.moveRightAndModifySelection(nil)
    let tokyo = NSRange(location: 3, length: 2)
    precondition(text.selectedRange() == tokyo)
    props["revealed"] = #"["tokyo"]"#
    props["highlighted"] = #"["capital"]"#
    props["highlightColor"] = "light-dark(#ffe08a, #6b5200)"
    try instance.setProps(props)
    page.layoutSubtreeIfNeeded()
    precondition(text.accessibilityHelp() == "東京 とうきょう")
    precondition(lines() == hidden && text.selectedRange() == tokyo)
    let store = text.textStorage!
    props["lang"] = "ja"
    props["fontFamily"] = "Hiragino Sans"
    props["fontSize"] = "-exact-scaled(21px, -exact-headline)"
    props["color"] = "-exact-secondary-label"
    try instance.setProps(props)
    page.layoutSubtreeIfNeeded()
    func face() -> NSFont { store.attribute(.font, at: 3, effectiveRange: nil) as! NSFont }
    precondition(face().pointSize == 21 && face().familyName == "Hiragino Sans")
    precondition(
      store.attribute(.foregroundColor, at: 3, effectiveRange: nil) as? NSColor
        == .secondaryLabelColor)
    let language = NSAttributedString.Key(kCTLanguageAttributeName as String)
    precondition(store.attribute(language, at: 3, effectiveRange: nil) as? String == "ja")
    precondition(text.selectedRange() == tokyo && sizes.last!.height > wide.height)
    props["fontFamily"] = "Missing Reading Face"
    try instance.setProps(props)
    precondition(face() == NSFont.systemFont(ofSize: 21))
    for key in ["lang", "fontFamily", "fontSize", "color"] { props[key] = nil }
    let table = URL(fileURLWithPath: #filePath).deletingLastPathComponent()
      .appendingPathComponent(
        "../../../modules/schema/src/local/install/reading-text/ReadingStyles.json")
    let cases = try JSONDecoder().decode([[String]].self, from: Data(contentsOf: table))
    var failures: [String] = []
    for row in cases {
      let key = row[0]
      let value = row[1]
      let expected = row[2]
      var sample = props
      sample[key] = value
      do {
        try instance.setProps(sample)
      } catch {
        let field = ["fontSize": "font-size", "fontFamily": "font-family"][key] ?? key
        if !expected.isEmpty || !String(describing: error).contains(field) {
          failures.append("\(value) threw \(error)")
        }
        continue
      }
      let ink = store.attribute(.foregroundColor, at: 3, effectiveRange: nil) as! NSColor
      func rgba(_ appearance: NSAppearance.Name) -> String {
        var result = ""
        NSAppearance(named: appearance)!.performAsCurrentDrawingAppearance {
          let c = ink.usingColorSpace(.sRGB)!
          result = [c.redComponent, c.greenComponent, c.blueComponent, c.alphaComponent]
            .map { String(format: "%02x", Int(($0 * 255).rounded())) }.joined()
        }
        return result
      }
      let matches: Bool
      switch key {
      case "fontSize": matches = Double(expected) == face().pointSize
      case "fontFamily": matches = face().familyName == expected
      default:
        switch expected {
        case "label": matches = ink == .labelColor
        case "secondary": matches = ink == .secondaryLabelColor
        default:
          let pair = expected.components(separatedBy: ",")
          matches = rgba(.aqua) == pair.first && rgba(.darkAqua) == pair.last
        }
      }
      if expected.isEmpty || !matches { failures.append(value) }
    }
    precondition(failures.isEmpty, "\(failures)")
    try instance.setProps(props)
    fit(75)
    precondition(face() == page.bodyFont && text.selectedRange() == tokyo)
    var range = NSRange()
    let ruby =
      store.attribute(
        NSAttributedString.Key(kCTRubyAnnotationAttributeName as String),
        at: 4, effectiveRange: &range) as! CTRubyAnnotation
    precondition(range == tokyo && CTRubyAnnotationGetSizeFactor(ruby) == 0.45)
    func box(at offset: Int) -> CGRect {
      let a = manager.location(manager.documentRange.location, offsetBy: offset)!
      let b = manager.location(a, offsetBy: 1)!
      var rect = CGRect.zero
      manager.enumerateTextSegments(
        in: NSTextRange(location: a, end: b)!, type: .standard, options: []
      ) { _, box, _, _ in
        rect = box.offsetBy(dx: page.origin.x, dy: page.origin.y)
        return false
      }
      return rect
    }
    let capital = box(at: 4)
    // Paint just the background so the selection cannot cover a missing highlight.
    func paint(_ appearance: NSAppearance.Name) -> NSBitmapImageRep {
      let bitmap = CGContext(
        data: nil, width: Int(page.bounds.width), height: Int(page.bounds.height),
        bitsPerComponent: 8, bytesPerRow: 0, space: CGColorSpaceCreateDeviceRGB(),
        bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue)!
      bitmap.translateBy(x: 0, y: page.bounds.height)
      bitmap.scaleBy(x: 1, y: -1)
      page.appearance = NSAppearance(named: appearance)
      page.effectiveAppearance.performAsCurrentDrawingAppearance {
        (instance as! Sentence).draw(bitmap, accent: .clear)
      }
      return NSBitmapImageRep(cgImage: bitmap.makeImage()!)
    }
    let pixels = paint(.aqua)
    let x = Int(capital.midX)
    let y = Int(capital.midY)
    let light = pixels.colorAt(x: x, y: y)!
    let dark = paint(.darkAqua).colorAt(x: x, y: y)!
    precondition(light.alphaComponent == 1 && light.redComponent > 0.9)
    precondition(dark.alphaComponent == 1 && dark.redComponent < 0.55)
    precondition(pixels.colorAt(x: Int(capital.minX) - 2, y: y)!.alphaComponent == 0)
    precondition(pixels.colorAt(x: x, y: Int(capital.minY) - 1)!.alphaComponent == 0)

    var point = text.convert(CGPoint(x: capital.midX, y: capital.midY), to: nil)
    let number = window.windowNumber
    func event(_ type: NSEvent.EventType, clicks: Int = 1, dx: CGFloat = 0) -> NSEvent {
      NSEvent.mouseEvent(
        with: type, location: CGPoint(x: point.x + dx, y: point.y), modifierFlags: [],
        timestamp: ProcessInfo.processInfo.systemUptime, windowNumber: number, context: nil,
        eventNumber: 1, clickCount: clicks, pressure: 1)!
    }
    func click(_ count: Int = 1, drag: Bool = false) {
      NSApp.postEvent(event(.leftMouseUp, clicks: count), atStart: true)
      if drag {
        NSApp.postEvent(event(.leftMouseDragged), atStart: true)
        NSApp.postEvent(event(.leftMouseDragged, dx: -20), atStart: true)
      }
      text.mouseDown(with: event(.leftMouseDown, clicks: count))
    }
    click()
    precondition(text.selectedRange().length == 0 && messages.isEmpty)
    click()
    click(2)
    precondition(text.selectedRange() == tokyo && messages.isEmpty)
    text.setSelectedRange(NSRange(0..<0))
    click(drag: true)
    precondition(messages.isEmpty)
    click()
    precondition(messages.isEmpty)
    func awaitClick() {
      let deadline = Date().addingTimeInterval(NSEvent.doubleClickInterval + 1)
      while messages.isEmpty && Date() < deadline {
        RunLoop.main.run(mode: .default, before: deadline)
      }
    }
    awaitClick()
    precondition(messages.count == 1 && messages[0].contains("capital"))
    let sentence = "明日は東京に行きます。"
    precondition(text.accessibilityValue() == sentence)
    text.selectAll(nil)
    let board = NSPasteboard.withUniqueName()
    defer { board.releaseGlobally() }
    precondition(text.writeSelection(to: board, types: text.writablePasteboardTypes))
    precondition(board.string(forType: .string) == sentence)
    for (key, value) in [
      ("scale", "0"), ("highlightColor", "inherit"),
      ("runs", #"[{"id":"a","base":"か\u3099","spans":[{"id":"cut","start":0,"end":1}]}]"#),
    ] {
      var invalid = props
      invalid[key] = value
      do {
        try instance.setProps(invalid)
        preconditionFailure("accepted \(key)")
      } catch {
        precondition(String(describing: error).contains(key == "runs" ? "cut" : key))
      }
    }
    precondition(text.string == sentence)
    let paragraph = props
    let route = [
      ("東京", "とうきょう"), ("駅から", nil), ("新宿", "しんじゅく"), ("駅まで", nil),
    ].map { ReadingRun(id: $0.0, base: $0.0, reading: $0.1, spans: []) }
    props["runs"] = String(decoding: try JSONEncoder().encode(route), as: UTF8.self)
    props["revealed"] = #"["東京","新宿"]"#
    props["singleLine"] = "true"
    try instance.setProps(props)
    fit(320)
    let height = page.bounds.height
    fit(90)
    precondition(page.bounds.height == height && Set(lines().map { $0.midY }).count == 1)
    precondition(text.string.hasPrefix("東京") && text.string.hasSuffix("…"))
    precondition(!text.string.contains("新") && !text.isSelectable && instance.keyView == nil)
    precondition(page.hitTest(CGPoint(x: 10, y: 10)) == nil)
    fit(320)
    precondition(text.string == "東京駅から新宿駅まで")
    precondition(text.accessibilityHelp() == nil)
    fit(1)
    precondition(page.bounds.height == height && !text.string.contains("…"))
    fit(20)
    let spacing =
      (store.attribute(.paragraphStyle, at: 0, effectiveRange: nil) as? NSParagraphStyle)?
      .lineSpacing
    precondition(text.string == "…" && spacing == page.origin.y)
    let repeated = [
      ("今日", "きょう"), ("京", "きょう"), ("まで", nil), ("\r\n", nil), ("東京", "とうきょう"),
    ].map { ReadingRun(id: $0.0, base: $0.0, reading: $0.1, spans: []) }
    props["runs"] = String(decoding: try JSONEncoder().encode(repeated), as: UTF8.self)
    props["revealed"] = #"["今日","京","東京"]"#
    try instance.setProps(props)
    fit(320)
    precondition(text.string == "今日京まで  東京")
    let key = NSAttributedString.Key(kCTRubyAnnotationAttributeName as String)
    precondition(
      store.attribute(key, at: 7, effectiveRange: &range) != nil && range == NSRange(7..<9))
    fit(41)
    precondition(text.string == "今日…")
    props = paragraph
    try instance.setProps(props)
    precondition(text.isSelectable && instance.keyView === text)
    let adjacent = [
      ("今日", "きょう"), ("食", "た"), ("べる", nil), ("志", "こころざし"), ("承", "うけたまわ"),
    ].map { ReadingRun(id: $0.0, base: $0.0, reading: $0.1, spans: []) }
    func replace(_ runs: [ReadingRun]) throws {
      props["runs"] = String(decoding: try JSONEncoder().encode(runs), as: UTF8.self)
      props["revealed"] = "[]"
      try instance.setProps(props)
      fit(80)
      precondition(text.selectedRange().length == 0)
    }
    func kana(_ id: String, _ base: String, end: Double = 1) -> ReadingRun {
      ReadingRun(
        id: id, base: base, reading: nil,
        spans: [ReadingSpan(id: id + "-part", start: 0, end: end)])
    }
    func city(_ id: String) -> ReadingRun {
      ReadingRun(
        id: id, base: "東京", reading: "とうきょう",
        spans: [
          ReadingSpan(id: id + "-east", start: 0, end: 1),
          ReadingSpan(id: id + "-capital", start: 1, end: 2),
        ])
    }
    messages.removeAll()
    try replace([
      city("first"), ReadingRun(id: "to", base: "に", reading: nil, spans: []), city("second"),
    ])
    let actions = text.accessibilityCustomActions() ?? []
    precondition(actions.map(\.name) == ["東 1", "京 2", "東 3", "京 4"], "Lookup actions: \(actions)")
    precondition(text.accessibilityHelp() == nil)
    text.selectAll(nil)
    board.clearContents()
    precondition(text.writeSelection(to: board, types: text.writablePasteboardTypes))
    precondition(board.string(forType: .string) == "東京に東京" && messages.isEmpty)
    precondition(actions[3].handler?() == true)
    precondition(messages.count == 1)
    let payload = try JSONSerialization.jsonObject(with: Data(messages[0].utf8)) as! [String: Any]
    precondition(payload["exact:event"] as? String == "activated")
    precondition(payload["args"] as? [String] == ["second-capital"])
    precondition(text.selectedRange() == NSRange(0..<5))
    props["singleLine"] = "true"
    try instance.setProps(props)
    precondition(
      text.accessibilityCustomActions()?.isEmpty != false && !text.isAccessibilityElement())
    precondition(actions[3].handler?() == false && messages.count == 1)
    props["singleLine"] = "false"
    let first = "\u{304C}"
    let second = "\u{304B}\u{3099}"
    func eastRun(_ run: String, _ span: String) -> ReadingRun {
      ReadingRun(
        id: run, base: "東", reading: "とう",
        spans: [ReadingSpan(id: span, start: 0, end: 1)])
    }
    try replace([
      eastRun(first, "part"),
      ReadingRun(id: second, base: "京", reading: "きょう", spans: []),
    ])
    for (offset, id, help) in [(0, first, "東 とう"), (1, second, "京 きょう")] {
      props["revealed"] = "[\"\(id)\"]"
      props["highlighted"] = props["revealed"]
      try instance.setProps(props)
      page.layoutSubtreeIfNeeded()
      precondition(
        text.accessibilityHelp() == help, "\(String(describing: text.accessibilityHelp()))")
      let image = paint(.aqua)
      for i in 0...1 {
        let rect = box(at: i)
        let alpha = image.colorAt(x: Int(rect.midX), y: Int(rect.midY))!.alphaComponent
        precondition(alpha == (i == offset ? 1 : 0))
      }
    }
    try replace([eastRun(second, "part")])
    props["revealed"] = "[\"\(first)\"]"
    try instance.setProps(props)
    precondition(text.accessibilityHelp() == nil)
    func updateEast(_ run: String, _ span: String) throws {
      props["runs"] = String(
        decoding: try JSONEncoder().encode([eastRun(run, span)]), as: UTF8.self)
      try instance.setProps(props)
      page.layoutSubtreeIfNeeded()
    }
    try updateEast(first, "part")
    precondition(text.accessibilityHelp() == "東 とう")
    try updateEast("east", first)
    try updateEast("east", second)
    let east = box(at: 0)
    point = text.convert(CGPoint(x: east.midX, y: east.midY), to: nil)
    messages.removeAll()
    click()
    awaitClick()
    precondition(messages.count == 1)
    let tap = try JSONSerialization.jsonObject(with: Data(messages[0].utf8)) as! [String: Any]
    precondition((tap["args"] as! [String])[0].utf8.elementsEqual(second.utf8))
    try replace([kana("a", "が")])
    text.selectAll(nil)
    func refusal(_ runs: [ReadingRun]) throws -> String {
      var update = props
      update["runs"] = String(decoding: try JSONEncoder().encode(runs), as: UTF8.self)
      do {
        try instance.setProps(update)
        return "accepted"
      } catch {
        return String(describing: error)
      }
    }
    let stale = try refusal([kana("a", "か\u{3099}")])
    let split = try refusal([kana("lead", "か"), kana("mark", "\u{3099}")])
    let spill = try refusal([kana("east", "東", end: 2), kana("capital", "京")])
    precondition(spill.contains("east-part"))
    precondition(
      stale.contains("a-part") && split.contains("lead") && split.contains("one run"),
      "\(stale), \(split)")
    precondition(
      text.string.utf16.elementsEqual("が".utf16) && text.selectedRange() == NSRange(0..<1))
    try replace([kana("a", "か\u{3099}", end: 2)])
    precondition(text.string.utf16.count == 2)
    try replace(adjacent)
    let wrapped = lines()
    props["revealed"] = #"["今日","食","志","承"]"#
    try instance.setProps(props)
    page.layoutSubtreeIfNeeded()
    precondition(lines() == wrapped && text.accessibilityHelp() == "今日 きょう, 食 た, 志 こころざし, 承 うけたまわ")
    try replace([adjacent[0], ReadingRun(id: "rest", base: "\n明日gy", reading: nil, spans: [])])
    let rows = lines()
    precondition(rows[1].minY - rows[0].maxY == wrapped[1].minY - wrapped[0].maxY)
    precondition(rows.last!.maxY + page.origin.y <= page.bounds.height)
    let quiz = [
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
      kana("other", "明"),
    ]
    try replace(quiz)
    props["revealed"] = #"["today"]"#
    try instance.setProps(props)
    fit(60)
    let places = (0..<5).map(box)
    text.selectAll(nil)
    props["placeholder"] = "空欄"
    try instance.setProps(props)
    precondition(text.selectedRange() == NSRange(0..<5))
    for (ids, expected, name, help) in [
      (#"["first","second","verb"]"#, "空欄空欄空欄む明", "空欄 1", "空欄空欄 きょう"),
      (#"["second","verb"]"#, "今空欄空欄む明", "今 1", "今空欄 きょう"),
      ("[]", "今日読む明", "今 1", "今日 きょう"),
    ] {
      props["hiddenSpans"] = ids
      try instance.setProps(props)
      fit(60)
      precondition((0..<5).map(box) == places)
      precondition(
        text.accessibilityValue() == expected, "\(String(describing: text.accessibilityValue()))")
      precondition(text.accessibilityHelp() == help)
      precondition(text.accessibilityCustomActions()?.first?.name == name)
      text.selectAll(nil)
      board.clearContents()
      precondition(text.writeSelection(to: board, types: text.writablePasteboardTypes))
      precondition(board.string(forType: .string) == expected)
      text.setSelectedRange(NSRange(0..<0))
      if name == "空欄 1" {
        messages.removeAll()
        point = text.convert(CGPoint(x: places[0].midX, y: places[0].midY), to: nil)
        click()
        awaitClick()
        precondition(messages.count == 1 && messages[0].contains("first"))
        text.setSelectedRange(NSRange(0..<0))
        precondition(!text.writeSelection(to: board, types: [.string]))
        text.selectedRanges = [NSValue(range: NSRange(0..<1)), NSValue(range: NSRange(2..<4))]
        props["hiddenSpans"] = #"["verb","first","second"]"#
        try instance.setProps(props)
        precondition(text.selectedRanges.count == 2)
        precondition(!text.writeSelection(to: board, types: [.rtf]))
        precondition(board.string(forType: .string) == expected)
        precondition(text.writeSelection(to: board, types: text.writablePasteboardTypes))
        precondition(board.string(forType: .string) == "空欄空欄む")
      }
    }
    try replace([kana("word", "今日", end: 2), kana("end", "も")])
    props["hiddenSpans"] = #"["word-part"]"#
    for placeholder in [nil, ""] {
      props["placeholder"] = placeholder
      try instance.setProps(props)
      text.selectAll(nil)
      precondition(text.accessibilityValue() == "□も")
      precondition(text.accessibilityCustomActions()?.first?.name == "□ 1")
      precondition(text.writeSelection(to: board, types: [.string]))
      precondition(board.string(forType: .string) == "□も")
    }
  }
}
