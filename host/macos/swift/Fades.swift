private let scaleAxes: [String: CAValueFunctionName] = [
  "transform.scale.x": .scaleX, "transform.scale.y": .scaleY,
]

/// Keep animation time on the layer. A retained row can move or receive
/// different exit instructions without restarting its entrance.
@MainActor final class MacFades: AppleKeyframeTracks {
  /// Transform tracks add to the static transform the laid-out frame holds.
  typealias Track = (path: String, value: (MotionStopSpec) -> Double?)

  // Additive transforms would sum. Keep every clock but play only the last writer.
  struct Channels {
    var opacity, rotate, scale, translate: Int?

    init(_ specs: [MotionAnimSpec]) {
      for (i, spec) in specs.enumerated() {
        for stop in spec.stops {
          if stop.opacity != nil { opacity = i }
          if stop.rotate != nil { rotate = i }
          if macScaleKeyframes && stop.scale != nil { scale = i }
          if stop.translate != nil { translate = i }
        }
      }
    }
  }

  struct Basis: Equatable {
    let reduced: Bool, opacity, w, h: Float
    var angle, x, y, scale: Float
    var list = MotionList()
    /// The height's factor where it differs from the width's.
    var scaleY: Float? = nil

    /// An exit starts at the scale on screen. A negative scale and a half
    /// turn share a matrix, so take the sign from the placement.
    func shown(_ pose: CGAffineTransform) -> Basis {
      var basis = self
      basis.scale = copysign(Float(hypot(pose.a, pose.b)), scale)
      if macScalePairs { basis.scaleY = copysign(Float(hypot(pose.c, pose.d)), scale) }
      return basis
    }
  }

  typealias Clock = (start: Double, pause: Double?)

  nonisolated private static let returnKey = "exact.keyframe.return.opacity"

  private struct State {
    weak var layer: CALayer?
    let generation: UInt32
    let start: MacAnimationStart
    let wire: String
    let enter: [MotionAnimSpec]
    let exit: [MotionAnimSpec]
    let channels: Channels
    var clocks: [Clock]
    let basis: Basis
    /// The track whose translation a timeline gives the view itself.
    var moves: Int? = nil

    func clear(keepingReturn: Bool = false) {
      for key in layer?.animationKeys() ?? [] where key.hasPrefix("exact.keyframe.") {
        if keepingReturn && key == MacFades.returnKey { continue }
        layer?.removeAnimation(forKey: key)
      }
    }
  }

  fileprivate let timelines = MacTimelines()
  private var states: [UInt32: State] = [:]

  // Search only the parent that still holds the picture. Removing the
  // parent or ending the animation also discards the address.
  private final class Departure: CALayer {
    var address: [UInt8]?
    var start: Double = 0
    var fade: MotionAnimSpec?
    var remaining = 0.0
    var cancel: (() -> Void)?
  }

  // An implicit stop takes the new placement's scale at the same local time.
  func scale(_ id: UInt32, at time: Double? = nil, resting: CGFloat) -> CGFloat? {
    guard let state = states[id], let i = state.channels.scale, let layer = state.layer,
      !(macScalePairs && (state.enter[i].scalesAxes || state.basis.scaleY != nil))
    else { return nil }
    let now = time ?? layer.convertTime(CACurrentMediaTime(), from: nil)
    return sample(state, i, now, Double(resting)) { $0.scale.map { Double($0.x) } }
      .map { CGFloat($0) }
  }

  private func sample(
    _ state: State, _ i: Int, _ now: Double, _ resting: Double,
    _ value: (MotionStopSpec) -> Double?
  ) -> Double? {
    guard state.clocks.indices.contains(i) else { return nil }
    let clock = state.clocks[i]
    let spec = state.enter[i]
    let time = clock.pause ?? (now - clock.start)
    let progress: Double
    let before: Bool
    if state.basis.reduced && clock.pause == nil {
      guard spec.fillsAfter && spec.activeDuration.isFinite else { return nil }
      progress = Self.finalDirectedProgress(spec)
      before = spec.finalBefore
    } else {
      guard let p = Self.directedProgress(spec, atLocalTime: time, earliest: -.infinity) else {
        return nil
      }
      progress = p
      before = spec.beforeFlag(at: time, earliest: -.infinity)
    }
    return sampleTrack(
      spec: spec, progress: progress, before: before,
      resting: resting, extract: value,
      lerp: { $0 + ($1 - $0) * $2 })
  }

