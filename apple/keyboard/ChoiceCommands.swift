import UIKit

let choiceUnavailable = SceneState.ariaDisabled | SceneState.hidden

func unavailableChoice(_ scene: Snapshot, _ id: UInt32) -> Bool {
  guard let owner = scene.role(id).choiceOwner, let root = scene.keyGroupOwner(id),
    scene.role(root) == owner, scene.choiceGroup(root)
  else { return false }
  return choiceHidden(scene, id, root) && !choiceControlled(scene, root)
}

@MainActor func choiceCommand(
  _ host: SessionView, _ scene: Snapshot, _ group: FocusGroup, _ stop: FocusStop,
  _ key: UIKeyCommand
) -> Bool {
  let input: String
  switch key.input {
  case UIKeyCommand.inputLeftArrow: input = "ArrowLeft"
  case UIKeyCommand.inputRightArrow: input = "ArrowRight"
  case UIKeyCommand.inputUpArrow: input = "ArrowUp"
  case UIKeyCommand.inputDownArrow: input = "ArrowDown"
  case UIKeyCommand.inputHome: input = "Home"
  case UIKeyCommand.inputEnd: input = "End"
  case UIKeyCommand.inputPageUp: input = "PageUp"
  case UIKeyCommand.inputPageDown: input = "PageDown"
  case " ": input = "Space"
  case "\r": input = "Enter"
  default: return false
  }
  return choiceMove(
    host, scene, group, stop, input, ProcessInfo.processInfo.systemUptime,
    repeating: false, focus: host.focusControl,
    press: { host.dispatchPress(stop.id, generation: stop.generation, snapshot: scene) })
}

extension SessionView {
  override func pressesBegan(_ presses: Set<UIPress>, with event: UIPressesEvent?) {
    let rest = choicePresses(presses)
    if !rest.isEmpty { super.pressesBegan(rest, with: event) }
  }

  func choicePresses(_ presses: Set<UIPress>) -> Set<UIPress> {
    presses.filter { press in
      guard let key = press.key,
        key.modifierFlags.isDisjoint(with: [.command, .control, .alternate]),
        choiceLetter(key.characters), let scene = snapshot, let stop = focusedControl(scene),
        let group = focusGrid(self, scene, stop.id), scene.choiceGroup(group.id),
        scene.role(group.id) != .tablist
      else { return true }
      if choiceMove(
        self, scene, group, stop, key.characters, ProcessInfo.processInfo.systemUptime,
        repeating: false, focus: focusControl, press: {})
      {
        showKeyboardLook(self)
      }
      return false
    }
  }
}

@MainActor private func showKeyboardLook<T>(_: T) {}

@MainActor func focusChoiceCommand(_ host: SessionView, _ id: UInt32) -> Bool {
  guard windowChoices, let next = host.snapshot?.controlStop(id), host.focusControl(next)
  else { return false }
  followChoice(host, next)
  showKeyboardLook(host)
  return true
}
