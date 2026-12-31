import AVFoundation
@_spi(Camera) import ExactAppModules
import ExactModules
import ExactVision
import UIKit
import os

@MainActor final class TestScene: NSObject {
  var activationState = UIScene.ActivationState.foregroundActive
  @objc dynamic var effectiveGeometry = Geometry(.portrait)
  final class Geometry: NSObject {
    let interfaceOrientation: UIInterfaceOrientation
    init(_ orientation: UIInterfaceOrientation) { interfaceOrientation = orientation }
  }
}

final class TestWindow: UIWindow {
  let scene = TestScene()
}

extension UIWindow {
  var testScene: TestScene? { (self as? TestWindow)?.scene }
}

// Camera boundaries for a simulator without a lens. Deliver one landscape frame on the camera queue.
final class AVCaptureDevice: NSObject, @unchecked Sendable {
  typealias Position = AVFoundation.AVCaptureDevice.Position
  struct Range {
    let minFrameRate: Double
    let maxFrameRate: Double
    var minFrameDuration: CMTime { CMTime(value: 1, timescale: Int32(maxFrameRate)) }
    var maxFrameDuration: CMTime { CMTime(value: 1, timescale: Int32(minFrameRate)) }
  }

  final class Format: NSObject {
    let mediaType = AVMediaType.video
    let unsupportedCaptureOutputClasses: [AnyClass] = []
    let formatDescription: CMFormatDescription
    let videoSupportedFrameRateRanges: [Range]
    init(_ width: Int32, _ height: Int32, _ maximum: Double) {
      var description: CMFormatDescription?
      precondition(
        CMVideoFormatDescriptionCreate(
          allocator: nil, codecType: kCVPixelFormatType_32BGRA, width: width, height: height,
          extensions: nil, formatDescriptionOut: &description) == noErr)
      formatDescription = description!
      videoSupportedFrameRateRanges = [
        Range(minFrameRate: width == 320 ? 5 : 15, maxFrameRate: maximum)
      ]
    }
  }

  let formats: [Format]
  weak var session: AVCaptureSession?
  @objc dynamic var activeFormat: Format {
    didSet { if activeFormat !== oldValue { session?.sessionPreset = .inputPriority } }
  }
  @objc dynamic var activeVideoMinFrameDuration = CMTime(value: 1, timescale: 30)
  var activeVideoMaxFrameDuration = CMTime(value: 1, timescale: 15)
  func reset() {
    activeFormat = formats[0]
    activeVideoMinFrameDuration = CMTime(value: 1, timescale: 30)
    activeVideoMaxFrameDuration = CMTime(value: 1, timescale: 15)
  }
  func lockForConfiguration() throws {}
  func unlockForConfiguration() {}
  required init(position: Position) {
    self.position = position
    formats = [
      Format(1280, 720, 30), Format(320, 240, 15), Format(1280, 720, position == .front ? 30 : 60),
    ]
    activeFormat = formats[0]
  }

  let position: Position
  static let allowed = TaskLocal(wrappedValue: true)
  static func requestAccess(for type: AVMediaType) async -> Bool { allowed.get() }
  static func `default`(
    _ type: AVFoundation.AVCaptureDevice.DeviceType, for media: AVMediaType,
    position: Position
  ) -> Self? { Self(position: position) }
  static func `default`(for media: AVMediaType) -> Self? { Self(position: .unspecified) }
  static let wasDisconnectedNotification = AVFoundation.AVCaptureDevice.wasDisconnectedNotification
  let isConnected = true
  struct RotationCoordinator {
    let device: AVCaptureDevice
    let previewLayer: CALayer?
    let videoRotationAngleForHorizonLevelCapture: CGFloat = 0
  }
}

final class AVCaptureDeviceInput {
  let device: AVCaptureDevice
  init(device: AVCaptureDevice) throws { self.device = device }
}

