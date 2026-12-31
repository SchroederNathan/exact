import AVFoundation
import CoreImage

private final class AVCaptureDevice: NSObject {
  static let wasDisconnectedNotification = AVFoundation.AVCaptureDevice.wasDisconnectedNotification
  static func `default`(for type: AVMediaType) -> AVCaptureDevice? { AVCaptureDevice() }
  var activeFormat: AVCaptureDevice { self }
  let minFrameDuration = CMTime(value: 1, timescale: 120)
  let maxFrameDuration = CMTime(value: 1, timescale: 15)
  var videoSupportedFrameRateRanges: [AVCaptureDevice] { [self] }
  var activeVideoMinFrameDuration = CMTime.invalid {
    didSet { precondition(activeVideoMinFrameDuration <= activeVideoMaxFrameDuration) }
  }
  var activeVideoMaxFrameDuration = CMTime(value: 1, timescale: 120)
  var locked = false
  func lockForConfiguration() throws { locked = true }
  func unlockForConfiguration() { locked = false }
}

private struct AVCaptureDeviceInput {
  let device: AVCaptureDevice
  init(device: AVCaptureDevice) throws { self.device = device }
}

private final class AVCaptureSession: NSObject {
  static let runtimeErrorNotification = AVFoundation.AVCaptureSession.runtimeErrorNotification
  static let wasInterruptedNotification = AVFoundation.AVCaptureSession.wasInterruptedNotification
  static let didStopRunningNotification = AVFoundation.AVCaptureSession.didStopRunningNotification
  var sessionPreset = AVFoundation.AVCaptureSession.Preset.high
  var device: AVCaptureDevice!
  var registrations = Set<ObjectIdentifier>()
  func removeObserver(_ observer: NSObjectProtocol) {
    NotificationCenter.default.removeObserver(observer)
    precondition(registrations.remove(ObjectIdentifier(observer)) != nil)
  }
  var opens = true
  var isRunning = false
  func beginConfiguration() {}
  func commitConfiguration() {}
  func canSetSessionPreset(_ preset: AVFoundation.AVCaptureSession.Preset) -> Bool { true }
  func canAddInput(_ input: AVCaptureDeviceInput) -> Bool { true }
  func addInput(_ input: AVCaptureDeviceInput) { device = input.device }
  func removeInput(_ input: AVCaptureDeviceInput) { device = nil }
  var acceptsOutput = true
  func canAddOutput(_ output: AVCaptureVideoDataOutput) -> Bool { acceptsOutput }
  func addOutput(_ output: AVCaptureVideoDataOutput) {}
  func startRunning() {
    precondition(
      device.locked && device.activeVideoMinFrameDuration == CMTime(value: 1, timescale: 60))
    precondition(device.activeVideoMaxFrameDuration == device.maxFrameDuration)
    isRunning = opens
  }
  func stopRunning() { isRunning = false }
}

extension FaceReader {
  @MainActor fileprivate func refuseOutput() async -> Bool {
    session.acceptsOutput = false
    let result = await start()
    precondition(session.device == nil, "Input retained after output refusal")
    return result
  }

  @MainActor fileprivate func open(_ succeeds: Bool) async -> Bool {
    session.opens = succeeds
    let result = await start()
    queue.sync {
      for observer in observers { session.registrations.insert(ObjectIdentifier(observer)) }
      precondition(output.sampleBufferDelegate === self && observers.count == 4)
      precondition(session.isRunning == succeeds && !session.device.locked)
    }
    return result
  }

  fileprivate func checkStopped() {
    queue.sync {
      precondition(!session.isRunning && output.sampleBufferDelegate == nil && observers.isEmpty)
      precondition(session.registrations.isEmpty)
    }
  }

  @MainActor fileprivate func post(_ event: Notification.Name) async {
    NotificationCenter.default.post(name: event, object: session)
    await withCheckedContinuation { done in DispatchQueue.main.async { done.resume() } }
    checkStopped()
  }
}

extension FaceTrackingModule {
  fileprivate var active: FaceReader? { reader }

  func start() async throws -> Bool {
    try await startFaceTracking(context: .init(), args: .init())
  }

  func replay(_ samples: [SIMD64<Float>]) async {
    let source = reader!
    let sent = DispatchSemaphore(value: 0)
    queue.async {
      for (index, sample) in samples.enumerated() { source.deliver(sample, at: Double(index)) }
      sent.signal()
    }
    // Capture must finish even when the renderer cannot run yet.
    precondition(sent.wait(timeout: .now() + 5) == .success)
    precondition(latest == nil)
    await withCheckedContinuation { done in DispatchQueue.main.async { done.resume() } }
    precondition(latest?.time == Double(samples.count - 1) && renderer.sample == samples.last)
  }

