import AppKit

// A text that the uniform renderer draws gets a view only for what asks for one: assistive
// technology that reads the window, a press that can start a selection, a list that keeps its
// reading position, or a command with that text (LLP 1172.023.007 D11).

/// The tables that say how a text looks and what it says. What offers details, actions or a language
/// to assistive technology is offered again with the views.
private let plainTables: UInt64 = [
  SceneTable.text, .label, .authored, .font, .site, .paint, .paintorder, .textcolour, .cliprect,
  .heading, .textstyle, .glyphlines, .lineargradient, .borderpattern, .fieldinsets,
].reduce(0) { $0 | 1 << $1.rawValue }

extension Snapshot {
  fileprivate func pathUp(_ id: UInt32) -> some Sequence<UInt32> {
    sequence(first: id) { UInt32(exactly: self.parent($0)) }
  }
}

extension Snapshot {
  /// The text that has the lines in which a text stands: itself, or the one that it is a span of.
  fileprivate func paragraph(_ id: UInt32) -> UInt32 {
    var id = id
    while let up = UInt32(exactly: parent(id)), node(up)?.kind == SceneKind.text.rawValue {
      id = up
    }
    return id
  }

  /// Whether a text has only its look and its words, with links in it if `links` is not nil.
  /// Sets `links` when it has one.
  fileprivate func isPlainText(_ id: UInt32, isSpan: Bool = false, links: inout Bool?) -> Bool {
    guard let node = node(id), node.kind == SceneKind.text.rawValue,
      exact_snapshot_node_table_mask(raw, id, ~plainTables) == 0
    else { return false }
    let active = node.flags & (SceneFlag.pressable | SceneFlag.focusable)
    if active != 0 {
      guard isSpan, links != nil, role(id) == .link else { return false }
      links = true
    }
    guard node.flags & ~(SceneFlag.layoutRtl | SceneFlag.authoredInert | active) == 0
    else { return false }
    return withChildren(id) {
      for child in $0 where !isPlainText(child, isSpan: true, links: &links) { return false }
      return true
    }
  }
}

/// Whether the renderer draws a text and nothing has asked for its view. A text and its spans have
/// views together or not at all.
@MainActor func macDrawsTextAlone(
  _ host: SessionView, _ scene: Snapshot, _ node: ExactSceneNode
) -> Bool {
  guard node.kind == SceneKind.text.rawValue, !host.textMounts.all else { return false }
  let id = scene.paragraph(node.node)
  guard !host.textMounts.nodes.contains(id) else { return false }
  if let known = host.textMounts.alone[id] { return known }
  var links: Bool? = host.textMounts.stops ? nil : false
  let alone =
    hasGlyphLinesRow(scene, id) && scene.isPlainText(id, links: &links) && !isInDialog(scene, id)
  host.textMounts.alone[id] = alone
  if alone, links == true {
    host.textMounts.linked.insert(id)
  } else {
    host.textMounts.linked.remove(id)
  }
  return alone
}

@MainActor private func isInDialog(_ scene: Snapshot, _ id: UInt32) -> Bool {
  // AppKit asks the window of a dialog or a sheet for its elements without asking the app's window.
  let modal = scene.entries.filter { $0.presentation != ScenePresentation.push.rawValue }
  guard !modal.isEmpty || scene.hasTable(.dialog) else { return false }
  return scene.pathUp(id).contains { above in
    modal.contains { $0.node == above } || scene.row(above, .dialog) as ExactSceneDialog? != nil
  }
}

/// The tables that say only how a box looks.
private let plainBoxTables: UInt64 = [
  SceneTable.node, .site, .paint, .borderpattern, .lineargradient,
].reduce(0) { $0 | 1 << $1.rawValue }

/// Whether a box in a scroller has only its look, which the renderer draws. AppKit moves each view of
/// the document at every step of a scroll. What the scroller itself holds keeps its view: it is the
/// column, the row that swipes or the header that stays.
@MainActor func macDrawsBoxAlone(
  _ host: SessionView, _ scene: Snapshot, _ node: ExactSceneNode
) -> Bool {
  guard node.kind == SceneKind.box.rawValue, node.flags & ~SceneFlag.layoutRtl == 0,
    exact_snapshot_node_table_mask(scene.raw, node.node, ~plainBoxTables) == 0,
    uniformIsOpen(host), let parent = UInt32(exactly: scene.parent(node.node)),
    scene.node(parent)?.kind != SceneKind.scroll.rawValue
  else { return false }
  return scene.pathUp(parent).contains { scene.node($0)?.kind == SceneKind.scroll.rawValue }
}

/// Adds the texts whose views come or go because one of their spans changed.
@MainActor func addMacParagraphs(
  _ host: SessionView, _ scene: Snapshot, _ changed: inout Set<UInt32>
) {
  for id in Array(changed) {
    guard let node = scene.node(id), node.kind == SceneKind.text.rawValue else { continue }
    let text = scene.paragraph(id)
    guard text != id || scene.firstChild(id) != nil,
      macDrawsTextAlone(host, scene, node) == (host.views[text] != nil)
    else { continue }
    func add(_ id: UInt32) {
      changed.insert(id)
      scene.withChildren(id) { $0.forEach(add) }
    }
    add(text)
  }
}

