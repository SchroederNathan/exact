/// Moves a box with a `swipe(...)` gesture under a click-drag and sends its action on release.
///
/// A box is known here only while it is away from its authored place. Placement adds the distance,
/// so its hit area, shadow and accessibility frame go with it.
@MainActor final class MacSwipeInput: GestureSessionHost {
  private struct Card {
    let generation: UInt32
    var authored: CGFloat
    /// The authored place that the runtime knows. It takes no new one during a contact.
    var observed: CGFloat
    var distance: CGFloat = 0
    /// Whether the press under the drag lasts until the knee.
    let keepsPress: Bool
  }
  private var cards: [UInt32: Card] = [:]
  /// The swipes under the contact, from the inside out.
  private var chain: [UInt32] = []
  /// Whether the drag has reached the knee of a swipe with `cancel-press=knee`, or committed.
  private var took = false
  /// Where the contact began, until its drag counts.
  private var start: CGPoint?

  func distance(_ id: UInt32, _ scene: Snapshot) -> CGFloat {
    guard let card = cards[id], scene.node(id)?.generation == card.generation else { return 0 }
    return card.distance
  }

  override fileprivate func contact(
    _ host: SessionView, _ hit: NSView?, _ event: NSEvent
  ) -> Contact? {
    let known = super.contact(host, hit, event)
    guard event.type == .leftMouseDown else { return known }
    chain = []
    guard let scene = host.snapshot, let box = hit as? SceneBoxView else { return known }
    // The innermost box that takes a drag gets it.
    let path = Array(sequence(first: box, next: \.enclosingBox))
    let card = path.first {
      $0.pointerTarget.swipes || $0.pointerTarget.touch & 4 != 0 || grip($0.nodeId)
    }
    guard let card, card.pointerTarget.swipes, !grip(card.nodeId),
      macMovesWindow(hit, unless: card) != true
    else { return known }
    // A press can belong to a button in the card, to the card or to a button around it.
    let button = path.first(where: \.isPressable)
    let owner = known?.owner ?? (button?.isDisabled == false ? button : nil) ?? card
    // A link that can be dragged out of the window keeps its own drag.
    guard owner.gestureRecognizers.isEmpty, let node = scene.node(owner.nodeId) else {
      return known
    }
    chain = path.lazy.filter {
      $0.pointerTarget.swipes && !$0.isDisabled && !$0.pointerEventsNone && !scene.inert($0.nodeId)
    }.map(\.nodeId)
    return known ?? (chain.isEmpty ? nil : Contact(owner, node, event))
  }

  private func begin(_ id: UInt32, _ scene: Snapshot) {
    guard cards[id] == nil, let node = scene.node(id),
      let row: ExactSceneGesture = scene.row(id, .gesture)
    else { return }
    var spec = scene.sideText(id, .gesture)
    let place = CGFloat(row.tx)
    cards[id] = Card(
      generation: node.generation, authored: place, observed: place,
      keepsPress: spec.contains("cancel-press"))
    exact_gesture_observe_style(raw, UInt64(id), 0, place, 0, 0)
    _ = spec.withUTF8 { exact_gesture_register_dsl(raw, UInt64(id), $0.baseAddress, $0.count) }
  }

  private func step(_ phase: UInt32, _ point: CGPoint, _ now: Double) {
    let nodes = phase == 0 ? chain.map(UInt64.init) : []
    let state = exact_gesture_step_pointer(
      raw, 1, phase, point.x, point.y, now, .infinity, .infinity, nodes, nodes.count)
    // BRIDGE_TAKES_PRESS in apple/src/gestures.rs.
    if state & 8 != 0 { took = true }
    drainHaptics()
  }

