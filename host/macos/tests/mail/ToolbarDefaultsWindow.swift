extension ExactMacAppDelegate {
  @MainActor func exerciseWindow() {
    applicationDidFinishLaunching(Notification(name: NSApplication.didFinishLaunchingNotification))
    guard let window, let host = sessionView else { fatalError("missing window") }
    func find(_ name: String) -> UInt32? { host.testIds.first { $0.value == name }?.key }
    func until(_ step: String, _ ready: () -> Bool) {
      let deadline = Date().addingTimeInterval(10)
      while !ready() {
        if Date() > deadline { fatalError("waiting for \(step), \(items())") }
        _ = RunLoop.main.run(mode: .default, before: Date().addingTimeInterval(0.05))
      }
    }
    func items() -> [String] {
      window.toolbar?.items.map(\.itemIdentifier.rawValue) ?? []
    }
    func done(_ view: NSView) -> NSButton? {
      if let button = view as? NSButton, button.title == "Done" { return button }
      return view.subviews.lazy.compactMap(done).first
    }
    /// Opens the palette, checks its default set, and closes it after `edit`.
    func customize(_ expected: [String], _ edit: (NSToolbar, [NSToolbarItem.Identifier]) -> Void) {
      let bar = window.toolbar!
      let owner = bar.delegate as! MacToolbarHost
      bar.runCustomizationPalette(nil)
      let defaults = owner.toolbarDefaultItemIdentifiers(bar)
      guard items() == expected, defaults.map(\.rawValue) == expected else {
        fatalError("the default set is \(defaults), the toolbar \(items())")
      }
      let commands: [NSToolbarItem.Identifier] = [archive, share]
      guard owner.toolbarAllowedItemIdentifiers(bar) == commands,
        owner.toolbarImmovableItemIdentifiers(bar) == Set(defaults).subtracting(commands)
      else { fatalError("a page control can be moved") }
      edit(bar, defaults)
      let sheets = NSApp.windows.filter { $0.sheetParent === window }
      guard let finish = sheets.compactMap({ $0.contentView.flatMap(done) }).first else {
        fatalError("missing Done in Customize Toolbar")
      }
      finish.performClick(nil)
      until("palette closed") { !bar.customizationPaletteIsRunning }
    }
    let archive = NSToolbarItem.Identifier("exact.command.archive")
    let share = NSToolbarItem.Identifier("exact.command.share")
    let root = [archive.rawValue, share.rawValue]
    window.setContentSize(NSSize(width: 960, height: 640))
    window.becomeKey()
    until("inbox") { find("open") != nil && items() == root }
    customize(root) { _, _ in }

    precondition(host.performAccessiblePress(find("open")!))
    until("message") { window.toolbar?.items.last is NSSearchToolbarItem }
    window.layoutIfNeeded()
    let live = window.toolbar!.items
    let field = (live.last as! NSSearchToolbarItem).searchField
    guard window.makeFirstResponder(field), let editor = field.currentEditor() as? NSTextView else {
      fatalError("no search editor")
    }
    editor.insertText("inbox", replacementRange: editor.selectedRange())
    until("query") { find("query").flatMap { host.snapshot?.text($0) } == "inbox" }
    let caret = NSRange(location: 2, length: 0)
    editor.setSelectedRange(caret)
    let page = live.map(\.itemIdentifier.rawValue)
    precondition(page.first == "exact.nav.back" && Array(page[1...2]) == root && page.count == 6)
    customize(page) { bar, defaults in
      let owner = bar.delegate as! MacToolbarHost
      guard let tabs = live[3].view as? NSSegmentedControl,
        let preview = owner.toolbar(
          bar, itemForItemIdentifier: live[3].itemIdentifier, willBeInsertedIntoToolbar: false),
        let copy = preview.view as? NSSegmentedControl, copy !== tabs, copy.segmentCount == 2,
        copy.label(forSegment: 0) == "Text", copy.isEnabled(forSegment: 0),
        copy.image(forSegment: 1) != nil, !tabs.isEnabled(forSegment: 1),
        !copy.isEnabled(forSegment: 1)
      else { fatalError("the default set lost the disabled tab or its symbol") }
      bar.removeItem(at: 1)
      bar.removeItem(at: 1)
      until("hidden commands") { !items().contains(share.rawValue) }
      // The drag of the default set applies its identifiers.
      if #available(macOS 15, *) {
        bar.itemIdentifiers = defaults
      } else {
        for (index, id) in [archive, share].enumerated() {
          bar.insertItem(withItemIdentifier: id, at: index + 1)
        }
      }
      until("default set") { items() == page }
    }
    let kept = window.toolbar!.items
    guard kept[0] === live[0], kept[3] === live[3], kept[3].view?.window === window else {
      fatalError("the reset or the palette replaced a page control")
    }
    guard field.currentEditor() === editor, editor === window.firstResponder,
      editor.string == "inbox", editor.selectedRange() == caret
    else { fatalError("lost the search editor, \(field.stringValue), \(editor.selectedRange())") }

    precondition(host.performNavigationBack())
    until("inbox again") { items() == root }
    customize(root) { _, _ in }
  }
}
