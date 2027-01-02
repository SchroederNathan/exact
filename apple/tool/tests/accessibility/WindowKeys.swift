import UIKit

extension AccessibilityChecks {
  func checkKeyboardFocus(_ host: SessionView, _ scene: Snapshot) {
    guard UIDevice.current.userInterfaceIdiom == .pad, let window = host.controlWindow,
      window.isKeyWindow,
      let system = UIFocusSystem.focusSystem(for: window)
    else { return poll() }
    let lines = CommandLine.arguments.last!.split(separator: "\n")
    func control(_ title: String) -> UIControl? {
      guard
        let id = scene.all.first(where: {
          [.option, .treeitem, .menuitem, .tab].contains(scene.role($0)) && scene.name($0) == title
        })
      else { return nil }
      return host.views[id] as? UIControl
    }
    if attempts == 400 {
      failures.append(
        "Focused \((system.focusedItem as? UIView)?.accessibilityLabel ?? "none") at step \(step)")
    }
    if step == 0 {
      guard control("Town0") != nil else { return poll() }
      enableKeyboardFocus(host)
      window.layoutIfNeeded()
      guard control("Zebra") == nil, control("Action499") == nil else {
        failures.append("Mounted distant items before the first key")
        return finish()
      }
    } else {
      let previous = lines[step - 1].split(separator: " ").map(String.init)
      let focused = system.focusedItem as? UIControl
      guard focused != nil, focused === control(previous[1]) else { return poll() }
      let picked = previous.count == 3 ? previous[2] : records.last?["picked"] as? String ?? "None"
      guard scene.all.contains(where: { scene.text($0) == picked }) else { return poll() }
      records.append(["key": previous[0], "focus": previous[1], "picked": picked])
    }
    guard step < lines.count else { return finish() }
    let fields = lines[step].split(separator: " ").map(String.init)
    switch fields[0] {
    case "Focus":
      guard let item = control(fields[1]), let stop = scene.controlStop(UInt32(item.tag)),
        host.focusControl(stop)
      else {
        failures.append("Could not focus \(fields[1])")
        return finish()
      }
    case "ze", "q":
      for text in fields[0].map(String.init) {
        let press = GridPress()
        press.letter = Letter()
        press.letter?.text = text
        press.origin = system.focusedItem as? UIResponder
        press.origin?.pressesBegan([press], with: nil)
      }
    default:
      let inputs = [
        "ArrowUp": UIKeyCommand.inputUpArrow, "ArrowDown": UIKeyCommand.inputDownArrow,
        "ArrowRight": UIKeyCommand.inputRightArrow,
        "Home": UIKeyCommand.inputHome, "End": UIKeyCommand.inputEnd, "Space": " ", "Enter": "\r",
      ]
      guard
        let command = host.keyCommands?.first(where: {
          $0.input == inputs[fields[0]] && $0.modifierFlags.isEmpty
        }), let action = command.action,
        UIApplication.shared.sendAction(action, to: nil, from: command, for: nil)
      else {
        failures.append("No command for \(lines[step])")
        return finish()
      }
    }
    step += 1
    poll()
  }
}
