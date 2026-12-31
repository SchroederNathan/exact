import AppKit

// AppKit caches the default row size. Observe its preference so an open window
// receives the new value even before another table is created.
extension UserDefaults {
  @objc fileprivate dynamic var NSTableViewDefaultSizeMode: Int {
    integer(forKey: "NSTableViewDefaultSizeMode")
  }
}

@MainActor private func sampleSidebarSize(_ view: NSView, _ reading: inout SchemeReading) {
  guard let host = view as? SessionView else { return }
  reading.display |= host.sidebarLists.sizeBits(host)
}

/// Each expanded split selects the link to the first page of its detail stack.
@MainActor final class MacSidebarLists {
  private var sizeObservation: NSKeyValueObservation?
  private(set) var sampledSize: UInt32 = 0
  /// The size of the rows in the scene. A worker can still publish scenes at an older size.
  private var shownSize: UInt32 = 0

  fileprivate func sizeBits(_ host: SessionView) -> UInt32 {
    let defaults = UserDefaults.standard
    if sizeObservation == nil {
      sizeObservation = defaults.observe(\.NSTableViewDefaultSizeMode) { [weak host] _, _ in
        DispatchQueue.main.async {
          guard let host, !host.retired else { return }
          host.needsLayout = true
        }
      }
    }
    switch NSTableView.RowSizeStyle(rawValue: defaults.NSTableViewDefaultSizeMode) {
    case .small: sampledSize = 1 << 27
    case .large: sampledSize = 1 << 29
    default: sampledSize = 0
    }
    return sampledSize
  }

  private var lists: Set<UInt32> = []
  private var columns: [UInt32: MacSidebarColumn] = [:]

  private var edges: (title: NSLayoutConstraint, full: NSLayoutConstraint)?
  private var trackingChanged = false

