import AppKit

extension MacToolbarHost.ItemSpec {
  var isCommand: Bool { identifier.hasPrefix("exact.command.") }
}

final class MacSavedToolbar: MacToolbarDisplay {
  var defaults: [NSToolbarItem.Identifier] = []

  convenience init(identifier: NSToolbar.Identifier, flags: UInt32) {
    self.init(identifier: identifier)
    // AppKit restores the saved mode when the toolbar joins its window.
    if let mode = DisplayMode(rawValue: UInt(flags >> 26 & 3)), mode != .default {
      displayMode = mode
    }
  }
}

func macCommandDefaults(_ owner: MacToolbarHost, _ bar: NSToolbar, restoring: Bool)
  -> [NSToolbarItem.Identifier]?
{
  if let saved = bar as? MacSavedToolbar { return saved.defaults }
  guard owner.toolbar.allowsUserCustomization else { return nil }
  let commands = owner.items.filter(\.isCommand).map { NSToolbarItem.Identifier($0.identifier) }
  // A reset removes omitted items, even immovable ones, and search loses its editor when it
  // is installed again. The palette also draws this set.
  return restoring ? owner.pageItems(commands) : commands
}

/// Stands in for a live item in the palette's picture of the default set.
/// Copying the item can detach its control or its field editor.
@MainActor func macItemPreview(_ item: NSToolbarItem) -> NSToolbarItem {
  let id = item.itemIdentifier
  let preview =
    item is NSSearchToolbarItem
    ? NSSearchToolbarItem(itemIdentifier: id) : NSToolbarItem(itemIdentifier: id)
  if let tabs = item.view as? NSSegmentedControl {
    // AppKit's picture leaves out the selected segment, so the copy selects none.
    let copy = NSSegmentedControl()
    copy.segmentCount = tabs.segmentCount
    for index in 0..<tabs.segmentCount {
      copy.setLabel(tabs.label(forSegment: index) ?? "", forSegment: index)
      copy.setImage(tabs.image(forSegment: index), forSegment: index)
      copy.setEnabled(tabs.isEnabled(forSegment: index), forSegment: index)
    }
    preview.view = copy
  } else if let mark = item.view as? NSImageView, let image = mark.image {
    let copy = NSImageView(image: image)
    copy.contentTintColor = mark.contentTintColor
    copy.setAccessibilityElement(mark.isAccessibilityElement())
    preview.view = copy
  }
  preview.label = item.label
  preview.paletteLabel = item.label
  preview.visibilityPriority = item.visibilityPriority
  return preview
}

@MainActor func macCommandItem(
  _ owner: MacToolbarHost, _ bar: NSToolbar, _ id: NSToolbarItem.Identifier
) -> NSToolbarItem? {
  guard id.rawValue.hasPrefix("exact.command.") else { return nil }
  let item = NSToolbarItem(itemIdentifier: id)
  if let spec = owner.items.first(where: { $0.identifier == id.rawValue }) {
    updateCommand(item, owner, spec)
  } else {
    // AppKit mirrors edits by index. Keep a hidden command's place in the
    // detached toolbar when another window moves it.
    guard let saved = bar as? MacSavedToolbar, saved.defaults.contains(id) else { return nil }
    item.isEnabled = false
  }
  return item
}

private func updateCommand(
  _ item: NSToolbarItem, _ owner: MacToolbarHost, _ spec: MacToolbarHost.ItemSpec
) {
  item.label = spec.title
  item.paletteLabel = spec.title
  item.toolTip = spec.toolTip ?? spec.title
  item.tag = Int(spec.nodeId)
  item.autovalidates = false
  item.isEnabled = spec.enabled
  if item.view != nil {
    item.view = nil
    item.menuFormRepresentation = nil
  }
  MainActor.assumeIsolated {
    macApplyPriority(item, spec.flags)
    owner.configureAction(item, spec, spoken: spec.detail)
    if spec.selected {
      (item.view as? NSButton)?.action = #selector(owner.pressSelected(_:))
    }
  }
}

// Register the delegate only once the whole command set is available for restoration.
func macReconcileCommands(_ owner: MacToolbarHost, _ previous: [MacToolbarHost.ItemSpec]) -> Bool {
  let bar = owner.toolbar
  let commands = owner.items.filter(\.isCommand)
  guard bar.allowsUserCustomization || !commands.isEmpty else { return false }
  if let bar = bar as? MacSavedToolbar, bar.delegate == nil {
    if bar.defaults.isEmpty {
      bar.defaults = commands.map { NSToolbarItem.Identifier($0.identifier) }
    }
    bar.allowsUserCustomization = true
    bar.delegate = owner
    bar.autosavesConfiguration = true
  }
  let page = bar as? MacPageToolbar
  for item in bar.items + (page?.saved.items ?? []) {
    if let spec = commands.first(where: { $0.identifier == item.itemIdentifier.rawValue }),
      !previous.contains(spec)
    {
      updateCommand(item, owner, spec)
    }
  }
  return true
}

// AppKit mirrors insertions and removals by index across toolbars with one identifier.
// Keep that toolbar for the saved commands. A window with page controls presents its
// own toolbar so adding Back here cannot remove a command in another window.
private final class MacPageToolbar: NSToolbar {
  let saved: NSToolbar
  private var applying = false
  private var pending = false
  private var presented: [MacToolbarHost.ItemSpec] = []
  private var observations: [NSKeyValueObservation] = []