  /// A click, VoiceOver and a picture find the view by its frame, which a held animation leaves alone.
  private func move(_ id: UInt32, _ host: SessionView) {
    guard let state = states[id], let i = state.moves, let view = host.views[id] else { return }
    if let scene = host.snapshot { host.place(id, in: scene) }
    let b = state.basis
    let x = sample(state, i, 0, Double(b.x)) { $0.translate.map { Double($0.0 + $0.2 * b.w) } }
    let y = sample(state, i, 0, Double(b.y)) { $0.translate.map { Double($0.1 + $0.3 * b.h) } }
    guard let x, let y else { return }
    view.frame = view.frame.offsetBy(dx: x - Double(b.x), dy: y - Double(b.y))
  }

  private typealias Pose = (basis: Basis, matrix: CGAffineTransform, correction: CGPoint)

  /// In-process presentation composes additive matrices in the opposite order
  /// from the window server. Sample the tracks on the layer's clock instead.
  private func shown(_ state: State, _ layer: CALayer) -> Pose? {
    let b = state.basis
    let tall = b.scaleY ?? b.scale
    let i = state.channels.scale
    let axes = macScalePairs && (b.scaleY != nil || i.map { state.enter[$0].scalesAxes } == true)
    guard state.channels.rotate != nil || (axes && i != nil), b.scale != 0, tall != 0
    else { return nil }
    let now = layer.convertTime(CACurrentMediaTime(), from: nil)
    var pose = b
    func take(_ i: Int?, _ resting: Float, _ value: (MotionStopSpec) -> Float?) -> Float {
      let shown = i.flatMap {
        sample(state, $0, now, Double(resting)) { value($0).map(Double.init) }
      }
      return shown.map { Float($0) } ?? resting
    }
    pose.scale = take(i, b.scale) { $0.scale?.x }
    if axes { pose.scaleY = take(i, tall) { $0.scale?.y } }
    pose.angle = take(state.channels.rotate, b.angle) { $0.rotate }
    pose.x = take(state.channels.translate, b.x) { $0.translate.map { $0.0 + $0.2 * b.w } }
    pose.y = take(state.channels.translate, b.y) { $0.translate.map { $0.1 + $0.3 * b.h } }
    let placed = layer.affineTransform()
    let half = CGPoint(x: layer.bounds.width / 2, y: layer.bounds.height / 2)
    let centre = half.applying(placed)
    let turn = CGFloat(pose.angle - b.angle) * .pi / 180
    let matrix = CGAffineTransform(translationX: -half.x, y: -half.y)
      .concatenating(
        .init(scaleX: CGFloat(pose.scale / b.scale), y: CGFloat((pose.scaleY ?? pose.scale) / tall))
      )
      .concatenating(.init(translationX: half.x, y: half.y)).concatenating(placed)
      .concatenating(.init(translationX: -centre.x, y: -centre.y))
      .concatenating(.init(rotationAngle: turn))
      .concatenating(
        .init(
          translationX: centre.x + CGFloat(pose.x - b.x), y: centre.y + CGFloat(pose.y - b.y)))
    // The uniform scale also centres the entry through its position track.
    // The sampled matrix already includes that shift.
    let shift = axes ? 0 : CGFloat(1 - pose.scale / b.scale)
    return (pose, matrix, CGPoint(x: shift * centre.x, y: shift * centre.y))
  }

  func compact(floor: Int) { compactMacDict(&states, floor: floor) }

  func retire(
    _ host: SessionView, _ snapshot: Snapshot, _ removed: [UInt32], _ whole: Bool,
    _ recycled: (UInt32) -> Bool
  ) {
    guard !states.isEmpty else { return }
    let gone = whole ? host.views.keys.filter { snapshot.node($0) == nil } : removed
    guard !gone.isEmpty else { return }
    lazy var retiring = Set(gone.lazy.compactMap { host.views[$0].map(ObjectIdentifier.init) })
    lazy var reduced = NSWorkspace.shared.accessibilityDisplayShouldReduceMotion
    for id in gone {
      timelines.remove(id)
      guard let old = states.removeValue(forKey: id) else { continue }
      defer { old.clear() }
      guard !old.exit.isEmpty, !recycled(id), !reduced, let view = host.views[id],
        view.window != nil, !view.isHiddenOrHasHiddenAncestor, let layer = old.layer,
        layer === view.layer
      else { continue }
      var parent = view.superview
      while let item = parent, !retiring.contains(ObjectIdentifier(item)) {
        parent = item.superview
      }
      if parent == nil {
        depart(
          layer, old.exit, old.wire, old.basis, shown(old, layer), scale: host.textScale,
          finish: macExitResult(host, id))
      }
    }
  }