  func track(_ view: NSView, in page: NSView) -> NSLayoutConstraint {
    let title = view.bottomAnchor.constraint(equalTo: page.safeAreaLayoutGuide.topAnchor)
    if #available(macOS 26, *) {
      edges = (title, view.bottomAnchor.constraint(equalTo: page.bottomAnchor))
      trackingChanged = true
    }
    return title
  }

  func untrack() {
    edges = nil
    trackingChanged = true
  }

  /// The route container can still be empty while AppKit installs the toolbar.
  func routeFrame(_ host: SessionView, _ pane: ExactSceneEntry, _ view: NSView, in page: NSView)
    -> CGRect
  {
    guard view.bounds.isEmpty, let scene = host.snapshot else {
      return view.convert(view.bounds, to: page)
    }
    let primary = host.placement(pane.node, in: scene)
    return primary.parent.convert(primary.frame, to: page)
  }

  /// A page can be one row tall, and the route root can include a tab strip below the split.
  /// Measure the container that lays out the columns.
  private func fillsWindow(_ host: SessionView, _ scene: Snapshot, _ entry: ExactSceneEntry) -> Bool
  {
    guard edges != nil, entry.column == 0, let parent = UInt32(exactly: scene.parent(entry.node))
    else { return false }
    let split = host.placement(parent, in: scene)
    // At fractional page zoom the scene and AppKit can round the same edge differently.
    func snapped(_ rect: CGRect) -> CGRect { split.grid.snapRect(rect, origin: rect.origin) }
    return snapped(split.parent.convert(split.frame, to: host)) == snapped(host.bounds)
  }

  func clear() {
    sizeObservation = nil
    untrack()
    for column in columns.values { column.clear() }
    columns.removeAll()
    lists.removeAll()
  }

  private func filledCount(_ scene: Snapshot, _ id: UInt32, _ paint: ExactScenePaint?) -> Bool {
    // A system colour stores its role above a zero alpha byte.
    guard let paint, paint.background_light | paint.background_dark != 0,
      let site: ExactSceneSite = scene.row(id, .site)
    else { return false }
    return site.grouped_edges & (1 << 11) != 0 && site.grouped_edges & 256 == 0
  }

  func windowFocusChanged(_ host: SessionView) {
    updateFocus()
    guard let scene = host.snapshot else { return }
    for list in columns.keys { refreshSidebarInk(host, scene, list) }
  }

  private func refreshSidebarInk(_ host: SessionView, _ scene: Snapshot, _ list: UInt32) {
    let ids = scene.subtree([list]).filter { id in
      filledCount(scene, id, scene.row(id, .paint)) || macPreferredSymbol(scene, id)
    }
    if !ids.isEmpty { host.refreshAppearances(in: ids) }
  }

  func countColours(
    _ host: SessionView, _ scene: Snapshot, _ id: UInt32, _ ink: inout (UInt32, UInt32)?,
    _ paint: inout ExactScenePaint?
  ) {
    guard !host.isWindowKey, filledCount(scene, id, paint) else { return }
    var parent = UInt32(exactly: scene.parent(id))
    while let node = parent {
      if columns[node] != nil {
        break
      }
      parent = UInt32(exactly: scene.parent(node))
    }
    guard parent != nil else { return }
    // Inactive sidebar badges use secondary digits on a faint neutral fill.
    ink = (0x0000_0099, 0xFFFF_FF99)
    paint?.background_light = 0x0000_0010
    paint?.background_dark = 0xFFFF_FF18
  }

  func updateFocus(_ focused: UInt32? = nil) {
    for (id, column) in columns { column.updateFocus(id == focused) }
  }

  func column(_ scroll: UInt32) -> MacSidebarColumn? { columns[scroll] }

  /// The list takes the focus for these rows, as a table does.
  func holds(_ row: UInt32) -> Bool { columns.values.contains { $0.rows.contains(row) } }

  func sync(_ host: SessionView, _ scene: Snapshot, _ revision: Revision, _ touched: Set<UInt32>) {
    if revision.header.whole != 0 { lists.removeAll() }
    for site in revision.sites where site.grouped_edges & (1 << 13) != 0 {
      lists.insert(site.node)
    }
    let size = macSidebarSceneSize(host)
    let resized = size != shownSize
    shownSize = size
    guard !lists.isEmpty || !columns.isEmpty else { return }
    let tables = [SceneTable.entry, .href, .chrome].reduce(UInt64(0)) { $0 | 1 << $1.rawValue }
    let changed =
      trackingChanged || revision.header.whole != 0 || revision.header.tables & tables != 0
      || !revision.route_sources.isEmpty || !revision.removals.isEmpty
    trackingChanged = false
    var pending: [MacSidebarColumn] = []
    for list in lists.union(columns.keys) {
      guard changed || touches(scene, list, touched) else {
        if let column = columns[list], let detail = column.visibleDetail,
          touches(scene, detail, touched)
        {
          pending.append(column)
        }
        continue
      }
      if scene.node(list) == nil { lists.remove(list) }
      let shown = lists.contains(list) ? pane(host, scene, list) : nil
      guard let (entry, detail, visible) = shown, let page = host.views[entry.node],
        let scroll = host.views[list] as? SceneScrollView
      else {
        if let column = columns.removeValue(forKey: list) {
          column.clear()
          if !host.isWindowKey && lists.contains(list) { refreshSidebarInk(host, scene, list) }
          host.keyViewLoopDirty = true
        }
        continue
      }
      let entering = columns[list] == nil
      let column = columns[list] ?? MacSidebarColumn()
      columns[list] = column
      if entering && !host.isWindowKey { refreshSidebarInk(host, scene, list) }
      column.visibleDetail = visible
      column.display(
        host, scene, page, scroll, detail, full: fillsWindow(host, scene, entry), resized: resized)
      pending.append(column)
    }
    // The next column may itself be a sidebar. Its rows must share one key view first.
    for column in pending { column.linkDetail(host, scene) }
    guard let edges else { return }
    let full = columns.values.contains { $0.inWindow }
    if edges.full.isActive != full {
      (full ? edges.title : edges.full).isActive = false
      (full ? edges.full : edges.title).isActive = true
    }
  }

  private func touches(_ scene: Snapshot, _ list: UInt32, _ touched: Set<UInt32>) -> Bool {
    func above(_ id: UInt32) -> some Sequence<UInt32> {
      sequence(first: id) { UInt32(exactly: scene.parent($0)) }
    }
    return above(list).contains(where: touched.contains)
      || touched.contains { above($0).contains(list) }
  }

  /// The page that holds the list and the first page beside it.
  private func pane(_ host: SessionView, _ scene: Snapshot, _ list: UInt32) -> (
    ExactSceneEntry, ExactSceneEntry, UInt32?
  )? {
    let entries = scene.entries
    let above = Set(sequence(first: list) { UInt32(exactly: scene.parent($0)) })
    guard
      let entry = entries.first(where: {
        $0.modal_group == 0 && $0.column < 2 && above.contains($0.node)
          && host.routeRoots.visible.contains($0.node)
      }),
      let chrome: ExactSceneChrome = scene.row(entry.node, .chrome), chrome.scroll == list
    else { return nil }
    // Retained visits in another tab can have the same outlet, column and order.
    let pages = entries.lazy.filter {
      $0.modal_group == 0 && $0.outlet == entry.outlet && $0.column == entry.column + 1
        && entryPresentedStack($0) == entryPresentedStack(entry)
    }
    guard let detail = pages.min(by: { $0.stackOrder < $1.stackOrder }) else { return nil }
    // The first visit selects the row, but a push replaces the accessible page.
    return (entry, detail, pages.first { host.routeRoots.visible.contains($0.node) }?.node)
  }
}

