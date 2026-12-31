import UIKit

@MainActor private struct TimedBox {
  let id: UInt32
  let view = UIView(frame: CGRect(x: 0, y: 0, width: 80, height: 40))
  let session: SessionView
  let snap: Snapshot

  init(_ id: UInt32, _ session: SessionView, _ snap: Snapshot) {
    (self.id, self.session, self.snap) = (id, session, snap)
    session.addSubview(view)
    session.views[id] = view
    snap.nodes[id] = ExactSceneNode(node: id, generation: 1, width: 80, height: 40)
  }

  var animation: CAAnimation? { view.layer.animation(forKey: "exact.keyframe.0.opacity") }

  func show(_ wire: String, startingIn ms: Double) {
    let start = UInt32(truncatingIfNeeded: Int64(hostNow() - session.clockOrigin + ms))
    snap.keyframeAnims[id] = ExactSceneKeyframeAnim(node: id, flags: 5, start: start)
    show(wire)
  }

  func show(_ wire: String) {
    snap.keyframeWires[id] = Array(wire.utf8)
    session.syncMotionApply([id])
  }

  func begins(in seconds: Double, _ what: String) {
    guard let animation else { fatalError("\(what): no animation") }
    let left = animation.beginTime - view.layer.convertTime(CACurrentMediaTime(), from: nil)
    check(abs(left - seconds) < 0.05, "\(what): begins in \(left) s, not \(seconds)")
  }
}

/// `long` fades for 10 s. `early` fades for 1 s from 500 ms before its start. Both fill forwards
/// and come as running and paused.
@MainActor func checkStartAfterSleep(
  _ session: SessionView, _ snap: Snapshot, _ long: [String], _ early: [String]
) {
  let box = TimedBox(604, session, snap)
  let (running, paused) = (long[0], long[1])
  // The session's clock counts a sleep of one second and Core Animation's does not.
  func sleep() { session.clockOrigin -= 1000 }

  box.show(running, startingIn: -2000)
  box.show(paused)
  sleep()
  box.show(running)
  box.begins(in: -3, "resumed after a sleep")
  sleep()
  box.show(running)
  box.begins(in: -4, "updated after a sleep")
  sleep()
  NotificationCenter.default.post(name: UIScene.willEnterForegroundNotification, object: nil)
  box.begins(in: -5, "back in the foreground")

  let run = box.animation
  let timed = snap.keyframeAnims[box.id]!
  snap.keyframeAnims[box.id] = ExactSceneKeyframeAnim(node: box.id, flags: 1)
  box.show(running)
  check(box.animation === run, "clearing the start moved the running animation")
  snap.keyframeAnims[box.id] = timed
  box.show(running)
  check(box.animation != nil && box.animation !== run, "the same start did not play again")
  box.begins(in: -5, "the same start again")

  func shows(_ alpha: CGFloat, _ what: String) {
    let shown = box.view.alpha
    check(box.animation == nil && abs(shown - alpha) < 0.125, "\(what) shows \(shown)")
  }
  box.show(early[1], startingIn: 250)
  shows(0.25, "mounted paused after a negative delay")
  box.show(early[0], startingIn: 300)
  box.show(early[1])
  shows(0.2, "paused after a negative delay")
  box.show(early[1], startingIn: 60_000)
  shows(1, "paused before a negative delay")
}

/// The linear fades fill forwards. The stepped fade also fills backwards.
@MainActor func checkAnimationStart(
  _ session: SessionView, _ snap: Snapshot, _ running: String, _ paused: String, _ step: String
) {
  let box = TimedBox(603, session, snap)
  let (id, view) = (box.id, box.view)
  var animation: CAAnimation? { box.animation }
  func show(_ wire: String, startingIn ms: Double) { box.show(wire, startingIn: ms) }
  func begins(in seconds: Double, _ what: String) { box.begins(in: seconds, what) }
  show(paused, startingIn: 60_000)
  check(animation == nil && view.alpha == 1, "mounted paused before the start shows \(view.alpha)")
  show(paused, startingIn: -200)
  check(
    animation == nil && abs(view.alpha - 0.5) < 0.125, "mounted paused midway shows \(view.alpha)")
  show(running, startingIn: -200)
  begins(in: -0.2, "a view that mounts late")
  let first = animation
  NotificationCenter.default.post(name: UIScene.willEnterForegroundNotification, object: nil)
  session.syncMotionApply([id])
  check(animation === first, "an update with the same start replaced the animation")
  snap.keyframeAnims[id]!.start &+= 1
  session.syncMotionApply([id])
  check(animation != nil && animation !== first, "a 1 ms change must restart the animation")
  show(step, startingIn: 60_000)
  let hold = (animation as? CAKeyframeAnimation)?.values?.first as? NSNumber
  check(hold == 0, "before a future step: \(String(describing: hold))")
  show(running, startingIn: 60_000)
  begins(in: 60, "a later start")
  // Before its start, a paused animation without a backward fill leaves the box as it is.
  let start = snap.keyframeAnims[id]
  snap.keyframeWires[id] = Array(paused.utf8)
  session.syncMotionApply([id])
  check(animation == nil && view.alpha == 1, "a pause before the start shows \(view.alpha)")
  usleep(60_000)
  snap.keyframeWires[id] = Array(running.utf8)
  session.syncMotionApply([id])
  check(snap.keyframeAnims[id]?.start == start?.start, "the start moved")
  begins(in: 59.94, "an animation that goes on")
  show(running, startingIn: -60_000)
  check(animation == nil && view.alpha == 1, "an animation that is over shows \(view.alpha)")
  show(running, startingIn: -100)
  begins(in: -0.1, "a new start")
}