  func apply(_ host: SessionView, _ snapshot: Snapshot, _ updates: [UInt32]) {
    guard !states.isEmpty || snapshot.hasTable(.keyframeanim) else { return }
    lazy var reduced = NSWorkspace.shared.accessibilityDisplayShouldReduceMotion
    for id in updates {
      if states[id]?.moves != nil { host.place(id, in: snapshot) }
      guard let row: ExactSceneKeyframeAnim = snapshot.row(id, .keyframeanim),
        let view = host.views[id], let layer = view.layer, let node = snapshot.node(id)
      else {
        timelines.remove(id)
        if let old = states.removeValue(forKey: id) {
          // Removing a future exit does not change the current fade's destination.
          let sameTarget =
            old.layer === host.views[id]?.layer
            && old.generation == snapshot.node(id)?.generation
            && old.basis.opacity == old.layer?.opacity
          old.clear(keepingReturn: sameTarget && !reduced)
        }
        continue
      }
      let wire = snapshot.sideText(id, .keyframeanim)
      let transform: ExactSceneTransform? = snapshot.row(id, .transform)
      let r = transform ?? .init()
      let factors = transform?.factors ?? CGPoint(x: 1, y: 1)
      let (w, h) = (Float(view.bounds.width) / 100, Float(view.bounds.height) / 100)
      let basis = Basis(
        reduced: reduced, opacity: layer.opacity, w: w, h: h,
        angle: r.axis_z < 0 ? -r.angle : r.angle, x: r.tx + r.tx_pct * w, y: r.ty + r.ty_pct * h,
        scale: Float(factors.x),
        list: MotionList(transform, centre: CGPoint(x: view.bounds.midX, y: view.bounds.midY)),
        scaleY: factors.y != factors.x ? Float(factors.y) : nil)
      var old = states[id]
      if old?.layer !== layer || old?.generation != node.generation {
        old?.clear()
        old = nil
      }
      var previous = old?.basis
      if !basis.list.active, old?.channels.rotate == nil, old?.channels.scale == nil,
        previous?.scale.sign == basis.scale.sign
      {
        previous?.scale = basis.scale
        previous?.scaleY = basis.scaleY
      }
      let start = MacAnimationStart(row)
      let startChanged = old?.start.ms != start.ms
      let unchanged = !startChanged && old.map { $0.wire == wire && previous == basis } == true
      if unchanged, start.ms == nil { continue }
      let newStart = startChanged && start.ms != nil
      // Newly mounted layers can still be waiting for AppKit to attach
      // their ancestors. Start them on the window's existing clock.
      let now = (host.layer ?? layer).convertTime(CACurrentMediaTime(), from: nil)
      let sinceStart = start.elapsed(host)
      // A layout can arrive before the wake notification. Allow for the time between clock reads.
      var drifted = false
      if !startChanged, start.ms != nil, let old {
        drifted = zip(old.clocks, old.enter).contains { clock, spec in
          guard clock.pause == nil else { return false }
          let elapsed = now - clock.start
          return abs(elapsed - (sinceStart ?? 0)) > 0.005
            && elapsed < Double(spec.delayMs) / 1000 + spec.activeDuration
        }
      }
      if unchanged, !drifted { continue }
      guard let decoded = MotionWire.decode(wire) else {
        timelines.remove(id)
        states.removeValue(forKey: id)?.clear()
        continue
      }
      // AppKit attaches the view before it attaches the backing layer.
      if old == nil, let address = decoded.exitAddress,
        let departure = (layer.superlayer ?? view.superview?.layer)?.sublayers?.first(where: {
          ($0 as? Departure)?.address == address
        }) as? Departure
      {
        if !reduced, Channels(decoded.enter).opacity == nil {
          returnOpacity(departure, to: layer, now: now)
        }
        departure.cancel?()
        departure.removeFromSuperlayer()
      }
      let wasDriven = timelines.drives(id)
      let driven = timelines.update(id, decoded.timeline, decoded.enter)
      let continuing = !newStart && !wasDriven
      let clocks =
        driven
        ? []
        : decoded.enter.enumerated().map { i, spec -> Clock in
          var elapsed = sinceStart ?? 0
          if continuing, let old, old.enter.indices.contains(i),
            start.ms == nil || (spec.paused && old.clocks[i].pause != nil),
            Self.sameSpecIgnoringPaused(old.enter[i], spec)
          {
            elapsed = old.clocks[i].pause ?? (now - old.clocks[i].start)
          }
          return (now - elapsed, spec.paused ? elapsed : nil)
        }
      var channels = Channels(decoded.enter)
      let moves = driven ? channels.translate : nil
      if driven { channels.translate = nil }
      if newStart || drifted || driven || wasDriven || old?.enter != decoded.enter
        || previous != basis
      {
        old?.clear(
          keepingReturn: !reduced && channels.opacity == nil && previous?.opacity == basis.opacity)
        if !driven {
          play(decoded.enter, layer, basis, now, clocks: clocks, channels: channels) {
            animation, key, i in
            watchEntry(
              host, id, animation, key,
              continuing && old?.enter.indices.contains(i) == true
                && old?.enter[i] == decoded.enter[i])
          }
        }
      }
      states[id] = State(
        layer: layer, generation: node.generation, start: start, wire: wire, enter: decoded.enter,
        exit: decoded.exit, channels: channels, clocks: clocks, basis: basis, moves: moves)
    }
    timelines.sync(host, snapshot)
  }