final class AVCaptureConnection: NSObject {
  let videoRotationAngle: CGFloat = 0
  var isVideoMirroringSupported = true
  var automaticallyAdjustsVideoMirroring = true
  var isVideoMirrored = false
  var videoOrientation = AVCaptureVideoOrientation.portrait
}

@objc protocol AVCaptureVideoDataOutputSampleBufferDelegate: AnyObject {
  @objc optional func captureOutput(
    _ output: AVCaptureOutput, didOutput sample: CMSampleBuffer,
    from connection: AVCaptureConnection)
}
protocol AVCaptureAudioDataOutputSampleBufferDelegate {}

class AVCaptureOutput: NSObject {}

final class AVCaptureAudioDataOutput: AVCaptureOutput {
  func setSampleBufferDelegate(
    _ delegate: AVCaptureAudioDataOutputSampleBufferDelegate?, queue: DispatchQueue
  ) {}
}

final class AVCaptureVideoDataOutput: AVCaptureOutput {
  static let frameSize = OSAllocatedUnfairLock(initialState: (width: 640, height: 480))
  weak var sampleBufferDelegate: AVCaptureVideoDataOutputSampleBufferDelegate?
  let availableVideoPixelFormatTypes = [kCVPixelFormatType_32BGRA]
  var alwaysDiscardsLateVideoFrames = false
  private let video = AVCaptureConnection()
  func connection(with type: AVMediaType) -> AVCaptureConnection? { video }
  func setSampleBufferDelegate(
    _ delegate: AVCaptureVideoDataOutputSampleBufferDelegate?, queue: DispatchQueue
  ) {
    sampleBufferDelegate = delegate
    dispatchPrecondition(condition: .onQueue(queue))
    precondition(video.videoOrientation == .landscapeRight && !video.isVideoMirrored)
    precondition(!video.automaticallyAdjustsVideoMirroring)
    var frame: CVPixelBuffer?
    let size = Self.frameSize.withLock { $0 }
    CVPixelBufferCreate(nil, size.width, size.height, kCVPixelFormatType_32BGRA, nil, &frame)
    // The front camera mirrors this label back before the detector reads it.
    let fixture = URL(fileURLWithPath: #filePath).deletingLastPathComponent()
      .appendingPathComponent("../../../vision/tests/qr.png").standardizedFileURL
    let label = CIImage(contentsOf: fixture)!.oriented(.upMirrored)
      .transformed(by: .init(translationX: 40, y: 40))
    CoreImage.CIContext().render(label, to: frame!)
    let sample = try! CMSampleBuffer(
      imageBuffer: frame!, formatDescription: CMVideoFormatDescription(imageBuffer: frame!),
      sampleTiming: CMSampleTimingInfo(
        duration: .invalid, presentationTimeStamp: .zero, decodeTimeStamp: .invalid))
    delegate?.captureOutput?(self, didOutput: sample, from: video)
  }
}

final class AVCaptureSession: NSObject, @unchecked Sendable {
  private let running = OSAllocatedUnfairLock(initialState: false)
  var isRunning: Bool { running.withLock { $0 } }
  let isInterrupted = false
  static let wasInterruptedNotification = AVFoundation.AVCaptureSession.wasInterruptedNotification
  static let runtimeErrorNotification = AVFoundation.AVCaptureSession.runtimeErrorNotification
  static let didStopRunningNotification = AVFoundation.AVCaptureSession.didStopRunningNotification
  let preview = AVCaptureConnection()
  let synchronizationClock: CMClock? = CMClockGetHostTimeClock()
  var automaticallyConfiguresApplicationAudioSession = true
  private(set) var inputs = [AnyObject]()
  private(set) var outputs = [AVCaptureOutput]()
  var camera: AVCaptureDevice { (inputs[0] as! AVCaptureDeviceInput).device }
  enum Preset { case high, inputPriority }
  var sessionPreset = Preset.high
  func canSetSessionPreset(_ preset: Preset) -> Bool { true }
  func beginConfiguration() {}
  // Every preset except input priority lets the session choose the format and rate.
  func commitConfiguration() { if sessionPreset == .high { camera.reset() } }
  func canAddInput(_ input: AVCaptureDeviceInput) -> Bool { true }
  func canAddOutput(_ output: AVCaptureOutput) -> Bool { true }
  func addInput(_ input: AVCaptureDeviceInput) {
    inputs.append(input)
    guard inputs.count == 1 else { return }
    input.device.session = self
    preview.isVideoMirrored = input.device.position == .front
  }
  func removeInput(_ input: AVCaptureDeviceInput) { inputs.removeAll { $0 === input } }
  func addOutput(_ output: AVCaptureOutput) { outputs.append(output) }
  func removeOutput(_ output: AVCaptureOutput) { outputs.removeAll { $0 === output } }
  func startRunning() { running.withLock { $0 = true } }
  func stopRunning() { running.withLock { $0 = false } }
}

final class AVCaptureVideoPreviewLayer: CALayer {
  let session: AVCaptureSession
  var connection: AVCaptureConnection? { session.preview }
  var videoGravity = AVLayerVideoGravity.resize
  init(session: AVCaptureSession) {
    self.session = session
    super.init()
  }
  required init?(coder: NSCoder) { fatalError() }
}

final class CIContext: Sendable {
  static let created = Notification.Name("RendererCreated")
  private let context = CoreImage.CIContext()
  init() { NotificationCenter.default.post(name: Self.created, object: nil) }
  func createCGImage(_ image: CIImage, from frame: CGRect) -> CGImage? {
    precondition(!Thread.isMainThread)
    return context.createCGImage(image, from: frame)
  }
}

@main @MainActor struct Frames {
  static func main() async throws {
    let renderers = OSAllocatedUnfairLock(initialState: 0)
    let observer = NotificationCenter.default.addObserver(
      forName: CIContext.created, object: nil, queue: nil
    ) { _ in renderers.withLock { $0 += 1 } }
    defer { NotificationCenter.default.removeObserver(observer) }
    var events = [String]()
    var reports = [[String: Any]]()
    let sink = ExactNativeEvents(
      emit: { _, text in
        let event = try! JSONSerialization.jsonObject(with: Data(text.utf8)) as! [String: Any]
        if event["exact:event"] as? String == "settingschange" {
          reports.append((event["args"] as! [[String: Any]])[0])
          return
        }
        precondition(event["exact:event"] as? String == "unavailable")
        events.append((event["args"] as! [String])[0])
      }, onIntrinsicSize: { _ in })
    let module = PhotoProvider(context: ExactModuleContext())
    let finder = try PhotoProvider.views.values.first!.create(
      module: module, props: [:], events: sink)
    let picture = finder.view as! UIImageView
    let window = TestWindow(frame: CGRect(x: 0, y: 0, width: 300, height: 400))
    let scene = window.scene
    picture.frame = window.bounds
    AVCaptureDevice.allowed.withValue(false) { window.addSubview(picture) }
    defer { finder.destroy() }
    let call = CallContext(
      sessionId: 1, generation: 1, owner: 1, requestId: 1, origin: .app,
      userActivation: true, foreground: true)
    let host = ExactSDKHost()
    host.begin(call) { true }
    host.bind(module.context, call, grants: ["media.camera"])
    defer { host.close() }
    let vision = ExactVisionProvider().init(context: ExactModuleContext())
    let read = CallContext(
      sessionId: 1, generation: 1, owner: 1, requestId: 2, origin: .app,
      userActivation: false, foreground: true)
    host.begin(read) { true }
    host.bind(vision.context, read, grants: [])
    func preview(_ view: UIView = picture) -> AVCaptureVideoPreviewLayer? {
      view.layer.sublayers?.compactMap { $0 as? AVCaptureVideoPreviewLayer }.first
    }
    func until(_ condition: () -> Bool) async throws {
      let deadline = ContinuousClock.now + .seconds(10)
      while !condition() && ContinuousClock.now < deadline {
        try await Task.sleep(for: .milliseconds(50))
      }
    }
    var failures = [String]()
    func check(_ condition: Bool, _ message: String) {
      if !condition { failures.append(message) }
    }
    func shutterError() async throws -> String {
      do {
        _ = try await module.takePhoto(context: call, args: ExactMedia_TakePhotoArgs())
        return "captured"
      } catch ModuleCallError.permissionDenied {
        return "PermissionDenied"
      } catch ModuleCallError.custom("CameraUnavailable", _) {
        return "CameraUnavailable"
      }
    }
    func nextTurn() async {
      await withCheckedContinuation { done in DispatchQueue.main.async { done.resume() } }
    }
    try await until { !events.isEmpty }
    check(events == ["denied"], "permission event")
    check(try await shutterError() == "PermissionDenied", "permission error")
    events.removeAll()
    try finder.setProps(["active": "false"])
    check(try await shutterError() == "CameraUnavailable", "inactive camera")

    func report(_ facing: String, _ fps: Double) async throws {
      try await until { !reports.isEmpty }
      guard !reports.isEmpty else { fatalError("missing camera report") }
      let record = reports.removeFirst()
      let settings = record["settings"] as! [String: Any]
      check(settings["width"] as? Int == 1280 && settings["height"] as? Int == 720, "preview size")
      check(
        settings["frameRate"] as? Double == fps && settings["facingMode"] as? String == facing,
        "preview settings")
      let capabilities = record["capabilities"] as! [String: Any]
      check(
        capabilities["frameRate"] as? [String: Int] == [
          "min": 5, "max": facing == "user" ? 30 : 60,
        ], "limits")
      let formats = capabilities["formats"] as! [[String: Any]]
      check(formats.count == (facing == "user" ? 2 : 3), "duplicate modes")
      check(
        formats.contains {
          $0["width"] as? Int == 320
            && $0["frameRate"] as? [String: Int] == ["min": 5, "max": 15]
        }, "size and rate")
    }
    try finder.setProps([:])
    try await report("environment", 30)
    try finder.setProps(["frameRate": "24"])
    try await report("environment", 24)
    try finder.setProps(["frameRate": "60"])
    try await report("environment", 60)
    let original = preview()!.session
    try finder.setProps(["frameRate": "120"])
    try finder.setProps(["frameRate": "5"])
    try await report("environment", 15)
    try finder.setProps(["frameRate": "24"])
    try await report("environment", 24)
    check(preview()?.session === original, "rate reopened camera")
    check(
      original.camera.activeFormat === original.camera.formats[0],
      "changed format for a rate it has")
    let film = CallContext(
      sessionId: 1, generation: 1, owner: 1, requestId: 3, origin: .app,
      userActivation: true, foreground: true)
    host.begin(film) { true }
    host.bind(module.context, film, grants: ["media.camera", "media.microphone"])
    for (props, fps) in [(["frameRate": "60"], 60.0), ([:], 30)] {
      try await module.startVideoRecording(
        context: film, args: .init(width: 320, height: 240, frameRate: 10))
      try await until { !reports.isEmpty }
      let movie = reports.removeFirst()["settings"] as! [String: Any]
      check(movie["width"] as? Int == 320 && movie["frameRate"] as? Int == 10, "recording settings")
      try finder.setProps(props)
      let (queue, _) = try await module.movieSource()!
      let held = queue.sync { original.camera.activeVideoMinFrameDuration.seconds }
      check(abs(held - 0.1) < 0.001, "the preview changed a recording's rate")
      // No sound arrived, so there is no movie to return.
      _ = try? await module.stopVideoRecording(context: film, args: .init())
      try await report("environment", fps)
    }
    check(
      original.camera.activeFormat === original.camera.formats[0]
        && original.camera.activeVideoMaxFrameDuration.seconds == 1.0 / 15, "default format")
    try finder.setProps(["facingMode": "user", "frameRate": "60"])
    try await report("user", 30)
    try finder.setProps(["active": "false"])

    let cases: [(String, UIInterfaceOrientation, UIImage.Orientation)] = [
      ("environment", .landscapeRight, .up), ("user", .landscapeRight, .upMirrored),
      ("environment", .portrait, .right), ("user", .portrait, .leftMirrored),
    ]
    for (facing, orientation, expected) in cases {
      try finder.setProps(["facingMode": facing])
      let source = try await module.movieSource()
      if let (queue, session) = source {
        let ready = await withCheckedContinuation { reply in
          queue.async { reply.resume(returning: (try? session()) != nil) }
        }
        check(ready, "recorder arrived before preview permission")
      }
      try await until { preview()?.session.isRunning == true }
      guard let live = preview() else { fatalError("no preview") }
      check(try source?.1() === live.session, "recording must use the preview camera")
      picture.layoutIfNeeded()
      check(live.frame == picture.bounds && live.videoGravity == .resizeAspectFill, "preview crop")
      scene.effectiveGeometry = .init(.landscapeLeft)
      picture.setNeedsLayout()
      picture.layoutIfNeeded()
      check(live.connection?.videoOrientation == .landscapeLeft, "first orientation")
      scene.effectiveGeometry = .init(.landscapeRight)
      check(live.connection?.videoOrientation == .landscapeRight, "half turn")
      check(live.connection?.isVideoMirrored == (facing == "user"), "preview mirror")
      scene.effectiveGeometry = .init(orientation)
      if orientation == .landscapeRight && facing == "environment" {
        let cancelled = Task {
          try await module.takePhoto(context: call, args: ExactMedia_TakePhotoArgs())
        }
        cancelled.cancel()
        let result = try? await cancelled.value
        check(result == nil && renderers.withLock { $0 } == 0, "cancelled shutter rendered")
      }
      let id = try await module.takePhoto(context: call, args: ExactMedia_TakePhotoArgs())
      if facing == "user" {
        try finder.setProps(["active": "false"])
        try finder.setProps(["active": "false", "src": id])
      } else {
        try finder.setProps(["src": id])
        try finder.setProps(["src": id, "active": "false"])
      }
      await nextTurn()
      try await until { !live.session.isRunning }
      check(preview() == nil && !live.session.isRunning, "review kept camera")
      check((try? source?.1()) == nil, "a stale recording start can still use the camera")
      check(picture.contentMode == .scaleAspectFill && picture.clipsToBounds, "still crop")
      if expected == .up {
        let shot = try await vision.context.shot(id, for: read)
        check(shot != nil && shot === picture.image?.cgImage, "upright frame was redrawn")
      }
      if expected == .leftMirrored {
        let input = try JSONEncoder().encode(["image": id])
        let result = try await ExactVisionInvoke(vision, "detectBarcodes", read, input)
        let page = try JSONDecoder().decode(DetectedBarcodes.self, from: result)
        check(page.width == 480 && page.height == 640 && page.barcodes.count == 1, "turned page")
        if let code = page.barcodes.first {
          let box = code.boundingBox
          check(
            code.rawValue == "EXACT-42" && abs(box.x - 110) < 4 && abs(box.y - 320) < 4,
            "mirrored label at \(box)")
        }
      }
      check(picture.image?.imageOrientation == expected, "orientation or mirror")
      check(picture.image?.cgImage?.width == 640 && picture.image?.cgImage?.height == 480, "frame")
      if facing == "user" {
        try finder.setProps(["src": "expired"])
        check(events == ["expired"] && picture.image == nil, "stale picture")
        events.removeAll()
      }
      try finder.setProps(["active": "false"])
      check(picture.image == nil && preview() == nil, "discard")
      let expired = try await vision.context.shot(id, for: read)
      check(expired == nil, "the detector retained a discarded shot")
      try finder.setProps(["src": id])
      check(events == ["expired"], "reused token")
      events.removeAll()
    }
    check(renderers.withLock { $0 } == 1, "retakes must reuse the renderer")
    try finder.setProps([:])
    try await until { preview()?.session.isRunning == true }
    let unused = try await module.takePhoto(context: call, args: ExactMedia_TakePhotoArgs())
    try finder.setProps(["active": "false", "src": ""])
    await nextTurn()
    try finder.setProps(["src": unused])
    check(events == ["expired"] && picture.image == nil, "unreviewed picture survived stop")
    events.removeAll()
    try finder.setProps([:])
    try await until { preview()?.session.isRunning == true }
    let first = preview()!.session
    scene.activationState = .background
    NotificationCenter.default.post(name: UIScene.didEnterBackgroundNotification, object: nil)
    try await until { !first.isRunning }
    check(preview() == nil && !first.isRunning, "camera in background")
    scene.activationState = .foregroundActive
    NotificationCenter.default.post(name: UIScene.didActivateNotification, object: nil)
    try await until { preview()?.session.isRunning == true }
    let second = preview()!.session
    NotificationCenter.default.post(name: .AVCaptureSessionRuntimeError, object: first)
    await Task {}.value
    check(events.isEmpty && second.isRunning, "late error")
    NotificationCenter.default.post(name: .AVCaptureSessionRuntimeError, object: second)
    try await until { !second.isRunning }
    check(events == ["failed"] && preview() == nil && !second.isRunning, "runtime error")
    check(try await shutterError() == "CameraUnavailable", "failed camera")
    events.removeAll()
    try finder.setProps([:])
    try await until { preview()?.session.isRunning == true }
    check(preview()?.session.isRunning == true, "same lens retry")

    let other = try PhotoProvider.views.values.first!.create(
      module: module, props: [:], events: sink)
    defer { other.destroy() }
    window.addSubview(other.view)
    check(events == ["busy"] && preview(other.view) == nil, "second preview")
    events.removeAll()
    try finder.setProps(["active": "false"])
    try await until { preview(other.view)?.session.isRunning == true }
    check(preview(other.view)?.session.isRunning == true && events.isEmpty, "busy recovery")
    if let live = preview(other.view)?.session {
      try finder.setProps([:])
      check(events == ["busy"], "retry while occupied")
      events.removeAll()
      NotificationCenter.default.post(name: .AVCaptureSessionRuntimeError, object: live)
      try await until { preview()?.session.isRunning == true }
      check(
        events == ["failed"] && !live.isRunning && preview()?.session.isRunning == true,
        "handoff on failure")
    }
    let left = try await module.takePhoto(context: call, args: .init())
    try finder.setProps(["src": left])
    try other.setProps([:])
    try await until { preview(other.view)?.session.isRunning == true }
    let right = try await module.takePhoto(context: call, args: .init())
    try other.setProps(["src": right])
    check(try await vision.context.shot(left, for: read) != nil, "lost first shot")
    check(try await vision.context.shot(right, for: read) != nil, "lost second shot")
    try finder.setProps(["active": "false"])
    check(try await vision.context.shot(left, for: read) == nil, "retained first shot")
    check(try await vision.context.shot(right, for: read) != nil, "discarded both shots")

    AVCaptureVideoDataOutput.frameSize.withLock { $0 = (5003, 3001) }
    try finder.setProps([:])
    try other.setProps(["active": "false"])
    try await until { preview()?.session.isRunning == true }
    let large = try await module.takePhoto(context: call, args: .init())
    try finder.setProps(["src": large])
    let reduced = try await vision.context.shot(large, for: read)
    check(
      reduced?.height == 4096 && reduced?.width == 2457,
      "large shot: \(String(describing: reduced))")
    print(failures.isEmpty ? "passed" : failures.joined(separator: ", "))
  }
}
