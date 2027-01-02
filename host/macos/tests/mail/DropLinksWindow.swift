import AppKit

extension ExactMacAppDelegate {
  @MainActor func exerciseWindow() {
    applicationDidFinishLaunching(Notification(name: NSApplication.didFinishLaunchingNotification))
    guard let window, let host = sessionView, macCoreOffMain == expectsWorker else {
      fatalError("missing window or wrong owner")
    }
    func find(_ name: String) -> NSView? {
      host.testIds.first { $0.value == name }.flatMap { host.views[$0.key] }
    }
    func text(_ name: String) -> String {
      host.testIds.first { $0.value == name }.flatMap { host.snapshot?.text($0.key) } ?? "-"
    }
    func until(_ label: @autoclosure () -> String, _ ready: () -> Bool) {
      let deadline = Date().addingTimeInterval(20)
      while !ready() {
        if Date() > deadline { fatalError("waiting for \(label())") }
        RunLoop.main.run(mode: .default, before: Date().addingTimeInterval(0.01))
      }
    }
    func point(_ view: NSView, _ x: CGFloat, _ y: CGFloat) -> NSPoint {
      view.convert(NSPoint(x: x, y: y), to: nil)
    }
    func middle(_ name: String) -> NSPoint {
      let view = find(name)!
      return point(view, view.bounds.midX, view.bounds.midY)
    }
    func lift(_ card: String) -> FileDrag {
      let view = find(card)!
      let drag = FileDrag()
      drag.draggingDestinationWindow = window
      drag.draggingSequenceNumber = 7
      drag.draggingSource = view.gestureRecognizers.compactMap { $0 as? LinkDrag }.first!
        .source(at: middle(card))!
      return drag
    }
    until("the rows") {
      ["plain-3", "virtual-3", "tile-0-9", "tile-1-9", "tile-2-9"].allSatisfy { find($0) != nil }
    }

    // AppKit asks the last destination to take the release, at a point that no update named.
    var drops = "drops: "
    func release(over spot: NSPoint, from list: String, after updates: [NSPoint], _ name: String) {
      let drag = lift("\(list)-1")
      for update in updates {
        drag.draggingLocation = update
        precondition(host.draggingUpdated(drag) == .copy, "\(name) refused the hover")
      }
      drag.draggingLocation = spot
      guard host.prepareForDragOperation(drag), host.performDragOperation(drag) else {
        fatalError("a release on \(name) after \(updates.count) updates dropped nothing")
      }
      drops += name + " "
      until("\(drops), got \(text("log"))") { text("log") == drops }
    }
    for list in ["plain", "virtual"] {
      let spots = [
        middle("\(list)-3"), point(find("\(list)-target-3")!, 30, 2),
      ]
      for spot in spots {
        for updates in [[middle("\(list)-1")], [middle("\(list)-2")], [middle("\(list)-1"), spot]] {
          release(over: spot, from: list, after: updates, "\(list):3")
        }
      }
    }
    let start = middle("plain-1")
    // A modifier can rule out the operation for one update and allow it again at release.
    let resumed = lift("plain-1")
    resumed.draggingLocation = start
    precondition(host.draggingUpdated(resumed) == .copy)
    resumed.draggingLocation = middle("plain-3")
    resumed.draggingSourceOperationMask = []
    precondition(host.draggingUpdated(resumed).isEmpty)
    resumed.draggingSourceOperationMask = .copy
    precondition(host.performDragOperation(resumed), "a refused update replaced the proposal")
    drops += "plain:3 "
    until("the resumed drop") { text("log") == drops }

    for child in ["button", "text", "picture", "inner"] {
      release(over: middle(child), from: "plain", after: [start], "\(child):0")
    }
    release(over: point(find("outer")!, 10, 10), from: "plain", after: [start], "outer:0")

    // A scroll that still waits for its report reaches the app before the drag at the release.
    let late = lift("plain-1")
    late.draggingLocation = start
    guard host.draggingUpdated(late) == .copy else { fatalError("the late drag was refused") }
    let plain = find("plain-list") as! NSScrollView
    plain.contentView.scroll(to: NSPoint(x: 0, y: 30))
    plain.reflectScrolledClipView(plain.contentView)
    late.draggingLocation = middle("late")
    guard host.performDragOperation(late) else {
      fatalError("a release after a scroll dropped nothing")
    }
    drops += "late:0 "
    until("the late drop, got \(text("log"))") { text("log") == drops }
    guard text("trail") == "SE9" else {
      fatalError("the drag overtook the scroll: \(text("trail"))")
    }

    // Cross three lists whose rows move under the pointer, then scroll the source row away.
    let drag = lift("tile-0-1")
    let source = drag.draggingSource as! LinkSource
    source.lift!.begin()
    until("the source row to leave") { find("tile-0-1") == nil }
    let lanes = (0...2).map { find("lane-\($0)") as! NSScrollView }
    var steps = 0
    for lane in [0, 1, 2, 1, 0, 1, 2] {
      for y in stride(from: 30, through: 430, by: 80) {
        drag.draggingLocation = lanes[lane].convert(
          NSPoint(x: 75, y: lanes[lane].bounds.minY + CGFloat(y)), to: nil)
        precondition(host.draggingUpdated(drag) == .copy, "lane \(lane) lost the drag at \(y)")
        steps += 1
        if steps == 9 {
          lanes[0].contentView.scroll(to: NSPoint(x: 0, y: 2000))
          lanes[0].reflectScrolledClipView(lanes[0].contentView)
        }
        // Let every other step overtake the scene of the one before it.
        if steps % 2 == 0 { RunLoop.main.run(mode: .default, before: Date()) }
      }
    }
    until("the placeholder") { host.testIds.values.contains("placeholder") }
    drag.draggingLocation = middle("lane-1")
    precondition(host.performDragOperation(drag), "the long drag dropped nothing")
    source.lift!.finish()
    until("the last lane, got \(text("trail"))") {
      let trail = text("trail")
      return trail.hasPrefix("SE9E0L0E1L1E2L2E1L1E0L0E1L1E2L2E1D1/") && trail.hasSuffix("/1")
    }
    exit(0)
  }
}