  func play(
    _ specs: [MotionAnimSpec], _ layer: CALayer, _ b: Basis, _ now: Double, clocks: [Clock]? = nil,
    channels: Channels? = nil, observe: (CAAnimation, String, Int) -> Void = { _, _, _ in }
  ) {
    let writers = channels ?? Channels(specs)
    let prefix = clocks == nil ? "exact.exit" : "exact.keyframe"
    func install(_ index: Int?, _ track: Track) {
      guard let i = index else { return }
      let paused = clocks?[i].pause
      let elapsed = paused ?? clocks.map { now - $0[i].start } ?? 0
      let key = "\(prefix).\(i).\(track.path)"
      play(
        specs[i], layer, key, elapsed, paused != nil || specs[i].paused, b.reduced, clocks == nil,
        now, track
      ) {
        if !specs[i].infinite { observe($0, key, i) }
      }
    }
    if let i = specs.lastIndex(where: { !$0.transforms.isEmpty }) {
      let spec = specs[i]
      let pause = clocks?[i].pause
      let elapsed = pause ?? clocks.map { now - $0[i].start } ?? 0
      let delay = Double(spec.delayMs) / 1000 - elapsed
      let key = "\(prefix).\(i).transform"
      let moved = CATransform3DMakeTranslation(CGFloat(b.x), CGFloat(b.y), 0)
      let turn = CATransform3DRotate(moved, CGFloat(b.angle) * .pi / 180, 0, 0, 1)
      let base = CATransform3DScale(turn, CGFloat(b.scale), CGFloat(b.scaleY ?? b.scale), 1)
      func matrix(_ list: MotionList) -> CATransform3D {
        b.list.applying(to: base, replacing: list)
      }
      // Core Animation fills a discrete track with its last interval. CSS
      // can jump to another value at the end of the delay or the final step.
      func fill(at end: Double) {
        guard spec.fillsAfter && spec.activeDuration.isFinite else { return }
        let list = listValue(spec, Self.finalDirectedProgress(spec), before: spec.finalBefore)
        let fill = CAKeyframeAnimation(keyPath: "transform")
        fill.beginTime = end
        fill.duration = 0.0001
        fill.fillMode = .forwards
        fill.isRemovedOnCompletion = false
        fill.values = Array(repeating: NSValue(caTransform3D: matrix(list)), count: 2)
        layer.add(fill, forKey: key + ".fill")
      }
      let paused = pause != nil || spec.paused
      if paused || b.reduced || spec.activeDuration == 0 || delay + spec.activeDuration <= 0 {
        let delayed = !paused && !b.reduced && delay > 0
        let current = Self.directedProgress(spec, atLocalTime: elapsed, earliest: -.infinity)
        let final =
          spec.fillsAfter && spec.activeDuration.isFinite ? Self.finalDirectedProgress(spec) : nil
        let progress = paused || delayed ? current : final
        if delayed || progress != nil {
          let before =
            paused || delayed
            ? spec.beforeFlag(at: elapsed, earliest: -.infinity) : spec.finalBefore
          let list = progress.map { listValue(spec, $0, before: before) } ?? MotionList()
          let value = NSValue(caTransform3D: matrix(list))
          let hold = CAKeyframeAnimation(keyPath: "transform")
          hold.beginTime = now
          hold.duration = delayed ? delay : 0.0001
          hold.fillMode = delayed ? .backwards : .both
          hold.isRemovedOnCompletion = delayed
          hold.values = [value, value]
          if delayed { observe(hold, key, i) }
          layer.add(hold, forKey: key)
        }
        if delayed { fill(at: now + delay) }
      } else if let tr = listTrack(spec, delayed: delay > 0, matrix) {
        let (anim, _) = makeAppleKeyframe(
          spec, "transform", tr.times, tr.values, tr.timings, layer, delay, clocks == nil, now: now)
        if delay == 0 { anim.beginTime = now }
        if spec.discrete && !spec.infinite && spec.fillsAfter {
          anim.fillMode = spec.fillsBefore ? .backwards : .removed
          anim.isRemovedOnCompletion = true
          fill(at: anim.beginTime + spec.activeDuration)
        }
        if !spec.infinite { observe(anim, key, i) }
        layer.add(anim, forKey: key)
      }
    }
    install(writers.opacity, ("opacity", { $0.opacity.map(Double.init) }))
    let axes =
      macScalePairs && (b.scaleY != nil || writers.scale.map { specs[$0].scalesAxes } == true)
    if axes {
      // Steps added first act first. CSS Transforms 2 scales a box before it turns.
      let y = b.scaleY ?? b.scale
      if b.scale != 0 {
        install(writers.scale, ("transform.scale.x", { $0.scale.map { Double($0.x / b.scale) } }))
      }
      if y != 0 {
        install(writers.scale, ("transform.scale.y", { $0.scale.map { Double($0.y / y) } }))
      }
    }
    install(writers.rotate, ("transform", { $0.rotate.map { Double($0 - b.angle) * .pi / 180 } }))
    if macScaleKeyframes && !axes && b.scale != 0 {
      install(writers.scale, ("transform.scale", { $0.scale.map { Double($0.x / b.scale) } }))
    }
    install(
      writers.translate,
      ("transform.translation.x", { $0.translate.map { Double($0.0 + $0.2 * b.w - b.x) } }))
    install(
      writers.translate,
      ("transform.translation.y", { $0.translate.map { Double($0.1 + $0.3 * b.h - b.y) } }))
  }