extension SessionView {
  /// Gives views to texts and to all that stands in their lines, each after what holds it.
  fileprivate func mountParagraphs(_ ids: [UInt32]) {
    guard let scene = snapshot else { return }
    var texts: [UInt32] = []
    var seen = Set<UInt32>()
    func add(_ id: UInt32) {
      guard seen.insert(id).inserted else { return }
      if views[id] == nil { texts.append(id) }
      scene.withChildren(id) { $0.forEach(add) }
    }
    for id in ids { add(scene.paragraph(id)) }
    mountTexts(texts)
  }
}

/// The view of an element, which a text without one gets now.
@MainActor func mountedMacView(_ host: SessionView, _ id: UInt32) -> NSView? {
  if let scene = host.snapshot, host.views[id] == nil, let node = scene.node(id),
    macDrawsTextAlone(host, scene, node)
  {
    host.mountParagraphs([id])
  }
  return host.views[id]
}

/// The view of a text that shows in a part of `clip`.
@MainActor func mountedMacText(
  _ host: SessionView, _ id: UInt32, in clip: NSView, _ port: CGRect
) -> NSView? {
  guard let scene = host.snapshot, let node = scene.node(id), macDrawsTextAlone(host, scene, node)
  else { return nil }
  let place = host.placement(id, in: scene)
  return place.parent.convert(place.frame, to: clip).intersects(port)
    ? mountedMacView(host, id) : nil
}

/// Gives views to the texts under a press. Those of a control leave the press to it.
@MainActor func mountMacTexts(_ host: SessionView, under event: NSEvent) {
  guard let scene = host.snapshot, !host.textMounts.all else { return }
  let under = scene.all.filter { id in
    guard host.views[id] == nil, let node = scene.node(id), macDrawsTextAlone(host, scene, node)
    else { return false }
    let place = host.placement(id, in: scene)
    let at = place.parent.convert(event.locationInWindow, from: nil)
    guard place.frame.contains(at), let window = place.parent.window, event.belongs(to: window),
      !place.parent.isHiddenOrHasHiddenAncestor
    else { return false }
    return !scene.pathUp(id).contains {
      (scene.node($0)?.flags ?? 0) & (SceneFlag.pressable | SceneFlag.disabled)
        == SceneFlag.pressable
    }
  }
  host.mountParagraphs(under)
}

/// Gives views to a text with links when the pointer reaches it. They have the cursor, the drag and
/// the menu of a link. Returns whether it gave any.
@MainActor func mountMacLinks(
  _ host: SessionView, at point: NSPoint, in window: NSWindow?
) -> Bool {
  guard let scene = host.snapshot, !host.textMounts.linked.isEmpty else { return false }
  let texts = drawnLinkTexts(host, scene)
  host.textMounts.linked = Set(texts)
  let under = texts.filter { id in
    let place = host.placement(id, in: scene)
    return place.parent.window === window && !place.parent.isHiddenOrHasHiddenAncestor
      && place.frame.contains(place.parent.convert(point, from: nil))
  }
  host.mountParagraphs(under)
  return !under.isEmpty
}

/// Gives views to all texts with links, from the first use of Tab on.
@MainActor func mountMacStops(_ host: SessionView) {
  guard let scene = host.snapshot, !host.textMounts.stops else { return }
  let texts = drawnLinkTexts(host, scene)
  host.textMounts.stops = true
  host.textMounts.alone = [:]
  host.textMounts.linked = []
  host.mountParagraphs(texts)
}

@MainActor private func drawnLinkTexts(_ host: SessionView, _ scene: Snapshot) -> [UInt32] {
  // Each look can take a text out that has lost its link.
  let texts = host.textMounts.linked
  return texts.filter { id in
    host.views[id] == nil && scene.node(id).map { macDrawsTextAlone(host, scene, $0) } == true
      && host.textMounts.linked.contains(id)
  }
}

/// Gives every text a view, from the first question of assistive technology on.
@MainActor func hearMacReader(_ host: SessionView?) {
  guard let host, let scene = host.snapshot, !host.textMounts.all else { return }
  let texts = scene.all.filter { id in
    host.views[id] == nil && scene.node(id).map { macDrawsTextAlone(host, scene, $0) } == true
  }
  host.mountParagraphs(texts)
  host.textMounts = MacTextMounts(all: true)
}

extension ExactWindow {
  override func accessibilityChildren() -> [Any]? {
    hearMacReader(sessionView)
    return super.accessibilityChildren()
  }

  override func accessibilityHitTest(_ point: NSPoint) -> Any? {
    hearMacReader(sessionView)
    return super.accessibilityHitTest(point)
  }
}

// An app can put the session in a window of its own.
extension SessionView {
  override func accessibilityChildren() -> [Any]? {
    hearMacReader(self)
    return super.accessibilityChildren()
  }

  override func accessibilityHitTest(_ point: NSPoint) -> Any? {
    hearMacReader(self)
    return super.accessibilityHitTest(point)
  }
}
