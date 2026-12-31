@MainActor func appSearchField(_ host: SessionView, _ id: UInt32) -> NSTextField? {
  guard !host.retired, !host.routeSheets.transitioning,
    let window = macInputWindow(host), let scene = host.snapshot,
    let item = window.toolbar?.items.last as? NSSearchToolbarItem,
    let field = item.searchField as? MacHeaderSearch, field.nodeId == id,
    field.owner === host, field.isEnabled,
    scene.acceptsTarget(id, generation: field.generation)
  else { return nil }
  return field
}

@MainActor func focusAppSearchField(_ host: SessionView, _ id: UInt32, _ notifyEngine: Bool)
  -> Bool?
{
  guard let field = appSearchField(host, id) as? MacHeaderSearch,
    let item = macInputWindow(host)?.toolbar?.items.last as? NSSearchToolbarItem
  else { return nil }
  // At compact widths the item starts as a button. AppKit expands it and owns focus.
  if host.activeFocusedMacNodeId() != id { item.beginSearchInteraction() }
  guard field.host === host, host.activeFocusedMacNodeId() == id else {
    return false
  }
  // The toolbar can install the shared editor before the field's editing delegate is called.
  field.watchChoices()
  if notifyEngine { host.deliverFieldFocus(nodeId: id, focused: true) }
  return true
}

@MainActor func macToolbarSearch(
  _ host: SessionView, _ scene: Snapshot, _ window: NSWindow, _ toolbar: MacToolbarHost,
  _ routes: Set<UInt32>, _ actions: [MacToolbarHost.Action]
) -> NSToolbarItem? {
  // Prefer the active page. A visible sidebar can supply search when the detail only supplies Back.
  let current = toolbar.searchItem as? NSSearchToolbarItem
  let previous = current?.searchField as? MacHeaderSearch
  let action =
    actions.first { $0.field && routes.contains($0.route) }
    ?? actions.first { action in
      action.field && window === host.window && host.routeRoots.visible.contains(action.route)
        && scene.entries.contains { $0.node == action.route && $0.modal_group == 0 }
    }
  guard let spec = action?.item, let node = scene.node(spec.nodeId) else {
    previous?.retireFocus(detaching: true)
    return nil
  }
  let identifier = NSToolbarItem.Identifier(spec.identifier)
  let item: NSSearchToolbarItem
  let field: MacHeaderSearch
  if let current, current.itemIdentifier == identifier, let previous,
    previous.generation == node.generation, matchesMacSearch(previous, scene, spec.nodeId)
  {
    item = current
    field = previous
  } else {
    previous?.retireFocus(detaching: true)
    item = NSSearchToolbarItem(itemIdentifier: identifier)
    field = makeMacSearch(host, node, scene)
    item.searchField = field
  }
  let hints = snapshotFieldHints(scene, spec.nodeId)
  field.fieldHints = hints
  let label = spec.title.isEmpty ? hints?.placeholder ?? "" : spec.title
  if item.label != label {
    item.label = label
    field.setAccessibilityLabel(label)
  }
  if field.placeholderString != hints?.placeholder {
    field.placeholderString = hints?.placeholder
  }
  let flags = node.flags
  let policy = flags & SceneFlag.fieldPolicy != 0
  let enabled = spec.enabled && appOpenDialogsCount(host) == 0
  let editable = enabled && macFieldAllowsEditing(flags)
  if field.isEnabled != enabled {
    field.isEnabled = enabled
    if !enabled { field.retireFocus() }
  }
  field.changeEditable(editable)
  field.changeOnly = policy && flags & SceneFlag.fieldInput == 0
  if macFieldHasValue(flags), macFieldSettled(host, node) {
    field.applyControlledValue(scene.text(spec.nodeId))
  }
  applySearchTokens(field, scene)
  paintMacLine(field, owner: host)
  return item
}