  private func play(
    _ spec: MotionAnimSpec, _ layer: CALayer, _ key: String, _ elapsed: Double, _ paused: Bool,
    _ reduced: Bool, _ exit: Bool, _ now: Double, _ track: Track, observe: (CAAnimation) -> Void
  ) {
    let scaling = track.path == "transform.scale"
    let axis = macScalePairs ? scaleAxes[track.path] : nil
    let path = scaling || axis != nil ? "transform" : track.path
    let resting = path == "opacity" ? Double(layer.opacity) : (scaling || axis != nil ? 1 : 0)
    // AppKit anchors the layer at its origin. Measure the centre through the
    // transform it holds: its placement, and on exit the entry it interrupted.
    func add(_ anim: CAKeyframeAnimation, key: String) {
      anim.isAdditive = path != "opacity"
      guard path == "transform" else { return layer.add(anim, forKey: key) }
      let c = CGPoint(x: layer.bounds.width / 2, y: layer.bounds.height / 2)
        .applying(layer.affineTransform())
      if scaling {
        // Apply scale after rotation. Move the origin on the same clock so
        // the presentation layer and the rendered image agree on the centre.
        let move = anim.copy() as! CAKeyframeAnimation
        move.keyPath = "position"
        move.values = (anim.values as! [Double]).map { s in
          NSValue(point: CGPoint(x: (1 - s) * c.x, y: (1 - s) * c.y))
        }
        layer.add(move, forKey: "\(key).position")
        for (axis, function) in [("x", CAValueFunctionName.scaleX), ("y", .scaleY)] {
          anim.valueFunction = CAValueFunction(name: function)
          layer.add(anim, forKey: "\(key).\(axis)")
        }
        return
      }
      // The window server applies each additive matrix after the last.
      anim.valueFunction = CAValueFunction(name: axis ?? .rotateZ)
      // A factor acts along the box's own axes. Undo the turn it rests at and restore it.
      let placed = layer.affineTransform()
      let flat = placed.a == 0 && placed.b == 0
      let turn =
        axis == nil ? 0 : flat ? atan2(-placed.c, placed.d) : atan2(placed.b, placed.a)
      for sign: CGFloat in [-1, 0, 1] {
        let pin = sign == 0 ? anim : anim.copy() as! CAKeyframeAnimation
        var step = CATransform3DMakeTranslation(sign * c.x, sign * c.y, 0)
        if turn != 0 {
          let turned = CATransform3DMakeRotation(sign * turn, 0, 0, 1)
          step =
            sign < 0 ? CATransform3DConcat(step, turned) : CATransform3DConcat(turned, step)
        }
        let move = NSValue(caTransform3D: step)
        if sign != 0 { (pin.valueFunction, pin.values) = (nil, anim.values?.map { _ in move }) }
        layer.add(pin, forKey: sign == 0 ? key : "\(key).\(sign)")
      }
    }
    let delay = Double(spec.delayMs) / 1000 - elapsed
    let active = spec.activeDuration
    func sample(_ progress: Double, before: Bool) -> Double {
      sampleTrack(
        spec: spec, progress: progress, before: before, resting: resting, extract: track.value,
        lerp: { $0 + ($1 - $0) * $2 }) ?? resting
    }

    if paused || reduced || active == 0 || delay + active <= 0 {
      let forward = spec.fillsAfter
      let final = Self.finalDirectedProgress(spec)
      let held = CAKeyframeAnimation(keyPath: path)
      (held.duration, held.fillMode, held.isRemovedOnCompletion) = (0.0001, .both, false)
      if paused {
        guard let p = Self.directedProgress(spec, atLocalTime: elapsed, earliest: -.infinity) else {
          return
        }
        held.values = Array(
          repeating: sample(p, before: spec.beforeFlag(at: elapsed, earliest: -.infinity)), count: 2
        )
      } else if !reduced && active == 0 && delay > 0 {
        let before =
          Self.directedProgress(spec, atLocalTime: elapsed, earliest: -.infinity).map {
            sample($0, before: spec.beforeFlag(at: elapsed, earliest: -.infinity))
          } ?? resting
        (held.calculationMode, held.keyTimes) = (.discrete, [0, 1])
        held.values = [before, forward ? sample(final, before: spec.finalBefore) : resting]
        (held.duration, held.beginTime, held.isRemovedOnCompletion) = (delay, now, !forward)
        observe(held)
      } else {
        guard forward && active.isFinite else { return }
        let value = sample(final, before: spec.finalBefore)
        guard value != resting else { return }
        held.values = [value, value]
      }
      return add(held, key: key)
    }
    guard
      let frames = buildTrack(
        spec: spec, reverse: spec.direction == 1 || spec.direction == 3, delayed: delay > 0,
        resting: resting, extract: track.value)
    else { return }
    let (anim, _) = makeAppleKeyframe(
      spec, path, frames.times, frames.values, frames.timings, layer, delay, exit, now: now)
    if delay == 0 { anim.beginTime = now }
    // Core Animation fills a stepped track with the last held interval.
    // CSS samples the endpoint, which can be on the other side of a jump.
    if !exit && !spec.infinite && spec.fillsAfter
      && spec.stops.contains(where: {
        if case .steps = $0.easing ?? spec.easing { return true }
        return false
      })
    {
      // Additive transforms would compose if both tracks owned the endpoint.
      let end = anim.beginTime + active
      anim.repeatCount = 0
      anim.repeatDuration = end.nextDown - anim.beginTime
      anim.fillMode = spec.fillsBefore ? .backwards : .removed
      anim.isRemovedOnCompletion = true
      let value = sample(Self.finalDirectedProgress(spec), before: spec.finalBefore)
      let fill = CAKeyframeAnimation(keyPath: path)
      fill.beginTime = end
      fill.values = [value, value]
      fill.duration = 0.0001
      fill.fillMode = .forwards
      fill.isRemovedOnCompletion = false
      add(fill, key: key + ".fill")
    }
    observe(anim)
    add(anim, key: key)
  }

