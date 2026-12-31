extension ExactMacAppDelegate {
  @MainActor func exerciseWindow() {
    let defaults = UserDefaults.standard
    let keyName = "NSTableViewDefaultSizeMode"
    defaults.set(2, forKey: keyName)
    defer { defaults.removeObject(forKey: keyName) }
    applicationDidFinishLaunching(Notification(name: NSApplication.didFinishLaunchingNotification))
    guard let window, let host = sessionView, macCoreOffMain == expectsWorker else {
      fatalError("missing window or wrong engine")
    }
    func view(_ name: String) -> NSView? {
      host.testIds.first { $0.value == name }.flatMap { host.views[$0.key] }
    }
    func row(_ deck: Int) -> SceneControlView { view("deck-\(deck)") as! SceneControlView }
    var page: String {
      let id = host.testIds.first { $0.value == "page" }?.key
      return id.flatMap { host.snapshot?.text($0) } ?? ""
    }
    func until(_ label: String, _ ready: () -> Bool) {
      let deadline = Date().addingTimeInterval(15)
      while !ready() {
        if Date() > deadline { fatalError("\(label): page \(page)") }
        _ = RunLoop.main.run(mode: .default, before: Date().addingTimeInterval(0.05))
      }
    }
    func check(_ ok: Bool, _ label: String) {
      if !ok {
        fatalError("\(label): page \(page), focus \(String(describing: window.firstResponder))")
      }
    }
    func effects(_ root: NSView, _ material: NSVisualEffectView.Material) -> [NSVisualEffectView] {
      let own = (root as? NSVisualEffectView).map { $0.material == material ? [$0] : [] } ?? []
      return own + root.subviews.flatMap { effects($0, material) }
    }
    func selects(_ deck: Int) -> Bool {
      let plates = effects(host, .selection)
      return page == "\(deck)" && plates.count == 1 && plates[0].superview === row(deck).superview
        && plates[0].frame == row(deck).frame && row(deck).isAccessibilitySelected()
    }
    func linked(_ view: NSAccessibilityProtocol, to other: AnyObject?) -> Bool {
      let links = view.accessibilityLinkedUIElements() ?? []
      guard let other else { return links.isEmpty }
      return links.count == 1 && links.first as AnyObject? === other
    }
    func checkLinks(_ deck: Int) {
      let cards = view("cards")!
      check(linked(row(deck), to: cards), "row misses Cards")
      check(linked(cards, to: row(deck)), "Cards misses row")
    }
    func click(_ row: SceneControlView) {
      let point = row.convert(NSPoint(x: row.bounds.midX, y: row.bounds.midY), to: nil)
      for type in [NSEvent.EventType.leftMouseDown, .leftMouseUp] {
        let event = NSEvent.mouseEvent(
          with: type, location: point, modifierFlags: [],
          timestamp: ProcessInfo.processInfo.systemUptime, windowNumber: window.windowNumber,
          context: nil, eventNumber: 1, clickCount: 1, pressure: 0)!
        if type == .leftMouseDown { row.mouseDown(with: event) } else { row.mouseUp(with: event) }
      }
    }
    func key(_ special: NSEvent.SpecialKey, _ code: UInt16, _ flags: NSEvent.ModifierFlags = []) {
      send(String(special.unicodeScalar), code, flags)
    }
    var stamp = ProcessInfo.processInfo.systemUptime
    func send(_ characters: String, _ code: UInt16, _ flags: NSEvent.ModifierFlags = []) {
      let event = NSEvent.keyEvent(
        with: .keyDown, location: .zero, modifierFlags: flags,
        timestamp: stamp, windowNumber: window.windowNumber,
        context: nil, characters: characters, charactersIgnoringModifiers: characters,
        isARepeat: false, keyCode: code)!
      if flags.contains(.command) {
        check(window.performKeyEquivalent(with: event), "Command shortcut")
      } else {
        window.sendEvent(event)
      }
    }
    func press(_ name: String) {
      check(host.performAccessiblePress((view(name) as! SceneControlView).nodeId), name)
    }
    func down(_ flags: NSEvent.ModifierFlags = []) { key(.downArrow, 125, flags) }
    func up(_ flags: NSEvent.ModifierFlags = []) { key(.upArrow, 126, flags) }

    until("the rows") { view("deck-0") != nil }
    // No event loop has run. If a key is the first to ask for events, AppKit can lock up.
    _ = NSApp.nextEvent(matching: .any, until: nil, inMode: .default, dequeue: false)
    window.becomeKey()
    window.setContentSize(NSSize(width: 900, height: 480))
    let list = view("decks") as! SceneScrollView
    until("the split") { list.frame.width == 260 }

    func checkEditor() {
      check(window.makeFirstResponder(list.flippedDoc), "focus the sidebar")
      press("compose")
      until("editor") { view("done") != nil }
      check(selects(2), "selection under the editor")
      press("done")
      until("dismiss editor") { view("done") == nil && host.routeSheets.front == nil }
      check(selects(2), "editor lost the selected deck")
      down()
      until("Down from cards") { selects(3) }
    }

    // The look of a source list.
    let backing = effects(host, .sidebar)
    check(backing.count == 1 && backing[0].frame.width == 260, "the material of the column")
    // A change of backing scale can move a page edge without a new list revision.
    let column = backing[0].superview!
    let size = column.frame.size
    for delta: CGFloat in [0, 0.5, 0] {
      column.setFrameSize(NSSize(width: size.width, height: size.height + delta))
      check(backing[0].frame == column.bounds, "material \(backing[0].frame) in \(column.bounds)")
    }
    let frame = row(0).convert(row(0).bounds, to: list)
    check(frame.height == 32 && frame.minX == 10 && frame.width == 240, "a row at \(frame)")
    check(view("chevron-0") == nil, "a disclosure in a sidebar")

    func darkScheme() -> Bool {
      let scope: ExactSceneColourScope? = host.snapshot?.row(row(2).nodeId, .colourscope)
      return scope.map { $0.scheme & 3 == 2 } == true
    }
    func checkCounts(folded: Bool = false) {
      let scene = host.snapshot!
      for i in 1...3 {
        let link = row(i)
        let name = link.accessibilityLabel()
        check(name == "Deck \(i) 42", "count in \(String(describing: name))")
        let id = scene.children(link.nodeId).first { scene.text($0) == "42" }!
        let digits = host.views[id]!
        digits.displayIfNeeded()
        digits.layer?.displayIfNeeded()
        let bitmap = digits.bitmapImageRepForCachingDisplay(in: digits.bounds)!
        digits.cacheDisplay(in: digits.bounds, to: bitmap)
        // A glyph can reach either edge. Only the fill spans the whole middle of the pill.
        let middle = (1..<(bitmap.pixelsWide - 1)).map {
          bitmap.colorAt(x: $0, y: bitmap.pixelsHigh / 2)!.usingColorSpace(.sRGB)!
        }
        let filled = middle.allSatisfy { $0.alphaComponent > 0 }
        let red = middle.contains { $0.redComponent > $0.greenComponent + 0.3 }
        let site: ExactSceneSite? = scene.row(id, .site)
        let context =
          "row \(i), key \(host.isWindowKey), edges \(site?.grouped_edges ?? 0), pixel \(middle[0])"
        check(filled == (i == 2), "count backing for \(context)")
        let vivid = host.isWindowKey || folded
        if i == 2 {
          let pixels = (0..<bitmap.pixelsHigh).flatMap { y in
            (0..<bitmap.pixelsWide).map { x in
              bitmap.colorAt(x: x, y: y)!.usingColorSpace(.sRGB)!
            }
          }
          let bright = vivid || darkScheme()
          check(
            pixels.contains {
              $0.alphaComponent > 0.45
                && (bright ? $0.greenComponent > 0.8 : $0.greenComponent < 0.2)
            }, "count ink for \(context)")
        }
        check(red == (i == 2 && vivid), "count colour for \(context)")
      }
    }

    if expectsWorker {
      until("direct cards URL") { view("cards-page") != nil }
      check(selects(2), "no selection on direct open")
      checkEditor()
    } else {
      check(effects(host, .selection).isEmpty, "a selection without a page beside the list")
      // With no detail page the list stays visible when the split folds.
      window.resignKey()
      window.setContentSize(NSSize(width: 500, height: 480))
      until("folded list") { list.frame.width > 260 && effects(host, .sidebar).isEmpty }
      checkCounts(folded: true)
      window.becomeKey()
      window.resignKey()
      checkCounts(folded: true)
      window.setContentSize(NSSize(width: 900, height: 480))
      until("expanded list") { list.frame.width == 260 && !effects(host, .sidebar).isEmpty }
      checkCounts()
      window.becomeKey()
    }

    // Clicks and window activation both affect the selected row.
    click(row(2))
    until("click") { selects(2) }
    checkLinks(2)
    let plate = effects(host, .selection)[0]
    check(window.firstResponder === list.flippedDoc, "a click focuses the list")
    func emphasized(_ active: Bool) -> Bool {
      plate.isEmphasized == active && row(2).appearance?.name == (active ? .darkAqua : .aqua)
        && macViewIsDark(view("title-2")!) == active
    }
    checkCounts()
    check(emphasized(true), "the accent of a list with the keys")
    window.resignKey()
    checkCounts()
    check(emphasized(false), "inactive row restores its light colour scheme")
    window.becomeKey()
    check(emphasized(true), "active row has light text")

    // Reapply the authored light scheme without changing focus or selection.
    press("scheme")
    until("dark scheme") { darkScheme() }
    checkCounts()
    window.resignKey()
    checkCounts()
    window.becomeKey()
    press("scheme")
    until("light scheme") { !darkScheme() }
    check(emphasized(true), "light text on the accent after a change of scheme")

    // A second link to the same destination makes the selection ambiguous.
    press("twice")
    until("duplicate link") { !row(2).isAccessibilitySelected() }
    check(effects(host, .selection).isEmpty, "a selection with two matches")
    check(linked(row(2), to: nil) && linked(view("cards")!, to: nil), "ambiguous link")
    check(row(2).appearance?.name == .aqua, "deselection restores the authored scheme")
    press("twice")
    until("unique link") { selects(2) }
    press("card")
    until("pushed card") { view("return") != nil }
    check(row(2).isAccessibilitySelected(), "a push changed the selected deck")
    check(linked(row(2), to: view("return")), "push left the covered page linked")
    check(linked(view("return")!, to: row(2)), "Back misses row")
    let back = view("return") as! SceneControlView
    let notes = (view("notes") as! SceneTextField).cell!
    press("lock")
    until("Back disabled") { back.isDisabled }
    check(linked(row(2), to: notes) && linked(notes, to: row(2)), "Notes field link")
    check(linked(back, to: nil), "disabled Back kept its link")
    press("lock")
    until("Back enabled") { !back.isDisabled }
    check(linked(row(2), to: back) && linked(back, to: row(2)), "Back link after enabling")
    check(linked(notes, to: nil), "Notes kept its link")
    press("return")
    until("back to the deck") { view("return") == nil && selects(2) }

    press("cards")
    until("cards URL") { view("cards-page") != nil }
    check(selects(2), "cards lost the selected deck")
    check(linked(row(2), to: nil), "text-only page has a link")
    checkEditor()
    up()
    until("original destination") { selects(2) && view("card") != nil }

    // External links have their own stops even if only the URLs changed.
    let compose = view("compose")!
    func previous() { key(.tab, 48, .shift) }
    key(.tab, 48)
    check(window.firstResponder === compose, "Tab passes the links")
    check(!plate.isEmphasized, "the accent followed Tab to the button")
    previous()
    check(
      window.firstResponder === list.flippedDoc && plate.isEmphasized, "Shift-Tab reaches the list")
    key(.tab, 48)
    press("toggle")
    until("external links") { !list.flippedDoc.acceptsFirstResponder }
    previous()
    check(window.firstResponder === row(23), "Shift-Tab reaches the last external link")
    check(window.makeFirstResponder(compose), "return to Compose")
    press("toggle")
    until("destinations") { list.flippedDoc.acceptsFirstResponder }
    previous()
    check(window.firstResponder === list.flippedDoc, "Shift-Tab after the links change")
    press("load")
    until("empty list") { view("deck-0") == nil }
    check(!list.flippedDoc.acceptsFirstResponder, "the empty list takes the keys")
    press("load")
    until("loaded list") { view("deck-23") != nil && selects(2) }
    check(window.makeFirstResponder(compose), "focus after loading")
    previous()
    check(window.firstResponder === list.flippedDoc, "Shift-Tab to the reloaded list")

    down()
    down()
    until("Down twice") { selects(4) }
    check(!row(2).isAccessibilitySelected(), "the old row stays selected")
    check(linked(row(2), to: nil), "old row still linked")
    checkLinks(4)
    up()
    until("Up") { selects(3) }
    check(window.firstResponder === list.flippedDoc, "the page took the keys")
    up(.option)
    until("Option-Up") { selects(0) }
    up()
    down(.option)
    until("Option-Down") { selects(23) }
    let clip = list.contentView
    check(clip.contentInsets.top >= 42 && clip.contentInsets.bottom >= 24, "the scroll insets")
    let shown = row(23).convert(row(23).bounds, to: clip)
    check(
      clip.bounds.minY > 0 && shown.maxY <= clip.bounds.maxY - clip.contentInsets.bottom,
      "the last row is under the bottom inset")
    up(.option)
    until("first row again") { selects(0) }
    let first = row(0).convert(row(0).bounds, to: clip)
    check(
      first.minY >= clip.bounds.minY + clip.contentInsets.top, "the first row is under the toolbar")
    check(row(22).convert(row(22).bounds, to: clip).minY >= clip.bounds.maxY, "Travel in sight")
    func typeName() {
      send("t", 17)
      send("r", 15)
      send("e", 14)
    }
    check(window.makeFirstResponder(macFocusTargetView(view("search")!)), "detail search")
    typeName()
    guard let editor = window.firstResponder as? NSTextView else { fatalError("no editor") }
    check(editor.string == "tre" && selects(0), "typing in search")
    send("k", 40, .command)
    until("shortcut from search") { darkScheme() }
    check(window.makeFirstResponder(list.flippedDoc), "return to Birds")
    send("k", 40, .command)
    until("shortcut from sidebar") { !darkScheme() }
    key(.end, 119)
    check(first.maxY < clip.bounds.minY, "End left Birds visible")
    send("b", 11)
    check(first.minY >= clip.bounds.minY + clip.contentInsets.top, "reveal selected Birds")

    stamp += 2
    send(" ", 49)
    send("T", 17, .shift)
    until("Travel after a pause and Space") { selects(22) }
    send("r", 15)
    send("x", 7)
    send("e", 14)
    up()
    until("trxe leaves Travel selected before Up") { selects(21) }
    send("b", 11)
    until("arrow clears the prefix") { selects(0) }
    check(window.makeFirstResponder(compose), "leave the list")
    check(window.makeFirstResponder(list.flippedDoc), "refocus the list")
    send("t", 17)
    until("focus clears the prefix") { selects(22) }
    stamp += 2
    send("4", 21)
    up()
    until("the count is not a title") { selects(21) }
    send("d", 2)
    send("é", 14)
    send("c", 8)
    send("k", 40)
    send(" ", 49)
    send("2", 19)
    until("case, accents and a space inside a title") { selects(2) }
    stamp += 2
    send("b", 11)
    until("a pause clears the prefix") { selects(0) }
    stamp += 2
    typeName()
    until("tre opens Trees") { selects(23) }
    check(
      row(23).convert(row(23).bounds, to: clip).maxY <= clip.bounds.maxY
        - clip.contentInsets.bottom,
      "Trees below the fold")

    func gestures() -> String {
      let id = host.testIds.first { $0.value == "gestures" }?.key
      return id.flatMap { host.snapshot?.text($0) } ?? ""
    }
    // Wait for the worker to finish the keyboard scroll before counting its events.
    press("scheme")
    until("keyboard scroll delivered") { darkScheme() }
    let before = gestures()
    check(before.contains("SE"), "missing keyboard scroll")
    for (mode, height, icon, font): (Int, CGFloat, CGFloat, CGFloat) in [
      (1, 25, 14, 11), (3, 40, 20, 15), (2, 32, 16, 13),
    ] {
      defaults.set(mode, forKey: keyName)
      until("sidebar size \(mode)") {
        let box = row(23).convert(row(23).bounds, to: clip)
        return selects(23) && box.height == height
          && box.minY >= clip.bounds.minY + clip.contentInsets.top
          && box.maxY <= clip.bounds.maxY - clip.contentInsets.bottom
      }
      check(view("icon-23")?.bounds.height == icon, "symbol at size \(mode)")
      let title = view("title-23") as? SceneTextView
      check(title?.label?.font.pointSize == font, "title at size \(mode)")
    }

    press("scheme")
    until("light again") { !darkScheme() }
    check(gestures() == before, "resize sent a drag: \(before) to \(gestures())")

    func travel() -> NSRect { row(22).convert(row(22).bounds, to: clip) }
    func sample(_ mode: Int) {
      defaults.set(mode, forKey: keyName)
      host.needsLayout = true
      host.layoutSubtreeIfNeeded()
    }
    func settle() {
      var settled = false
      DispatchQueue.main.async { settled = true }
      until("queued reveals") { settled }
    }
    // Place the fixed-height link at the bottom, then grow the rows above it. The window must
    // sample the new size while the worker still offers the scene of an action at the old size.
    // A slow worker gets a longer head start on the next attempt.
    var older = false
    var lead = 0.01
    while !older && lead < 10 {
      key(.home, 115)
      stamp += 2
      send("t", 17)
      until("Travel at the lower inset") {
        selects(22) && travel().height == 52
          && travel().maxY == clip.bounds.maxY - clip.contentInsets.bottom
      }
      let dark = darkScheme()
      press("scheme")
      if macCoreOffMain { Thread.sleep(forTimeInterval: lead) }
      sample(3)
      older = !macCoreOffMain || (darkScheme() != dark && row(23).frame.height == 32)
      until("Travel after the rows above it grow") {
        darkScheme() != dark && selects(22) && row(23).frame.height == 40
          && travel().height == 52
          && travel().maxY <= clip.bounds.maxY - clip.contentInsets.bottom
      }
      defaults.set(2, forKey: keyName)
      until("medium again") { row(23).frame.height == 32 }
      settle()
      lead *= 4
    }
    check(older, "no scene at the old size after the window sampled the new one")

    // An unset preference is Medium too.
    key(.home, 115)
    let top = clip.bounds.minY
    let dark = darkScheme()
    sample(0)
    press("scheme")
    until("an update at the default size") { darkScheme() != dark }
    settle()
    check(
      clip.bounds.minY == top, "the default size moved the list from \(top) to \(clip.bounds.minY)")
    down()
    until("last row again") { selects(23) }

    // The action opens a sheet and leaves the destination in place.
    let offset = clip.bounds.minY
    down()
    press("compose")
    until("the sheet") { view("done") != nil }
    check(linked(row(23), to: nil) && linked(view("cards")!, to: nil), "link under sheet")
    check(selects(23) && clip.bounds.minY == offset, "the list under the sheet")
    press("done")
    until("the sheet closes") { view("done") == nil && host.routeSheets.front == nil }
    checkLinks(23)
    check(selects(23) && clip.bounds.minY == offset, "the list after the sheet")
    check(window.firstResponder === list.flippedDoc, "the list lost the keys after the sheet")
    if !host.isWindowKey { window.becomeKey() }
    check(effects(host, .selection).first?.isEmphasized == true, "the accent after the sheet")

    press("switch")
    until("other scroller") { effects(host, .sidebar).isEmpty }
    check(!row(23).isAccessibilitySelected(), "selection on the wrong scroller")
    press("switch")
    until("original scroller") { selects(23) }

    checkLinks(23)
    let expandedCards = view("cards")!
    // A folded split loses its selection until the columns reappear.
    window.setContentSize(NSSize(width: 500, height: 480))
    until("one column") { effects(host, .sidebar).isEmpty && effects(host, .selection).isEmpty }
    check(!row(23).isAccessibilitySelected(), "a selection in one column")
    check(linked(row(23), to: nil) && linked(expandedCards, to: nil), "folded link")
    window.setContentSize(NSSize(width: 900, height: 480))
    until("two columns again") { selects(23) }
    checkLinks(23)

    // Both tabs retain a page in the second column. Only the active one can select a row.
    press("collections")
    until("collections") { view("folder")?.isHiddenOrHasHiddenAncestor == false }
    press("folder")
    until("inner split") { view("items") != nil }
    let items = view("items") as! SceneScrollView
    check(
      (view("folder") as! SceneControlView).isAccessibilitySelected(), "folder in the active tab")
    check(!row(23).isAccessibilitySelected(), "selection in an inactive tab")
    check(
      effects(host, .sidebar).map { $0.frame.width }.sorted() == [210, 220], "the two sidebars")
    let folder = view("folder")!
    check(linked(folder, to: items) && linked(items, to: folder), "nested sidebar link")
    check(window.makeFirstResponder(items.flippedDoc), "focus the middle sidebar")
    down()
    until("third column") { view("selected") != nil }
    let item = view("item") as! SceneControlView
    check(item.isAccessibilitySelected(), "middle selection")
    // Put the selected view through the same reset as a recycled list row before the next sync.
    item.resetForRecycle(newId: 0)
    item.appearance = NSAppearance(named: .aqua)
    item.setAccessibilitySelected(true)
    press("library")
    until("library restored") { selects(23) }
    check(item.appearance?.name == .aqua && item.isAccessibilitySelected(), "reused row changed")

    let recycled = view("cards") as! SceneControlView
    checkLinks(23)
    recycled.resetForRecycle(newId: 0)
    check(linked(recycled, to: nil) && linked(row(23), to: nil), "recycled detail retained link")
    recycled.setAccessibilityLinkedUIElements([list])
    host.teardownForTermination()
    check(effects(host, .sidebar).isEmpty && effects(host, .selection).isEmpty, "retired list")
    check(!row(23).isAccessibilitySelected(), "retired selection")
    check(linked(recycled, to: list), "retired column cleared a reused control")
    host.needsLayout = false
    defaults.set(1, forKey: keyName)
    var woke: Bool?
    DispatchQueue.main.async { woke = host.needsLayout }
    until("retired preference") { woke != nil }
    check(woke == false, "a sidebar preference woke the retired view")
  }
}
