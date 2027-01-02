import Foundation
import ObjectiveC

/// Prefixes belong to the session and follow the focus only while typing.
@MainActor private final class ChoicePrefix {
  static let key = unsafeBitCast(ChoicePrefix.self, to: UnsafeRawPointer.self)
  var target: FocusStop?
  var text = ""
  var time = 0.0

  static func current(_ host: SessionView) -> ChoicePrefix {
    if let prefix = objc_getAssociatedObject(host, key) as? ChoicePrefix { return prefix }
    let prefix = ChoicePrefix()
    objc_setAssociatedObject(host, key, prefix, .OBJC_ASSOCIATION_RETAIN_NONATOMIC)
    return prefix
  }
}

func choiceLetter(_ text: String) -> Bool {
  guard text.count == 1, let letter = text.first, !letter.isWhitespace,
    let scalar = text.unicodeScalars.first
  else { return false }
  return !CharacterSet.controlCharacters.contains(scalar)
    && !(0xF700...0xF8FF).contains(scalar.value)
}

func choiceHidden(_ scene: Snapshot, _ id: UInt32, _ root: UInt32) -> Bool {
  var at: UInt32? = id
  while let node = at {
    let authored: ExactSceneAuthored? = scene.row(node, .authored)
    if (authored?.state ?? 0) & choiceUnavailable != 0 { return true }
    if node == root { break }
    at = UInt32(exactly: scene.parent(node))
  }
  return false
}

@MainActor func followChoice(_ host: SessionView, _ stop: FocusStop) {
  let prefix = ChoicePrefix.current(host)
  if prefix.target != nil { prefix.target = stop }
}

func choiceList(_ scene: Snapshot, _ root: UInt32) -> Bool {
  guard windowChoices else { return false }
  if scene.choiceWindow(root) { return true }
  // A tree branch can have focus while the list of its children is scrolled away.
  var pending = scene.children(root)
  var found = false
  while let id = pending.popLast() {
    switch scene.role(id) {
    case .grid, .tree, .listbox, .toolbar, .tablist, .radiogroup, .menu, .dialog: continue
    default: break
    }
    let authored: ExactSceneAuthored? = scene.row(id, .authored)
    guard (authored?.state ?? 0) & choiceUnavailable == 0, !scene.displayNone(id),
      let node = scene.node(id), node.flags & (SceneFlag.disabled | SceneFlag.authoredInert) == 0
    else { continue }
    if scene.choiceWindow(id) {
      if found { return false }
      found = true
    } else {
      pending.append(contentsOf: scene.children(id))
    }
  }
  return found
}

@MainActor func choiceMove(
  _ host: SessionView, _ scene: Snapshot, _ group: FocusGroup, _ stop: FocusStop,
  _ key: String, _ time: Double, repeating: Bool, focus: (FocusStop) -> Bool, press: () -> Void
) -> Bool {
  let typing = key.count == 1
  let prefix = ChoicePrefix.current(host)
  if typing {
    let letter = key.lowercased()
    let more = prefix.target == stop && time - prefix.time < 0.7 && prefix.text != letter
    prefix.text = more ? prefix.text + letter : letter
    prefix.time = time
    prefix.target = stop
  } else {
    prefix.target = nil
    prefix.text = ""
  }
  if windowChoices, typing || key == "Home" || key == "End" || key == "PageUp" || key == "PageDown",
    choiceList(scene, group.id)
  {
    let move = typing ? "type \(prefix.text)" : key
    return seekChoice(host, scene, stop, "choice \(move)")
  }
  let ids = group.stops.map(\.id)
  let bytes = Array((typing ? prefix.text : key).utf8)
  let result = exact_apple_choice_key(
    scene.raw, group.id, ids, ids.count, stop.id, bytes, bytes.count, typing)
  if result == -2 {
    if !repeating { press() }
    return true
  }
  guard let id = UInt32(exactly: result), let node = scene.node(id) else { return false }
  let next = FocusStop(id: id, generation: node.generation)
  // A mounted child can be far from the start of a scrolled branch.
  if next == stop || !scene.choiceWindow(group.id), choiceList(scene, group.id) {
    switch key {
    case "ArrowUp", "ArrowDown":
      return seekChoice(host, scene, stop, key == "ArrowDown" ? "choice Next" : "choice Previous")
    case "ArrowLeft", "ArrowRight":
      guard let row: ExactSceneAuthored = scene.row(group.id, .authored) else { return false }
      let forward = (key == "ArrowRight") != (row.value & 1 != 0)
      if scene.role(group.id) != .tree {
        return seekChoice(host, scene, stop, forward ? "choice Next" : "choice Previous")
      }
      if forward, !scene.choiceWindow(group.id) {
        return seekChoice(host, scene, stop, "choice Child")
      }
    default: break
    }
  }
  guard next == stop || focus(next) else { return false }
  if typing { prefix.target = next }
  return true
}

func choiceControlled(_ scene: Snapshot, _ root: UInt32) -> Bool {
  exact_apple_choice_controlled(scene.raw, root)
}

func choiceReferencesChanged(_ revision: Revision) -> Bool {
  exact_apple_choice_references_changed(revision.raw)
}