  private func returnOpacity(_ departure: Departure, to layer: CALayer, now: Double) {
    guard var spec = departure.fade, let parent = departure.superlayer else { return }
    let opacity = (departure.presentation() ?? departure).opacity
    let elapsed = parent.convertTime(CACurrentMediaTime(), from: nil) - departure.start
    let delay = Double(spec.delayMs) / 1000
    let held = spec.fillsBefore && spec.stops.contains { $0.offset == 0 && $0.opacity != nil }
    let duration = min(
      Double(spec.durationMs) / 1000,
      departure.remaining + max(0, elapsed - (held ? min(0, delay) : delay)))
    guard opacity != layer.opacity, duration > 0 else { return }
    let easing = spec.stops.first { $0.offset == 0 && $0.opacity != nil }?.easing
    spec.stops = [
      MotionStopSpec(
        offset: 0, easing: easing, opacity: opacity, translate: nil, scale: nil, rotate: nil,
        background: nil)
    ]
    guard
      let frames = buildTrack(
        spec: spec, reverse: false, delayed: false, resting: layer.opacity, extract: { $0.opacity })
    else { return }
    let animation = CAKeyframeAnimation(keyPath: "opacity")
    animation.beginTime = now
    animation.duration = duration
    animation.keyTimes = frames.times
    animation.values = frames.values
    if spec.discrete {
      animation.calculationMode = .discrete
    } else {
      animation.timingFunctions = frames.timings
    }
    layer.add(animation, forKey: Self.returnKey)
  }

