import Metal
import QuartzCore

extension ExactMacAppDelegate {
  @MainActor func exerciseWindow() {
    applicationDidFinishLaunching(Notification(name: NSApplication.didFinishLaunchingNotification))
    let host = sessionView!
    var errors = [String]()
    func wait(_ label: String, _ done: () -> Bool) {
      let limit = Date().addingTimeInterval(8)
      while !done() {
        if Date() >= limit { fatalError("waiting for \(label), \(errors)") }
        window?.layoutIfNeeded()
        RunLoop.main.run(mode: .default, before: Date().addingTimeInterval(0.02))
      }
    }
    wait("mount") { host.testIds.values.contains("note") }
    func id(_ name: String) -> UInt32 { host.testIds.first { $0.value == name }!.key }
    func layer(_ name: String) -> CALayer { host.views[id(name)]!.layer! }
    func track(_ name: String, _ path: String = "opacity") -> CAKeyframeAnimation? {
      layer(name).animation(forKey: "exact.keyframe.0." + path) as? CAKeyframeAnimation
    }
    func note() -> CAKeyframeAnimation { track("note", "transform.translation.x")! }
    func press(_ name: String) {
      let revision = host.snapshot!.header.revision
      precondition(host.performAccessiblePress(id(name)))
      wait(name) { host.snapshot!.header.revision != revision }
    }
    func wake() {
      NSWorkspace.shared.notificationCenter.post(name: NSWorkspace.didWakeNotification, object: nil)
    }
    func check(_ label: String, _ value: Double?, _ expected: Double, _ tolerance: Double = 0.005) {
      if let value, abs(value - expected) <= tolerance { return }
      errors.append("\(label) got \(String(describing: value)), expected \(expected)")
    }
    func height(_ name: String) -> Double? {
      (track(name, "transform")?.values?.first as? NSValue).map {
        Double($0.caTransform3DValue.m22)
      }
    }
    let zero =
      layer("note").convertTime(CACurrentMediaTime(), from: nil)
      - (macHostNowMs() - macAnimationOrigin(host.session!)) / 1000
    check("step", track("step")?.values?.first as? Double, 0)
    check("jump", height("jump"), 1)
    let device = MTLCreateSystemDefaultDevice()!
    drawKeyframes(
      layer("note"), zero, [59.5, 60, 60.5], device, side: 320, at: CGPoint(x: 160, y: 20)
    ) {
      i, ink in
      abs(ink.minX - CGFloat([260, 160, 60][i])) <= 2
    }
    check("late", track("late")?.beginTime, zero - 30)
    let held = track("hold")
    let instant = track("instant")
    let finished = track("finished")!
    check("zero duration", instant?.values?.first as? Double, 1)
    check("paused", held?.values?.first as? Double, 0.25, 0.04)
    check("paused list", height("list"), 1.25, 0.04)
    check("sample", host.fades.scale(id("hold"), resting: 1).map { Double($0) }, 1.25, 0.04)

    // Advance the session relative to the layer, first before the notification and then on wake.
    host.layer!.timeOffset -= 5
    host.fades.apply(host, host.snapshot!, [id("late")])
    check("before wake", track("late")?.beginTime, zero - 35)
    wake()
    check("wake", note().beginTime, zero + 54)
    if finished !== track("finished") { errors.append("wake replaced finished animation") }
    if instant !== track("instant") { errors.append("wake replaced paused animation") }
    press("resume")
    check("resume", track("hold")?.beginTime, zero - 35)
    let original = note()
    press("change")
    check("new start", note().beginTime - original.beginTime, 0.001, 0.0005)
    let changed = note()
    press("clear")
    check("clear", note().beginTime, changed.beginTime, 0)
    host.layer!.timeOffset -= 5
    wake()
    check("wake after clear", note().beginTime, changed.beginTime, 0)
    press("change")
    check("restored", note().beginTime, zero + 49.001)

    // Core Animation discards an offscreen window's tracks.
    window!.orderFrontRegardless()
    press("watch")
    let running = note()
    wait("start") { layer("note").convertTime(CACurrentMediaTime(), from: nil) > running.beginTime }
    press("resize")
    check("resized", layer("note").bounds.width, 20)
    check("continued", note().beginTime, running.beginTime)
    wait("completion after resize") { host.snapshot?.text(id("count")) == "1" }

    let last = track("late")!
    host.layer!.timeOffset -= 5
    host.retireWindow()
    wake()
    if last !== track("late") { errors.append("retired window restarted") }

    // Count deliveries past teardown, even if the handler would ignore them.
    let observer = class_getInstanceMethod(
      SessionView.self, #selector(SessionView.resumeTimedAnimations))!
    var callbacks = 0
    let count: @convention(block) (SessionView) -> Void = { _ in callbacks += 1 }
    let previous = method_setImplementation(observer, imp_implementationWithBlock(count))
    defer { imp_removeBlock(method_setImplementation(observer, previous)) }
    wait("teardown") { host.session == nil }
    wake()
    if callbacks != 0 { errors.append("retired window still observed wake") }
    if !errors.isEmpty { fatalError(errors.joined(separator: ", ")) }
  }
}