@MainActor func clearMacSidebarLink(_ box: SceneBoxView) {
  guard let peer = box.accessibilityLinkedUIElements()?.first as? NSAccessibilityProtocol else {
    return
  }
  peer.setAccessibilityLinkedUIElements(nil)
  box.setAccessibilityLinkedUIElements(nil)
}

@MainActor final class MacSidebarColumn {
  private(set) var rows: [UInt32] = []
  private var selected: UInt32?
  /// The row that a key pressed last. The engine may still owe the revision that selects it.
  private var pressed: (row: UInt32, time: TimeInterval)?
  fileprivate private(set) var inWindow = false
  private var backing: MacSidebarBacking?
  private let plate = MacSidebarPlate(.selection)
  fileprivate var emphasizedRow: UInt32? { plate.isEmphasized ? plate.row?.nodeId : nil }

  private var prefix = ""
  private var typedAt: TimeInterval = 0

  fileprivate func updateFocus(_ focused: Bool) {
    plate.update()
    if !focused { prefix = "" }
  }

  fileprivate var visibleDetail: UInt32?

  private func element(_ view: NSView) -> NSAccessibilityProtocol? {
    // Lists take keys on the document, but expose the scroll view to accessibility.
    let target = (view as? FlippedDocumentView)?.scrollOwner ?? view
    let element: NSAccessibilityProtocol = (target as? NSControl)?.cell ?? target
    return element.isAccessibilityElement() ? element : nil
  }

  fileprivate func linkDetail(_ host: SessionView, _ scene: Snapshot) {
    guard let row = plate.row, let window = row.window, row.isAccessibilityElement(),
      !row.isHiddenOrHasHiddenAncestor, !scene.isAccessibilityHidden(row.nodeId),
      let detail = visibleDetail
    else { return unlink() }
    var stack = [detail]
    while let id = stack.popLast() {
      guard !scene.isAccessibilityHidden(id) else { continue }
      if let key = host.keyView(id, in: scene, owner: window), let control = element(key) {
        guard row.accessibilityLinkedUIElements()?.first as AnyObject? !== control else { return }
        clearMacSidebarLink(row)
        row.setAccessibilityLinkedUIElements([control])
        control.setAccessibilityLinkedUIElements([row])
        return
      }
      stack.append(contentsOf: scene.children(id).reversed())
    }
    unlink()
  }

  private func unlink() {
    if let row = plate.row { clearMacSidebarLink(row) }
  }

  fileprivate func clear() {
    backing?.removeFromSuperview()
    mark(nil, nil)
  }

