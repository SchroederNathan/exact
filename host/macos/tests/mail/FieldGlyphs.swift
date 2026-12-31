// The ink of a field at rest, during an edit and with only a placeholder, against a drawing of the
// same line that nothing clips. The line of the field's own font stays where Latin text stands.
struct Ink: Equatable {
  var top = 0, bottom = 0, count = 0

  /// Reads the alpha of a bitmap at one pixel a point.
  init(_ context: CGContext) {
    let bytes = context.data!.assumingMemoryBound(to: UInt8.self)
    for y in 0..<context.height {
      let row = bytes + y * context.bytesPerRow
      let ink = (0..<context.width).reduce(0) { $0 + (row[$1 * 4 + 3] > 60 ? 1 : 0) }
      guard ink > 0 else { continue }
      if count == 0 { top = y }
      (bottom, count) = (y + 1, count + ink)
    }
  }
}

func bitmap() -> CGContext {
  let context = CGContext(
    data: nil, width: 240, height: 100, bitsPerComponent: 8, bytesPerRow: 0,
    space: CGColorSpaceCreateDeviceRGB(),
    bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue)!
  return context
}

NSApplication.shared.setActivationPolicy(.prohibited)
let window = NSWindow(
  contentRect: NSRect(x: 0, y: 0, width: 240, height: 100), styleMask: .borderless,
  backing: .buffered, defer: false)
let content = window.contentView!
content.wantsLayer = true
let other = NSTextField(frame: NSRect(x: 0, y: -40, width: 40, height: 20))
content.addSubview(other)
let host = SessionView()
let tall = ["ปู่ฎุ๋ ที่นี้", "བརྒྱུད་སྤྱིཧཱུྃ", "مَرْحَبًا"]

@MainActor func shown() -> Ink {
  window.layoutIfNeeded()
  window.displayIfNeeded()
  let context = bitmap()
  content.layer!.render(in: context)
  return Ink(context)
}

@MainActor func editor(_ field: NSTextField) -> NSTextView {
  let editor = field.currentEditor() as! NSTextView
  editor.insertionPointColor = .clear
  return editor
}

@MainActor func bare(_ field: NSTextField & MacSingleLine, _ font: NSFont, _ height: CGFloat) {
  field.frame = NSRect(x: 20, y: 20, width: 210, height: height)
  (field.font, field.textColor, field.focusRingType) = (font, .black, .none)
  (field.isBezeled, field.isBordered, field.drawsBackground) = (false, false, false)
  content.addSubview(field)
}

@MainActor func checkGlyphs(_ font: NSFont, _ height: CGFloat) {
  let field = SceneTextField(nodeId: 7)
  field.host = host
  let secure = SceneSecureTextField(nodeId: 7)
  secure.host = host
  bare(field, font, height)
  /// The line at the baseline that AppKit reports for this field, without any clip.
  func whole(_ text: String) -> Ink {
    let context = bitmap()
    let line = field.cell!.drawingRect(forBounds: field.bounds)
    let baseline = field.frame.maxY - line.minY - NSLayoutManager().defaultBaselineOffset(for: font)
    context.textPosition = CGPoint(x: 20, y: baseline)
    CTLineDraw(
      CTLineCreateWithAttributedString(
        NSAttributedString(string: text, attributes: [.font: font])), context)
    return Ink(context)
  }
  func check(_ text: String, _ state: String, _ ink: Ink) {
    let want = whole(text)
    precondition(
      abs(ink.top - want.top) <= 1 && abs(ink.bottom - want.bottom) <= 1
        && abs(ink.count - want.count) * 25 <= want.count,
      "\(font.fontName) \(font.pointSize) in \(height), \(text) \(state): \(ink), not \(want)")
  }
  let size = field.fittingSize.height
  for text in ["Hxgy"] + tall {
    field.stringValue = text
    precondition(field.fittingSize.height == size, "\(text) changed the height of the field")
    check(text, "at rest", shown())
    precondition(window.makeFirstResponder(field))
    editor(field).selectedRange = NSRange()
    check(text, "in an edit", shown())
    let line = editor(field).convert(editor(field).textContainerOrigin, to: field).y

    // Typing, deleting and the app's own writes change the glyphs of one edit.
    editor(field).insertText("Hxgy", replacementRange: NSRange(0..<text.utf16.count))
    editor(field).selectedRange = NSRange()
    check("Hxgy", "after \(text)", shown())
    let clip = editor(field).superview!
    let own = field.cell!.drawingRect(forBounds: field.bounds)
    precondition(clip.frame == own, "Latin text kept \(clip.frame)")
    field.applyControlledValue(text + " ")
    editor(field).selectedRange = NSRange()
    check(text, "written by the app", shown())
    editor(field).insertText("Hx", replacementRange: NSRange(0..<text.utf16.count + 1))
    editor(field).insertText(text, replacementRange: NSRange(0..<2))
    editor(field).selectedRange = NSRange()
    check(text, "typed", shown())
    let origin = editor(field).convert(editor(field).textContainerOrigin, to: field).y
    precondition(origin == line, "\(text) moved the line from \(line) to \(origin)")

    // The window's editor serves other fields next.
    let shared = editor(field)
    precondition(window.makeFirstResponder(other))
    precondition(shared.textContainerInset.height == 0, "\(text) left room in the shared editor")
  }
  field.stringValue = ""
  for prompt in [field, secure] as [NSTextField & MacSingleLine] {
    bare(prompt, font, height)
    for text in ["Hxgy"] + tall {
      prompt.placeholderAttributedString = NSAttributedString(
        string: text, attributes: [.font: font, .foregroundColor: NSColor.black])
      check(text, "as a placeholder", shown())
      precondition(window.makeFirstResponder(prompt))
      _ = editor(prompt)
      check(text, "as a placeholder in an edit", shown())
      precondition(window.makeFirstResponder(other))
    }
    prompt.removeFromSuperview()
  }
}

