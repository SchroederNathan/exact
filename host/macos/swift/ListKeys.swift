import AppKit

// The list itself uses the row bit to enable Delete.
@MainActor func macSelectionRow(_ scene: Snapshot, _ id: UInt32) -> Bool {
  selectionState(scene, id) & (macBoundListMask | macBoundRowMask) == macBoundRowMask
}

/// Linked only with a list that has `bind=` or is a sidebar. A click on a row gives its list the
/// keys, as in AppKit's table, unless the row leaves the focus where it is.
@MainActor func focusMacList(_ row: SceneControlView) {
  guard let host = row.enclosingSessionView(), let scene = host.snapshot, let window = row.window,
    macSelectionRow(scene, row.nodeId) || host.sidebarLists.holds(row.nodeId),
    !macRetainsFocus(scene, row.nodeId)
  else { return }
  let owners = sequence(first: row as NSView, next: \.superview)
  guard let list = owners.lazy.compactMap(macListKeyView).first, window.firstResponder !== list
  else { return }
  window.makeFirstResponder(list)
}

/// Rows start or stop offering selection, so their list joins the Tab stops or leaves them.
@MainActor func macListStopsChanged(_ revision: Revision, _ before: Snapshot) -> Bool {
  // On the list itself the bit says that its Delete has a row.
  revision.roles.contains {
    $0.state & macBoundListMask == 0
      && (($0.state ^ selectionState(before, $0.node)) & macBoundRowMask) != 0
  }
    || revision.removals.contains {
      $0.table == SceneTable.authored.rawValue
        && selectionState(before, UInt32(truncatingIfNeeded: $0.key)) & macBoundRowMask != 0
    }
}

/// `NSScrollView` hands the focus to its document view, so a list is a Tab stop as that view.
@MainActor func macListKeyView(_ view: NSView) -> NSView? {
  let document = view as? FlippedDocumentView ?? (view as? SceneScrollView)?.flippedDoc
  return document?.acceptsFirstResponder == true ? document : nil
}

/// A list keeps the focus when the app ends selecting. Tab goes on from its place in the page.
@MainActor func macListTabOrigin(_ view: NSView) -> UInt32? {
  (view as? FlippedDocumentView)?.scrollOwner?.nodeId
}

/// A list that has the focus. Its own `keydown` hears a key before one around it.
@MainActor func macListKeyNode(_ focused: NSResponder?) -> UInt32? {
  guard let document = focused as? FlippedDocumentView, document.selects else { return nil }
  return document.scrollOwner?.nodeId
}

@MainActor private func selectionState(_ scene: Snapshot, _ id: UInt32) -> UInt32 {
  let authored: ExactSceneAuthored? = scene.row(id, .authored)
  return authored?.state ?? 0
}

extension SceneScrollView {
  /// AppKit focuses a document that is pressed. The space below the last row, and all of an empty
  /// list, belongs to the clip view, which leaves the focus where it is.
  override func mouseDown(with event: NSEvent) {
    let below = !flippedDoc.bounds.contains(flippedDoc.convert(event.locationInWindow, from: nil))
    if below, flippedDoc.bound || flippedDoc.hearsPaste { window?.makeFirstResponder(flippedDoc) }
    super.mouseDown(with: event)
  }
}

extension FlippedDocumentView {
  fileprivate var selects: Bool { sidebar != nil || bound }

  private var sidebar: MacSidebarColumn? {
    guard let scroll = scrollOwner else { return nil }
    return scroll.host?.sidebarLists.column(scroll.nodeId).flatMap { $0.rows.isEmpty ? nil : $0 }
  }

  // Without a selection in the state its rows do not offer one, and the list has no keys.
  fileprivate var bound: Bool {
    guard let scroll = scrollOwner, let scene = scroll.host?.snapshot,
      selectionState(scene, scroll.nodeId) & macBoundListMask != 0
    else { return false }
    return scene.children(scroll.nodeId).contains { child in
      ([child] + scene.children(child)).contains {
        macSelectionRow(scene, $0)
      }
    }
  }

  override var acceptsFirstResponder: Bool { selects || hearsPaste }

  /// The list has `delete=` and a selection.
  private var deletes: Bool {
    guard bound, let scroll = scrollOwner, let scene = scroll.host?.snapshot else { return false }
    return selectionState(scene, scroll.nodeId) & macBoundRowMask != 0
  }