  fileprivate func display(
    _ host: SessionView, _ scene: Snapshot, _ page: NSView, _ scroll: SceneScrollView,
    _ detail: ExactSceneEntry, full: Bool, resized: Bool
  ) {
    let colour =
      (page as? SceneBoxView)?.paint.map { $0.background_light | $0.background_dark } ?? 0
    let painted = colour != 0 || NativeGradient.current(page) != nil
    inWindow = full && !painted
    if inWindow || painted {
      backing?.removeFromSuperview()
      backing = nil
    } else {
      let backing = backing ?? MacSidebarBacking(.sidebar)
      self.backing = backing
      var bounds = page.bounds
      if bounds.isEmpty, let box = page as? SceneBoxView, let node = scene.node(box.nodeId) {
        bounds.size = node.frame.size
      }
      if backing.frame != bounds { backing.frame = bounds }
      if backing.superview !== page {
        page.addSubview(backing, positioned: .below, relativeTo: nil)
      }
    }
    var destinations: [UInt32] = []
    var selection = SidebarSelection(scene, detail)
    for section in scene.children(scroll.nodeId) {
      for id in scene.subtree([section]) {
        guard let link: ExactSceneHref = scene.row(id, .href), link.external == 0,
          host.views[id] is SceneControlView
        else { continue }
        destinations.append(id)
        selection.consider(scene, id)
      }
    }
    if destinations != rows {
      host.keyViewLoopDirty = true
      rows = destinations
      pressed = nil
    }
    let next = selection.selected
    if next != selected { pressed = nil }
    selected = next
    let row = next.flatMap { host.views[$0] as? SceneControlView }
    // A fixed-height row can move when earlier rows or sections grow.
    if resized, let row, plate.row === row {
      DispatchQueue.main.async { [weak self, weak scroll, weak row] in
        guard let scroll, let row, self?.plate.row === row,
          let target = scroll.sidebarTarget(row)
        else { return }
        scroll.revealPosition(target)
      }
    }
    mark(row, scroll)
  }

  private func mark(_ row: SceneControlView?, _ scroll: SceneScrollView?) {
    if let old = plate.row, old !== row {
      clearMacSidebarLink(old)
      old.setAccessibilitySelected(false)
    }
    guard let row, let card = row.superview else {
      plate.clear()
      plate.removeFromSuperview()
      return
    }
    if !row.isAccessibilitySelected() { row.setAccessibilitySelected(true) }
    plate.follow(row, scroll?.flippedDoc)
    if plate.superview !== card { card.addSubview(plate, positioned: .below, relativeTo: nil) }
    if plate.frame != row.frame { plate.frame = row.frame }
  }

  func typedText(_ event: NSEvent) -> String? {
    guard event.specialKey == nil, event.modifierFlags.isDisjoint(with: [.command, .control]),
      let text = event.characters, !text.isEmpty,
      text.rangeOfCharacter(from: .controlCharacters) == nil
    else { return nil }
    if event.timestamp - typedAt > 1 { prefix = "" }
    if prefix.isEmpty && text.first?.isWhitespace == true { return nil }
    return text
  }

  private func matches(_ scene: Snapshot, _ id: UInt32) -> Bool {
    // The accessible name can include the count or replace the visible title.
    for child in scene.subtree([id]) {
      let title = scene.text(child)
      if title.isEmpty { continue }
      return title.range(
        of: prefix, options: [.anchored, .caseInsensitive, .diacriticInsensitive], locale: .current
      ) != nil
    }
    return false
  }

  func move(_ host: SessionView, event: NSEvent, text: String?) -> NSView? {
    let time = event.timestamp
    let up = event.specialKey == .upArrow
    guard let scene = host.snapshot else { return nil }
    // A refused visit brings no revision. A table would not wait for one either.
    if let last = pressed, time - last.time > 1 { pressed = nil }
    let open = rows.filter { id in
      scene.node(id).map { $0.flags & SceneFlag.disabled == 0 && $0.height > 0 } == true
        && !scene.inert(id)
    }
    let from = pressed?.row ?? selected
    var target = up ? open.last : open.first
    if text == nil { prefix = "" }
    if let text {
      prefix += text
      typedAt = time
      target = open.first { matches(scene, $0) }
    } else if event.modifierFlags.contains(.option) {
      target = up ? open.first : open.last
    } else if let from, let at = open.firstIndex(of: from) {
      let next = at + (up ? -1 : 1)
      target = open.indices.contains(next) ? open[next] : nil
    }
    guard let target, let view = host.views[target] else { return nil }
    if target == from { return text == nil ? nil : view }
    pressed = (target, time)
    _ = host.performAccessiblePress(target)
    return view
  }
}

