import UIKit

/// A list owns the menu. Its mounted rows own the interactions so that a hold
/// captures one row's identity and a recycled view invalidates the opening.
@MainActor func menuOwner(_: SessionView, _ scene: Snapshot, _ id: UInt32) -> UInt32? {
  guard let node = scene.node(id), node.flags & SceneFlag.nativeContextMenu != 0 else {
    return id
  }
  if node.kind == SceneKind.scroll.rawValue && scene.role(id) == .list { return nil }
  guard let wrapper = UInt32(exactly: scene.parent(id)),
    let list = UInt32(exactly: scene.parent(wrapper)), scene.role(list) == .list,
    let _: ExactSceneContextMenu = scene.row(list, .contextmenu)
  else { return id }
  return list
}

typealias ListElement = NSObject

@MainActor func listAction(_ name: String, _ run: @escaping @MainActor () -> Bool) -> ElementAction
{
  ElementAction(name: name) { _ in run() }
}

@MainActor func listPresentation(_ host: SessionView) -> UInt64 { host.dialogues.nextSeq }

@MainActor func listModal(_ host: SessionView) -> UInt32? { host.dialogues.frontDialog }

@MainActor func listCoverage(_ host: SessionView) -> Set<UInt32>? { coveredControllerRoots(host) }

@MainActor func listElementCreated(_ host: SessionView, _ scene: Snapshot, _ id: UInt32) {
  ListActionRows.held(host)?.created(id, in: scene)
}

@MainActor func listRowAvailable(_ host: SessionView, _ scene: Snapshot, _ id: UInt32) -> Bool {
  let path = sequence(first: id) { UInt32(exactly: scene.parent($0)) }
  let dialog = path.first { host.dialogues.row($0) != nil }
  return host.dialogues.hearsShortcuts(dialog)
    && scene.node(id).map { $0.flags & SceneFlag.disabled == 0 } == true
    && host.accessReachable(id, in: scene, covered: coveredControllerRoots(host), within: dialog)
}

@MainActor func listButtons(_ host: SessionView, _ scene: Snapshot, _ menu: UInt32) -> [(
  ExactSceneNode, String
)] {
  menuRows(scene, menu).compactMap { child, parent, _ in
    guard let child, takesListKeys(scene, child), !hiddenListAction(scene, child),
      let button = scene.node(child),
      (scene.row(child, .invocation) as ExactSceneInvocation?).map({ $0.command == 1 }) != false,
      let part: ExactSceneDialogPart = scene.row(child, .dialogpart),
      part.owner == menu, part.part == 4 || part.part == 6,
      button.flags & SceneFlag.disabled == 0,
      (button.flags | (scene.node(menu)?.flags ?? 0) | (scene.node(parent)?.flags ?? 0))
        & SceneFlag.authoredInert == 0,
      scene.acceptsTarget(child, generation: button.generation)
    else { return nil }
    let (title, subtitle, label) = menuItemLabels(scene, child)
    let alt = menuSymbol(host, scene, child, render: false).alternative
    return (button, label.isEmpty ? menuName(alt, title, subtitle) : label)
  }
}

@MainActor func listElements(_ host: SessionView, _ scene: Snapshot, _ row: UInt32) -> [NSObject] {
  host.worked("list-action-row", row)
  return scene.subtree([row]).compactMap { id -> NSObject? in
    guard let element: NSObject = host.views[id] ?? host.accessObjects[id]?.1,
      element.isAccessibilityElement, !element.accessibilityElementsHidden
    else { return nil }
    return element
  }
}

@MainActor func suggestListRow(_ host: SessionView, _ scene: Snapshot, _ row: UInt32) {
  _ = host.accessibleContent(row)
  if let element = listElements(host, scene, row).first {
    UIAccessibility.post(notification: .layoutChanged, argument: element)
  }
}

@MainActor func pressListAction(
  _ host: SessionView, _ scene: Snapshot, _ row: UInt32, _ button: UInt32
) -> Bool {
  guard host.acknowledgement == nil, host.postedRuns == 0, let source = scene.nativeTarget(row),
    let generation = scene.node(button)?.generation,
    host.postNativeInput(source, .contextmenu)
  else { return false }
  let revision = scene.header
  func activate(_ host: SessionView) -> Bool {
    guard let current = host.snapshot, current.header.session == revision.session,
      current.header.generation == revision.generation,
      current.node(button)?.generation == generation, let target = current.nativeTarget(button)
    else { return false }
    // Another input in the capture turn can withdraw the action before
    // UIKit presents its dialog.
    if current.header.revision != revision.revision {
      guard let part: ExactSceneDialogPart = current.row(button, .dialogpart),
        listButtons(host, current, part.owner).contains(where: { $0.0.node == button })
      else { return false }
    }
    if host.dialogues.activate(button, from: row) {
      // A refused presentation can leave both the scene and the dialog stack unchanged.
      listDialogChanged(host)
      return true
    }
    guard host.postNativeInput(target, .activate) else { return false }
    host.runPosted(shown: true, activation: true) { _ in listDialogChanged(host) }
    return true
  }
  var accepted = false
  host.runPosted(shown: true, immediately: true) { delivered in
    guard delivered else { return }
    // Binding the opening keys can publish a frame. Its acknowledgement must
    // precede the press or it can retire the action before its alert arrives.
    if host.acknowledgement != nil, let actions = ListActionRows.held(host) {
      actions.afterCapture = activate
      accepted = true
    } else {
      accepted = activate(host)
    }
  }
  return accepted
}

@MainActor func settleListAction(_ host: SessionView, _ accepted: Bool = true) {
  guard accepted else {
    ListActionRows.held(host)?.cancel()
    return
  }
  guard host.acknowledgement == nil, host.postedRuns == 0, !host.dialogues.hasPendingShow else {
    return
  }
  guard let actions = ListActionRows.held(host) else { return }
  if let activate = actions.afterCapture {
    actions.afterCapture = nil
    if !activate(host) { actions.cancel() }
    return
  }
  actions.settle(host)
}

@MainActor func refreshListActions(_ host: SessionView, _ revision: Revision?) {
  ListActionRows.refresh(host, revision)
}

func hiddenListAction(_ scene: Snapshot, _ id: UInt32) -> Bool {
  sequence(first: id, next: { UInt32(exactly: scene.parent($0)) }).contains {
    let role: ExactSceneAuthored? = scene.row($0, .authored)
    return (role?.state ?? 0) & SceneState.hidden != 0
  }
}

@MainActor func listDialogChanged(_ host: SessionView) {
  guard ListActionRows.held(host)?.waiting == true else { return }
  DispatchQueue.main.async { [weak host] in
    if let host { settleListAction(host) }
  }
}
