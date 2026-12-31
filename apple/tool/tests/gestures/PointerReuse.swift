import UIKit

@main struct Probe {
  @MainActor static func main() {
    let host = SessionView()
    let scroll = UIScrollView()
    let view = UILabel()
    host.addSubview(scroll)
    scroll.addSubview(view)
    let snapshot = host.snapshot!
    func bind(_ id: UInt32) -> UIGestureRecognizer {
      applyPointer(host, snapshot, view, id, true)
      return view.gestureRecognizers!.first!
    }
    let event = History()
    let touch = Finger()
    touch.hit = view
    let original = bind(1)
    class Pencil: Finger {
      override var type: TouchType { .pencil }
    }
    let pen = Pencil()
    pen.hit = view
    original.touchesBegan([pen], with: event)
    pen.point = CGPoint(x: 3, y: 1)
    original.touchesMoved([pen], with: event)
    original.touchesEnded([pen], with: event)
    precondition(
      host.payloads[1].contains("|12.5,3.0,1.0,3.0,1.0;"), "Pencil kept its press point")
    original.reset()
    host.events = []
    host.payloads = []

    // Two moves arrive before the display link fires. The second has no history.
    let corner = Finger()
    corner.point = CGPoint(x: 0, y: 30)
    corner.time = 0.001
    original.touchesBegan([touch], with: event)
    touch.point = CGPoint(x: 20, y: 30)
    touch.time = 0.002
    event.points = [corner, touch]
    original.touchesMoved([touch], with: event)
    touch.point.x = 50
    touch.time = 0.003
    event.points = []
    original.touchesMoved([touch], with: event)
    original.touchesEnded([touch], with: event)
    precondition(host.events == [.pointerdown, .pointermove, .pointerup])
    func facts(_ payload: String) -> [Double] {
      let header = payload.prefix { $0 != ";" }.split(separator: "|")
      let flags = header[0].split(separator: ",")[6]
      precondition(flags == "81", "touch lost Shift or Caps Lock")
      return header[1].split(separator: ",").compactMap { Double($0) }
    }
    var menu = MenuFacts()
    menu.sample(touch)
    precondition(menu.value("hold") == "hold|12.5,0,0")
    precondition(menu.flags(event.modifierFlags, 16) == 80)
    precondition(facts(host.payloads[0]) == [12.5, 0, 0, 0, 0])
    precondition(facts(host.payloads[1]) == [12.5, 50, 30, 0, 0])
    precondition(facts(host.payloads[2]) == [12.5, 0, 0])
    let batch = host.payloads[1].split(separator: ";").dropFirst().map { point in
      point.split(separator: ",").compactMap { Double($0) }
    }
    precondition(batch == [[0, 30, 1], [20, 30, 2], [50, 30, 3]], "lost or repeated a sample")

    // The 65th point flushes the first batch before the display link can run.
    for interrupt in [false, true] {
      event.points = (1...65).map { x in
        let point = Finger()
        point.point.x = CGFloat(x)
        point.time = touch.time + Double(x) / 1000
        return point
      }
      original.reset()
      host.events = []
      host.payloads = []
      host.interruptOnMove = interrupt
      original.touchesBegan([touch], with: event)
      touch.point.x = 65
      touch.time = event.points.last!.timestamp
      original.touchesMoved([touch], with: event)
      precondition(
        host.events.starts(with: [.pointerdown, .pointermove]), "full batch did not flush")
      precondition(host.payloads[1].split(separator: ";").count == 65)
      original.touchesEnded([touch], with: event)
      if interrupt {
        precondition(host.events == [.pointerdown, .pointermove, .pointercancel])
      } else {
        precondition(host.events == [.pointerdown, .pointermove, .pointermove, .pointerup])
        let positions = host.payloads[1...2].flatMap { payload in
          payload.split(separator: ";").dropFirst().map { Double($0.prefix { $0 != "," })! }
        }
        precondition(positions == (1...65).map(Double.init))
      }
    }
    host.interruptOnMove = false
    event.points = []
    original.reset()
    host.events = []
    original.touchesBegan([touch], with: event)
    precondition(host.payloads.last!.split(separator: ";").count == 2, "cancel leaked a point")
    original.touchesMoved([touch], with: event)
    resetLinkedView(host, 1, view)
    precondition(host.events == [.pointerdown, .pointercancel])
    precondition(!host.payloads.last!.contains(";"), "cancel kept the unfinished stroke")
    precondition(!hasPointer(view) && original.view == nil, "pooled row still tracks its touch")
    let reused = bind(2)
    snapshot.pointer.down = 0
    var gates = Set<UInt32>()
    let revision = SceneRevision(pointer_targets: [.init(node: 2)])
    host.pointerGates(revision, snapshot, &gates)
    precondition(gates == [2] && bind(2) === reused)
    host.events = []
    reused.touchesBegan([touch], with: event)
    touch.point.x += 8
    reused.touchesEnded([touch], with: event)
    precondition(facts(host.payloads.last!) == [12.5, 8, 0, 65, 30])
    precondition(host.events == [.pointerup], "reused row kept its old handlers or contact")
    retireLinkedView(host, 2, view, departing: false, held: false)
    precondition(!hasPointer(view))
    let active = bind(3)
    active.touchesBegan([touch], with: event)
    NotificationCenter.default.post(name: UIApplication.willResignActiveNotification, object: nil)
    NotificationCenter.default.post(name: UIApplication.didBecomeActiveNotification, object: nil)
    precondition(host.events == [.pointerup, .pointercancel])
    snapshot.effect.interactive = 0
    view.isUserInteractionEnabled = false
    applyPointer(host, snapshot, view, 3, true)
    precondition(!view.isUserInteractionEnabled && !hasPointer(view))
  }
}
