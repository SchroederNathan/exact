import UIKit

@main struct Probe {
  @MainActor static func main() {
    let host = SessionView()
    let view = UIView()
    host.addSubview(view)
    applyPointer(host, host.snapshot!, view, 1, true)
    let input = view.gestureRecognizers!.first!
    let touch = Finger()
    touch.hit = view
    let event = History()
    func check(_ events: [SceneNativeEvent], _ expected: [Int]) {
      precondition(host.events == events)
      let flags = host.payloads.map { Int($0.split(separator: ",")[6])! }
      precondition(flags == expected, "touch flags \(flags), expected \(expected)")
      host.events = []
      host.payloads = []
      input.reset()
    }

    // The lift flushes the pending move before sampling its own keys.
    event.held = [.shift, .control, .alternate, .command, .alphaShift, .numericPad]
    input.touchesBegan([touch], with: event)
    event.held = [.control, .alternate]
    input.touchesMoved([touch], with: event)
    event.held = [.command]
    input.touchesEnded([touch], with: event)
    check([.pointerdown, .pointermove, .pointerup], [31, 22, 24])

    event.held = [.shift]
    input.touchesBegan([touch], with: event)
    event.held = []
    input.touchesMoved([touch], with: event)
    event.held = [.alternate]
    input.touchesEnded([touch], with: event)
    check([.pointerdown, .pointermove, .pointerup], [17, 16, 20])

    event.held = []
    input.touchesBegan([touch], with: event)
    event.held = [.control]
    input.touchesCancelled([touch], with: event)
    check([.pointerdown, .pointercancel], [16, 18])

    input.touchesBegan([touch], with: event)
    event.held = []
    interruptPointer(host)
    check([.pointerdown, .pointercancel], [18, 18])
  }
}