  // Only the image outlives the view. An exiting card neither receives
  // events nor remains in AppKit's accessibility tree.
  private func depart(
    _ source: CALayer, _ specs: [MotionAnimSpec], _ wire: String, _ b: Basis,
    _ pose: Pose?, scale: CGFloat, finish: @autoclosure () -> (Bool) -> Void
  ) {
    let visible = specs.contains {
      Double($0.durationMs) * Double($0.iterations) + Double($0.delayMs) > 0
    }
    let live = source.presentation() ?? source
    let bounds = source.bounds
    guard visible, let parent = source.superlayer, !bounds.isEmpty else { return }
    let factor = min(scale, 2048 / max(bounds.width, bounds.height))
    guard
      let context = macBitmapContext(
        Int(ceil(bounds.width * factor)), Int(ceil(bounds.height * factor)))
    else { return }
    let ghost = Departure()
    ghost.name = "exact.exit"
    // Before the first frame the model position has no additive scale offset.
    let correction = live === source ? .zero : pose?.correction ?? .zero
    ghost.position = CGPoint(x: live.position.x - correction.x, y: live.position.y - correction.y)
    ghost.anchorPoint = live.anchorPoint
    ghost.bounds = live.bounds
    ghost.transform = pose.map { CATransform3DMakeAffineTransform($0.matrix) } ?? live.transform
    ghost.zPosition = live.zPosition
    ghost.opacity = live.opacity
    ghost.contentsScale = factor
    // AppKit can flip an ancestor alone. Match the source's effective
    // coordinates when drawing into the bottom-up bitmap context.
    let flipped = source.contentsAreFlipped()
    if flipped { context.translateBy(x: 0, y: CGFloat(context.height)) }
    context.scaleBy(x: factor, y: flipped ? -factor : factor)
    context.translateBy(x: -bounds.origin.x, y: -bounds.origin.y)
    let alpha = source.opacity
    source.opacity = 1
    source.render(in: context)
    source.opacity = alpha
    guard let image = context.makeImage() else { return }
    ghost.contents = image
    parent.insertSublayer(ghost, above: source)
    CATransaction.begin()
    let finish = finish()
    ghost.cancel = { finish(false) }
    let now = parent.convertTime(CACurrentMediaTime(), from: nil)
    if let returning = source.animation(forKey: Self.returnKey) {
      ghost.remaining = max(0, returning.beginTime + returning.duration - now)
    }
    ghost.start = now
    ghost.address = MotionWire.decode(wire)?.exitAddress
    ghost.fade = Channels(specs).opacity.map { specs[$0] }
    CATransaction.setCompletionBlock { [weak ghost] in
      ghost?.removeFromSuperlayer()
      finish(true)
    }
    play(specs, ghost, pose?.basis ?? b.shown(live.affineTransform()), now)
    CATransaction.commit()
  }
}

@inline(__always) private func macExitResult<T>(_: T, _: UInt32) -> (Bool) -> Void { { _ in } }
@inline(__always) private func watchEntry<T>(
  _: T, _: UInt32, _: CAAnimation, _: String, _: @autoclosure () -> Bool
) {}
