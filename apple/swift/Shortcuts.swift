import UIKit

private struct Shortcut {
  private static let named = [
    "space": " ", "spacebar": " ", "enter": "\r", "return": "\r", "tab": "\t", "plus": "+",
    "comma": ",", "escape": UIKeyCommand.inputEscape, "esc": UIKeyCommand.inputEscape,
    "arrowup": UIKeyCommand.inputUpArrow, "arrowdown": UIKeyCommand.inputDownArrow,
    "arrowleft": UIKeyCommand.inputLeftArrow, "arrowright": UIKeyCommand.inputRightArrow,
    "home": UIKeyCommand.inputHome, "end": UIKeyCommand.inputEnd,
    "pageup": UIKeyCommand.inputPageUp, "pagedown": UIKeyCommand.inputPageDown,
    "delete": UIKeyCommand.inputDelete, "backspace": "\u{8}",
    "f1": UIKeyCommand.f1, "f2": UIKeyCommand.f2, "f3": UIKeyCommand.f3,
    "f4": UIKeyCommand.f4, "f5": UIKeyCommand.f5, "f6": UIKeyCommand.f6,
    "f7": UIKeyCommand.f7, "f8": UIKeyCommand.f8, "f9": UIKeyCommand.f9,
    "f10": UIKeyCommand.f10, "f11": UIKeyCommand.f11, "f12": UIKeyCommand.f12,
  ]
  let input: String
  var flags: UIKeyModifierFlags = []

  init?(_ chord: Substring) {
    var token = chord.lowercased()
    if token == "+" || token.hasSuffix("++") { token = token.dropLast() + "plus" }
    let parts = token.split(separator: "+", omittingEmptySubsequences: false)
    guard let key = parts.last, let value = key.count == 1 ? String(key) : Self.named[String(key)]
    else { return nil }
    input = value
    for part in parts.dropLast() {
      switch part {
      case "meta", "command", "cmd": flags.insert(.command)
      case "control", "ctrl": flags.insert(.control)
      case "shift": flags.insert(.shift)
      case "alt", "option": flags.insert(.alternate)
      default: return nil
      }
    }
  }
}

extension ScreenController {
  // UIKit can move bar items into More without changing the scene or its press targets.
  override var keyCommands: [UIKeyCommand]? {
    var commands = super.keyCommands ?? []
    guard let scene = soleSession?.snapshot else { return commands }
    var seen = [UIKeyModifierFlags.RawValue: Set<String>]()
    for id in scene.all {
      let text = stringBytes {
        exact_snapshot_side_text(scene.raw, SceneTable.shortcut.rawValue, UInt64(id), $0)
      }
      guard !text.isEmpty, let node = scene.node(id), node.flags & SceneFlag.pressable != 0,
        node.width > 0 || node.height > 0 || shortcutBarItem(scene, id),
        scene.acceptsTarget(id, generation: node.generation)
      else { continue }
      for token in text.split(whereSeparator: \.isWhitespace) {
        guard let key = Shortcut(token),
          seen[key.flags.rawValue, default: []].insert(key.input).inserted
        else { continue }
        commands.append(
          UIKeyCommand(
            title: scene.name(id), action: #selector(activateShortcut),
            input: key.input, modifierFlags: key.flags, propertyList: [id, node.generation]))
      }
    }
    return commands
  }

  @objc private func activateShortcut(_ command: UIKeyCommand) {
    guard let host = soleSession, let target = command.propertyList as? [UInt32], target.count == 2
    else { return }
    func current() -> Bool {
      keyCommands?.contains {
        $0.input == command.input && $0.modifierFlags == command.modifierFlags
          && $0.propertyList as? [UInt32] == target
      } == true
    }
    guard current() else { return }
    if let editor = shortcutEditor(host), editor.markedTextRange != nil {
      editor.unmarkText()
      guard host === soleSession, current() else { return }
    }
    guard let scene = host.snapshot else { return }
    host.dispatchPress(target[0], generation: target[1], snapshot: scene)
  }
}