/// Decoration under the views of the scene, which never takes a click.
class MacSidebarBacking: NSVisualEffectView {
  init(_ material: Material) {
    super.init(frame: .zero)
    self.material = material
    blendingMode = .behindWindow
    state = .followsWindowActiveState
    autoresizingMask = []
    wantsLayer = true
    layer?.zPosition = -1
    setAccessibilityElement(false)
  }

  required init?(coder: NSCoder) { nil }

  // The page can grow from zero after the backing already has its scene size.
  override func resize(withOldSuperviewSize oldSize: NSSize) {
    if material == .sidebar, let page = superview, frame != page.bounds { frame = page.bounds }
  }

  override func hitTest(_ point: NSPoint) -> NSView? { nil }
}

/// AppKit's selection in a source list. It has the accent colour while its list has the keys.
private final class MacSidebarPlate: MacSidebarBacking {
  private weak var target: SceneControlView?
  private var incarnation: UInt64 = 0
  private weak var list: NSView?

  // A recycled view can belong to its next row before the sidebar receives the revision.
  var row: SceneControlView? { target?.incarnation == incarnation ? target : nil }

  override init(_ material: Material) {
    super.init(material)
    // The radius of a selected row in a source list (macOS 27.3).
    if #available(macOS 26.0, *) { layer?.cornerRadius = 8 } else { layer?.cornerRadius = 5 }
    layer?.masksToBounds = true
  }

  required init?(coder: NSCoder) { nil }

  func follow(_ next: SceneControlView, _ list: NSView?) {
    if next !== row {
      clear()
      target = next
      incarnation = next.incarnation
    }
    self.list = list
    update()
  }

  func clear() {
    emphasize(false)
    target = nil
    list = nil
  }

  func update() {
    guard let row, let list, let host = row.enclosingSessionView() else { return emphasize(false) }
    emphasize(host.isWindowKey && host.window?.firstResponder === list)
  }

  private func emphasize(_ keys: Bool) {
    let changed = keys != isEmphasized
    if changed {
      isEmphasized = keys
      state = keys ? .active : .followsWindowActiveState
    }
    // A revision can change the authored scheme while the same row keeps the accent.
    guard let row, let host = row.enclosingSessionView(), let scene = host.snapshot else { return }
    let desired = keys ? NSAppearance(named: .darkAqua) : macAuthoredAppearance(scene, row.nodeId)
    if row.appearance?.name != desired?.name {
      row.appearance = desired
    } else if !changed {
      return
    }
    if !host.retired && host.views[row.nodeId] === row {
      host.refreshAppearances(in: scene.subtree([row.nodeId]))
    }
  }
}

@inline(__always) private func macPreferredSymbol<T>(_: T, _: UInt32) -> Bool { false }

@MainActor func macSidebarInk(
  _ lists: MacSidebarLists, _ key: Bool, _ scene: Snapshot, _ id: UInt32
) -> NSColor? {
  let ancestors = sequence(first: id) { UInt32(exactly: scene.parent($0)) }
  for node in ancestors {
    guard let column = lists.column(node) else { continue }
    if !key { return .disabledControlTextColor }
    if let row = column.emphasizedRow, ancestors.contains(row) { return .white }
    break
  }
  return nil
}

@inline(__always) func isMacSidebarBacking(_ view: NSView) -> Bool { view is MacSidebarBacking }

@MainActor func syncMacSidebarFocus(_ window: ExactWindow) {
  window.sessionView?.sidebarLists.updateFocus(macListKeyNode(window.firstResponder))
}