@MainActor func checkBareFields() {
  for font in [
    NSFont.systemFont(ofSize: 16), .systemFont(ofSize: 28), NSFont(name: "ArialMT", size: 16)!,
    NSFont(name: "ArialMT", size: 28)!,
  ] {
    let line = ceil(font.ascender - font.descender)
    for height in [line, 60] { checkGlyphs(font, height) }
  }
}

@MainActor func checkBorderedFields() {
  // A system border keeps its place around the line, and a paste stays on one line.
  let bordered = SceneTextField(nodeId: 7, frame: NSRect(x: 20, y: 20, width: 210, height: 27))
  bordered.host = host
  bordered.font = .systemFont(ofSize: 16)
  content.addSubview(bordered)
  precondition(window.makeFirstResponder(bordered))
  let line = bordered.cell!.drawingRect(forBounds: bordered.bounds)
  precondition(editor(bordered).superview!.frame == line)
  editor(bordered).insertText("ปู่\nฎุ๋", replacementRange: NSRange())
  window.layoutIfNeeded()
  let clip = editor(bordered).superview!.frame
  precondition(clip.minY <= line.minY - 3 && clip.maxY >= line.maxY + 3, "\(clip) around \(line)")
  precondition(editor(bordered).string == "ปู่ ฎุ๋", "\(editor(bordered).string.debugDescription)")

  precondition(window.makeFirstResponder(other))
  window.layoutIfNeeded()
  precondition(window.makeFirstResponder(bordered))
  let active = editor(bordered)
  precondition(active.superview!.frame == clip, "initial focus clipped the value")

  active.insertText("", replacementRange: NSRange(0..<active.string.utf16.count))
  bordered.applyPlaceholder(tall[0], colour: nil)
  let room = active.textContainerInset.height
  precondition(room > 0, "missed a new plain placeholder")
  bordered.applyMacFont(.systemFont(ofSize: 28))
  precondition(active.textContainerInset.height > room, "missed the larger font")
  bordered.applyPlaceholder("Name", colour: nil)
  precondition(
    active.superview!.frame == bordered.cell!.drawingRect(forBounds: bordered.bounds)
      && active.textContainerInset.height == 0, "kept the old placeholder")
  bordered.applyPlaceholder(tall[0], colour: .black)
  precondition(active.textContainerInset.height > room, "missed a new styled placeholder")
  precondition(window.makeFirstResponder(other))

  let secure = SceneSecureTextField(nodeId: 7, frame: bordered.frame)
  secure.host = host
  secure.font = .systemFont(ofSize: 16)
  secure.applyPlaceholder(tall[0], colour: nil)
  content.addSubview(secure)
  window.layoutIfNeeded()
  precondition(window.makeFirstResponder(secure))
  let masked = editor(secure)
  precondition(masked.textContainerInset.height == room, "initial focus clipped the placeholder")
  masked.insertText(tall[0], replacementRange: NSRange())
  precondition(masked.textContainerInset.height == 0, "measured a hidden password")
}