  func overlap() async throws {
    var requests = 0
    var second: Task<Bool, Error>?
    context.beforeReply = { _ in
      requests += 1
      precondition(requests == 1)
      second = Task { try await self.start() }
      let deadline = ContinuousClock.now + .seconds(5)
      while self.waiters.count < 2 {
        precondition(ContinuousClock.now < deadline)
        await Task.yield()
      }
    }
    let started = try await start()
    let joined = try await second!.value
    context.beforeReply = nil
    precondition(started && joined && requests == 1)
    let original = reader!
    let repeated = try await start()
    precondition(repeated && reader === original)
  }
}

@main struct Replay {
  @MainActor static func main() async throws {
    // Vision landmark bounds in pixels from five unmirrored 640 × 480 frames.
    func box(_ x: Double, _ y: Double, _ w: Double, _ h: Double) -> CGRect {
      CGRect(x: x, y: y, width: w, height: h)
    }
    func frame(
      _ right: CGRect, _ left: CGRect, _ lips: CGRect, _ yaw: Float,
      _ pitch: Float, _ roll: Float
    ) -> SIMD64<Float> {
      FaceFrame(rightEye: right, leftEye: left, lips: lips, yaw: yaw, pitch: pitch, roll: roll)
        .values
    }
    let recorded = [
      frame(
        box(312, 265, 31.3, 8.4), box(389, 268, 31.2, 8.4), box(355, 185, 28.3, 1.5), 0.029, -0.123,
        -0.026),
      frame(
        box(313, 236, 29.6, 4.7), box(392, 240, 29.6, 3.7), box(356, 153, 28.1, 2), 0.014, 0.103,
        0.009),
      frame(
        box(299, 241, 30.6, 7.6), box(378, 247, 31.7, 8.6), box(344, 153, 29.9, 5.94), -0.016,
        0.175, -0.025),
      frame(
        box(261, 259, 25.9, 8.2), box(326, 265, 33.1, 8.9), box(285, 170, 26.4, 6.2), -0.455, 0.167,
        -0.095),
      frame(
        box(365, 217, 31.9, 8.9), box(436, 225, 26.9, 8.3), box(420, 129, 26.6, 6.6), 0.423, 0.222,
        0.018),
    ]
    // The larger face looks forward. The smaller face turns about 44 degrees.
    let faces = CIImage(contentsOf: URL(fileURLWithPath: CommandLine.arguments[1]))!
    let context = CIContext()
    func detect(_ source: CIImage, tiltedBy angle: CGFloat) throws -> SIMD64<Float> {
      let tilted = source.transformed(by: CGAffineTransform(rotationAngle: angle))
      let image = context.createCGImage(tilted, from: tilted.extent)!
      return try FaceFrame.detect(
        VNImageRequestHandler(cgImage: image),
        size: CGSize(width: image.width, height: image.height))!
    }
    var hasPitch = false
    for angle in [0.0, -0.35, 0.35] {
      let sample = try detect(faces, tiltedBy: angle)
      precondition(abs(sample[53]) < 0.15, "Expected the larger face")
      if angle != 0 {
        precondition(sample[54] * Float(angle) > 0.03, "Tilt reversed")
      }
      // Remove the yaw and roll contribution to the quaternion's x component.
      if abs(sample[55] * sample[52] + sample[53] * sample[54]) > 0.01 { hasPitch = true }
    }
    precondition(hasPitch, "Missing head pitch")

    // Two 480 × 640 frames with relaxed and raised inner brows, after leveling.
    func brow(_ coordinates: [(Double, Double)]) -> [CGPoint] {
      coordinates.map { CGPoint(x: $0.0, y: $0.1) }
    }
    let relaxed = FaceFrame(
      rightEye: box(225, 263, 31.4, 11.3), leftEye: box(300, 259, 31.3, 10.2), lips: .null,
      rightBrow: brow([(212, 296), (237, 301), (261, 293), (259, 285), (237, 292), (213, 290)]),
      leftBrow: brow([(349, 285), (327, 293), (303, 289), (304, 281), (326, 284), (347, 279)])
    )
    let raised = FaceFrame(
      rightEye: box(211, 339, 31.1, 6.4), leftEye: box(285, 341, 28.9, 5.7), lips: .null,
      rightBrow: brow([(192, 368), (215, 383), (243, 383), (243, 372), (217, 373), (194, 362)]),
      leftBrow: brow([(329, 371), (309, 384), (285, 383), (286, 372), (308, 374), (328, 365)])
    )
    precondition(relaxed.values[2] < 0.1 && raised.values[2] > 0.65)
    // Pass the five original images, optionally followed by the two brow frames.
    let images = try CommandLine.arguments.dropFirst(2).map { path in
      let url = URL(fileURLWithPath: path)
      let image = CIImage(contentsOf: url)!
      return try FaceFrame.detect(VNImageRequestHandler(url: url), size: image.extent.size)!
    }
    if let path = CommandLine.arguments.dropFirst(2).first {
      let neutral = CIImage(contentsOf: URL(fileURLWithPath: path))!
      for angle in [-0.35, 0.35] {
        let sample = try detect(neutral, tiltedBy: angle)
        precondition(sample[54] * Float(angle) > 0.03)
        precondition(sample[24] < 0.2 && sample[20] < 0.2 && sample[21] < 0.2)
      }
    }
    if images.count == 7 {
      print("Inner brow", images[5][2], images[6][2])
      precondition(images[5][2] < 0.1 && images[6][2] > 0.65, "Missing inner brow lift")
    }
    let samples = images.isEmpty ? recorded : images
    let (rest, blink, open, right, left) = (
      samples[0], samples[1], samples[2], samples[3], samples[4]
    )
    precondition(blink[8] > rest[8] + 0.6 && blink[9] > rest[9] + 0.3)
    precondition(open[24] > rest[24] + 0.3)
    precondition((-0.3 ... -0.15).contains(right[53]) && (0.15...0.3).contains(left[53]))
    precondition(rest[52] < 0 && open[52] > 0 && right[54] < 0)
    for sample in [rest, blink, open, right, left] {
      precondition((0..<52).allSatisfy { (0...1).contains(sample[$0]) })
      precondition(sample[51] == 0 && sample[59] == 1 && sample[63] == 1)
      precondition(abs((52..<56).reduce(Float(0)) { $0 + sample[$1] * sample[$1] } - 1) < 0.001)
    }
    let expression = FaceFrame(
      rightEye: box(0, 0, 30, 12), leftEye: box(80, 0, 30, 6), lips: .null,
      mouth: box(0, -60, 40, 20), rightBrow: [CGPoint(x: 0, y: 29), CGPoint(x: 30, y: 35)],
      leftBrow: [CGPoint(x: 80, y: 10), CGPoint(x: 110, y: 14)]
    ).values
    precondition(expression[4] > 0 && expression[0] > 0 && expression[21] > 0)
    precondition(expression[37] > 0 && expression[24] == 0)
    let module = FaceTrackingModule()
    module.context.allowed = false
    let started = try await module.startFaceTracking(context: .init(), args: .init())
    precondition(!started)
    module.context.allowed = true
    module.openCamera = { await $0.refuseOutput() }
    let refused = try await module.start()
    precondition(!refused)
    var attempted: FaceReader?
    module.openCamera = { reader in
      attempted = reader
      return await reader.open(false)
    }
    let unavailable = try await module.start()
    precondition(!unavailable && module.active == nil)
    attempted!.checkStopped()
    for duringPermission in [true, false] {
      let cancel: () -> Void = { withUnsafeCurrentTask { $0?.cancel() } }
      module.context.beforeReply = { _ in if duringPermission { cancel() } }
      attempted = nil
      module.openCamera = { reader in
        attempted = reader
        let result = await reader.open(true)
        precondition(!duringPermission)
        cancel()
        return result
      }
      do {
        _ = try await Task { try await module.start() }.value
        preconditionFailure("Cancelled start succeeded")
      } catch is CancellationError {}
      precondition(module.active == nil && (attempted == nil) == duringPermission)
      attempted?.checkStopped()
    }
    module.context.beforeReply = nil
    var caller: Task<Bool, Error>!
    module.openCamera = { reader in
      attempted = reader
      let running = await reader.open(true)
      caller.cancel()
      return running
    }
    caller = Task { try await module.start() }
    do {
      _ = try await caller.value
      preconditionFailure("Last waiter left the camera running")
    } catch is CancellationError {}
    precondition(module.active == nil)
    attempted!.checkStopped()
    module.openCamera = { reader in
      attempted = reader
      let result = await reader.open(true)
      try! await module.stopFaceTracking(context: .init(), args: .init())
      return result
    }
    let stopped = try await module.start()
    precondition(!stopped && module.active == nil)
    attempted!.checkStopped()
    module.openCamera = { await $0.open(true) }
    try await module.checkCancellation { $0.active != nil }
    try await module.overlap()
    let first = module.active!
    await module.replay(samples)
    for (index, sample) in samples.enumerated() {
      module.frame(first, sample, at: Double(index))
      precondition(module.latest?.time == Double(index) && module.renderer.sample == sample)
    }
    module.frame(first, nil, at: 5)
    module.frame(first, nil, at: 6)
    precondition(module.renderer.resets == 1 && module.latest == nil)
    try await module.stopFaceTracking(context: .init(), args: .init())
    first.checkStopped()
    let restarted = try await module.start()
    precondition(restarted)
    let second = module.active!
    module.frame(second, open, at: 7)
    module.frame(first, rest, at: 8)
    module.failed(first)
    precondition(module.renderer.sample == open)
    await second.post(AVCaptureSession.runtimeErrorNotification)
    precondition(module.renderer.resets == 2 && module.latest == nil)
    let resumed = try await module.start()
    precondition(resumed)
    await module.active!.post(AVCaptureSession.wasInterruptedNotification)
    precondition(module.active == nil)
    let live = try await module.start()
    precondition(live)
    let last = module.active!
    module.frame(last, open, at: 9)
    module.destroy()
    last.checkStopped()
    precondition(module.renderer.resets == 3 && module.latest == nil)
    let reopened = try await module.start()
    precondition(!reopened && module.active == nil)
  }
}