  // Edit > Select All and Edit > Delete look for the first responder that has the method.
  override func responds(to selector: Selector!) -> Bool {
    switch selector {
    case #selector(NSText.paste(_:)): return offersPaste
    case #selector(selectAll(_:)): return bound
    case #selector(NSText.delete(_:)): return deletes
    default: return offersListEdit(selector) ?? super.responds(to: selector)
    }
  }

  override func selectAll(_ sender: Any?) { move(8) }
  @objc func delete(_ sender: Any?) { move(16) }

  override func keyDown(with event: NSEvent) {
    let keys: [NSEvent.SpecialKey] = [.upArrow, .downArrow, .home, .end, .pageUp, .pageDown]
    let key = event.specialKey
    let erases =
      (key == .delete || key == .deleteForward) && deletes
      && event.modifierFlags.isDisjoint(with: [.command, .control, .option])
    let text = window?.firstResponder === self ? sidebar?.typedText(event) : nil
    let opens = macListPrimary && opensSelection(event)
    guard selects, let scroll = scrollOwner, let host = scroll.host,
      erases || key.map(keys.contains) == true || text != nil || opens
    else { return super.keyDown(with: event) }
    // An app's `keydown` hears the key first and can prevent what the list does with it.
    if host.editorData.delivered !== event, host.dispatchMacKeyEvent(event, defaultOf: self) {
      return
    }
    if opens {
      if !event.isARepeat { move(32) }
      return
    }
    let clip = scroll.contentView
    let (at, end) = (clip.scrollPosition, clip.scrollRange.height)
    let page = max(1, clip.bounds.height - scroll.verticalPageScroll)
    func show(_ y: CGFloat) {
      let target = min(end, max(0, y))
      guard target != at.y else { return }
      MacScrollDrag.arm(scroll)
      MacScrollDrag.moved(scroll)
      scroll.revealPosition(CGPoint(x: at.x, y: target))
      MacScrollDrag.finish(scroll)
    }
    switch key {
    // A key that stays down deletes once.
    case .delete, .deleteForward: if !event.isARepeat { delete(nil) }
    case .home: show(0)
    case .end: show(end)
    case .pageUp: show(at.y - page)
    case .pageDown: show(at.y + page)
    default:
      // The bits of `keys` in the engine's `selection.rs`.
      let flags = event.modifierFlags
      if let sidebar {
        guard let row = sidebar.move(host, event: event, text: text) else { return }
        if let target = scroll.sidebarTarget(row) { show(target.y) }
        return
      }
      move(
        (key == .upArrow ? 1 : 0) | (flags.contains(.shift) ? 2 : 0)
          | (flags.contains(.option) ? 4 : 0))
    }
  }

  private func opensSelection(_ event: NSEvent) -> Bool {
    guard event.keyCode == 36 || event.keyCode == 76,
      event.modifierFlags.isDisjoint(with: [.command, .control, .option, .shift]),
      let scroll = scrollOwner, let node = scroll.host?.snapshot?.node(scroll.nodeId)
    else { return false }
    return node.flags & (SceneFlag.pressable | SceneFlag.disabled) == SceneFlag.pressable
  }

  private func move(_ key: Int) {
    guard let scroll = scrollOwner, let host = scroll.host, let session = host.session else {
      return
    }
    host.flushPendingFocusOut()
    guard let scene = host.snapshot, let node = scene.node(scroll.nodeId) else { return }
    let target = ExactSceneTarget(
      revision: scene.header.revision, node: node.node, generation: node.generation)
    let kind = SceneNativeEvent.controlchange.rawValue
    if postAppNativeEvent(session, target, kind, String(key), scene) || !macCoreOffMain {
      host.take()
    }
  }
}

extension SceneScrollView {
  func sidebarTarget(_ row: NSView) -> CGPoint? {
    let clip = contentView
    let frame = row.convert(row.bounds, to: clip)
    let top = clip.bounds.minY + clip.contentInsets.top
    let bottom = clip.bounds.maxY - clip.contentInsets.bottom
    let delta = frame.minY < top ? frame.minY - top : max(0, frame.maxY - bottom)
    let at = clip.scrollPosition
    let target = min(clip.scrollRange.height, max(0, at.y + delta))
    return target == at.y ? nil : CGPoint(x: at.x, y: target)
  }
}