  override fileprivate func track(_ c: Contact, _ phase: UInt32) -> Bool {
    guard let id = chain.first, let host = sessionView, let scene = host.snapshot,
      let parent = host.views[id]?.superview
    else { return super.track(c, phase) }
    if phase == 0 {
      took = false
      for id in chain {
        begin(id, scene)
        exact_gesture_measure(raw, UInt64(id), Double(host.views[id]?.bounds.width ?? 0))
      }
    }
    let now = c.last.timestamp
    let point = parent.convert(c.last.locationInWindow, from: nil)
    if phase == 0 {
      start = point
    } else if let from = start {
      // The runtime counts from the first sample beyond its slop of 4 points. A fast mouse is
      // far from there by its first event.
      let part = 4.01 / hypot(point.x - from.x, point.y - from.y)
      if part < 1 {
        start = nil
        let x = from.x + (point.x - from.x) * part
        step(1, CGPoint(x: x, y: from.y + (point.y - from.y) * part), now)
      }
    }
    step(phase, point, now)
    let keeps = cards[id]?.keepsPress == true && !c.panning
    if took || c.dragged && !keeps || phase == 2 {
      (c.owner as? SceneControlView)?.setPressed(false)
    }
    guard phase == 2 else {
      settle()
      // A layout pan around the card leaves the drag to it.
      return c.target.node != id
    }
    held = nil
    chain = []
    for (node, kind, value) in gestureCommits() {
      guard let event = SceneNativeEvent(rawValue: kind),
        event == .swipeleft || event == .swiperight,
        let id = UInt32(exactly: node), let card = cards[id]
      else { continue }
      took = true
      send(host, (id, card.generation), event, value)
    }
    // The release presses a button that was not dragged.
    if keeps, !took, c.owner?.isPressable == true { c.dragged = false }
    settle()
    return true
  }

  override func cancel() {
    let contact = held
    super.cancel()
    if !chain.isEmpty {
      chain = []
      // The next press can be older than this moment, and the runtime refuses to go back.
      if let contact { step(3, .zero, contact.last.timestamp) }
    }
    settle()
  }

  override func revalidate(_ host: SessionView) {
    super.revalidate(host)
    guard !cards.isEmpty, let scene = host.snapshot else { return }
    var moved = false
    for (id, card) in cards {
      guard let row: ExactSceneGesture = scene.row(id, .gesture),
        scene.node(id)?.generation == card.generation
      else {
        forget(id)
        place(id, host, scene)
        continue
      }
      guard CGFloat(row.tx) != card.authored else { continue }
      // The spring takes the box from where it is to its new place.
      cards[id]?.authored = CGFloat(row.tx)
      host.views[id]?.layer?.removeAnimation(forKey: "exact.transform.translation.x")
      moved = true
    }
    if moved { settle() }
  }

  override fileprivate func animate() -> Bool {
    let more = super.animate()
    return present() || more
  }

  private func settle() {
    if present(), let host = sessionView { schedule(host) }
  }

  /// Place each box and return whether one still moves by itself.
  private func present() -> Bool {
    guard !cards.isEmpty, let host = sessionView, !host.retired, let scene = host.snapshot else {
      return false
    }
    let now = CACurrentMediaTime()
    var settling = false
    for (id, card) in cards {
      if card.observed != card.authored && !chain.contains(id) {
        cards[id]?.observed = card.authored
        exact_gesture_observe_style(raw, UInt64(id), 0, card.authored, 0, now)
      }
      var pose = [Double](repeating: 0, count: 6)
      let active = exact_gesture_sample_transform(raw, UInt64(id), now, &pose)
      let distance = CGFloat(pose[0]) - card.authored
      if distance != card.distance {
        cards[id]?.distance = distance
        place(id, host, scene)
      }
      if chain.contains(id) { continue }
      if active { settling = true } else if distance == 0 { forget(id) }
    }
    return settling
  }

  private func place(_ id: UInt32, _ host: SessionView, _ scene: Snapshot) {
    guard scene.node(id) != nil else { return }
    host.place(id, in: scene)
    if let box = host.views[id] as? SceneBoxView { applyAppBoxShadow(box, id, scene, host) }
  }

  private func forget(_ id: UInt32) {
    cards[id] = nil
    chain.removeAll { $0 == id }
    exact_gesture_detach_node(raw, UInt64(id))
  }
}

extension SessionView {
  func swiped(_ frame: CGRect, _ id: UInt32, _ snapshot: Snapshot) -> CGRect {
    frame.offsetBy(dx: pointerInput.distance(id, snapshot), dy: 0)
  }
}