  init(_ owner: MacToolbarHost) {
    saved = owner.toolbar
    super.init(identifier: UUID().uuidString)
    allowsUserCustomization = true
    delegate = owner
    displayMode = saved.displayMode
  }

  func connect() {
    for bar in [saved, self] {
      observations.append(
        bar.observe(\.displayMode) { [weak self] source, _ in
          guard let self else { return }
          let destination = source === self ? self.saved : self
          if destination.displayMode != source.displayMode {
            destination.displayMode = source.displayMode
          }
        })
      for name in [NSToolbar.willAddItemNotification, NSToolbar.didRemoveItemNotification] {
        NotificationCenter.default.addObserver(
          self, selector: #selector(changed(_:)), name: name, object: bar)
      }
    }
  }

  @objc private func changed(_ note: Notification) {
    guard !applying, !pending, let from = note.object as? NSToolbar else { return }
    pending = true
    // willAdd precedes insertion. Read the completed drag, including both halves of a move.
    DispatchQueue.main.async { [weak self] in
      guard let self, let owner = self.delegate as? MacToolbarHost else { return }
      self.pending = false
      if from === self { self.saveEdit() }
      self.project(owner)
      if let host = owner.host, let window = host.window, window.toolbar === self,
        let scene = host.snapshot
      {
        installHeaderDefault(window, self, scene)
      }
    }
  }

  // A page can temporarily hide a command. An edit only rearranges the
  // commands offered when the person made it.
  private func saveEdit() {
    applying = true
    defer { applying = false }
    var ids = items.map(\.itemIdentifier).filter { $0.rawValue.hasPrefix("exact.command.") }
    for (index, item) in saved.items.enumerated()
    where !presented.contains(where: { $0.identifier == item.itemIdentifier.rawValue }) {
      ids.insert(item.itemIdentifier, at: min(index, ids.count))
    }
    reconcile(saved, ids)
  }

  func project(_ owner: MacToolbarHost) {
    // The queued edit calls this again with the latest page and command state.
    guard !applying, !pending else { return }
    applying = true
    defer { applying = false }
    for spec in owner.items where !spec.isCommand && !presented.contains(spec) {
      if let index = items.firstIndex(where: { $0.itemIdentifier.rawValue == spec.identifier }) {
        removeItem(at: index)
      }
    }
    presented = owner.items
    let commands = saved.items.map(\.itemIdentifier).filter { id in
      presented.contains { $0.isCommand && $0.identifier == id.rawValue }
    }
    reconcile(self, owner.pageItems(commands))
    centeredItemIdentifiers = Set(owner.segments.map(\.itemIdentifier))
  }

  private func reconcile(_ target: NSToolbar, _ ids: [NSToolbarItem.Identifier]) {
    for (index, item) in target.items.enumerated().reversed()
    where !ids.contains(item.itemIdentifier) {
      target.removeItem(at: index)
    }
    for (index, id) in ids.enumerated() {
      if let old = target.items.firstIndex(where: { $0.itemIdentifier == id }) {
        if old == index { continue }
        target.removeItem(at: old)
      }
      target.insertItem(withItemIdentifier: id, at: index)
    }
  }
}

extension MacToolbarHost {
  // AppKit toggles before dispatch. Only a change in the scene can release the button.
  @objc fileprivate func pressSelected(_ button: NSButton) {
    button.state = .on
    handleItem(button)
  }

  func toolbarImmovableItemIdentifiers(_ toolbar: NSToolbar) -> Set<NSToolbarItem.Identifier> {
    Set(toolbar.items.map(\.itemIdentifier).filter { !$0.rawValue.hasPrefix("exact.command.") })
  }

  /// The commands among the controls of the sidebar and the page.
  fileprivate func pageItems(_ commands: [NSToolbarItem.Identifier]) -> [NSToolbarItem.Identifier] {
    (macSidebarItems(self) ?? []) + (showBackButton ? [Self.backId] : []) + commands
      + identifiers.filter { !$0.rawValue.hasPrefix("exact.command.") }
  }

  var savedToolbar: NSToolbar { (toolbar as? MacPageToolbar)?.saved ?? toolbar }

  @MainActor func projectPage(_ window: NSWindow) {
    guard toolbar.allowsUserCustomization else { return }
    if let page = toolbar as? MacPageToolbar {
      page.project(self)
    } else if showBackButton || searchItem != nil || !segments.isEmpty
      || macSidebarItems(self) != nil
      || items.contains(where: { !$0.isCommand })
      || (toolbar as? MacSavedToolbar)?.defaults.count != items.count
    {
      let page = MacPageToolbar(self)
      toolbar = page
      if window.toolbar === page.saved { showMacToolbar(window, page, true) }
      page.project(self)
      page.connect()
    }
  }
}

@MainActor func macProjectSidebar(_ owner: MacToolbarHost, _ window: NSWindow) -> Bool {
  guard owner.toolbar.allowsUserCustomization else { return false }
  // A tracking separator needs a window when AppKit registers it.
  if window.toolbar == nil && macSidebarItems(owner) != nil {
    showMacToolbar(window, owner.toolbar, true)
  }
  owner.projectPage(window)
  return true
}
