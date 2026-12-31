@preconcurrency import AVFoundation
@_spi(Camera) import ExactAppModules
import UIKit

import struct ExactModules.CallContext
import enum ExactModules.ModuleCallError

private let unavailable = ModuleCallError.custom(
  code: "CameraUnavailable", message: "Wait for a live picture in one Viewfinder.")

final class PhotoProvider: PhotoBase {
  fileprivate weak var active: Finder?
  fileprivate var waiting = [Finder]()
  // A handoff must finish stopping one camera before starting the next.
  fileprivate lazy var frames = FrameQueue()

  override class var views: [String: ExactNativeFactory] {
    [Finder.tag: Finder.factory { owner, events in Finder(owner, events) }]
  }

  func movieSource() async throws -> (DispatchQueue, @Sendable () throws -> AVCaptureSession)? {
    // The view posts its start on the camera queue when its permission reply arrives.
    while let permission = active?.permission {
      await permission.value
      try Task.checkCancellation()
    }
    guard let active else { return nil }
    guard let lens = active.run else { throw unavailable }
    return (
      frames.queue,
      {
        guard lens.session.isRunning, !lens.session.isInterrupted else { throw unavailable }
        return lens.session
      }
    )
  }

  func takePhoto(context call: CallContext, args: ExactMedia_TakePhotoArgs) async throws -> String {
    guard !Task.isCancelled, call.foreground, let active else { throw unavailable }
    let id = try await active.capture()
    #if EXACT_CAMERA_SHOTS
      try context.registerShot(active, for: call)
    #endif
    return id
  }
}

private final class Picture: UIImageView {
  private var geometry: NSKeyValueObservation?
  var moved: (() -> Void)?
  var preview: AVCaptureVideoPreviewLayer? {
    didSet {
      oldValue?.removeFromSuperlayer()
      if let preview {
        preview.videoGravity = .resizeAspectFill
        layer.addSublayer(preview)
        setNeedsLayout()
      }
    }
  }

  override func didMoveToWindow() {
    super.didMoveToWindow()
    // A half turn changes the interface orientation without laying out the view.
    geometry = window?.windowScene?.observe(\.effectiveGeometry) { [weak self] _, _ in
      MainActor.assumeIsolated { self?.orient() }
    }
    moved?()
  }

  override func layoutSubviews() {
    super.layoutSubviews()
    preview?.frame = bounds
    orient()
  }

  private func orient() {
    guard let connection = preview?.connection else { return }
    switch window?.windowScene?.effectiveGeometry.interfaceOrientation {
    case .landscapeLeft: connection.videoOrientation = .landscapeLeft
    case .landscapeRight: connection.videoOrientation = .landscapeRight
    case .portraitUpsideDown: connection.videoOrientation = .portraitUpsideDown
    default: connection.videoOrientation = .portrait
    }
  }
}

private final class Finder: ExactMedia_Viewfinder {
  private weak var owner: PhotoProvider?
  private let picture = Picture()
  fileprivate var run: Lens?
  fileprivate var permission: Task<Void, Never>?
  private var active = false
  private var front = false
  #if EXACT_PREVIEW_RATE
    private var rate: Double?
  #endif
  private var photo: (id: String, image: UIImage)?
  private var denied = false
  private var taking = false
  override var view: ExactNativeView { picture }

  init(_ owner: PhotoProvider, _ events: ExactNativeEvents) {
    self.owner = owner
    super.init(events: events)
    picture.contentMode = .scaleAspectFill
    picture.clipsToBounds = true
    picture.moved = { [weak self] in self?.sync() }
    for name in [UIScene.didEnterBackgroundNotification, UIScene.didActivateNotification] {
      NotificationCenter.default.addObserver(
        self, selector: #selector(sync), name: name, object: nil)
    }
  }

  override func update(_ props: Props) throws {
    active = props.active ?? true
    front = props.facingMode == .user
    #if EXACT_PREVIEW_RATE
      if rate != props.frameRate {
        rate = props.frameRate
        if active, run?.front == front, picture.preview != nil { run?.request(rate) }
      }
    #endif
    if let src = props.src, !src.isEmpty {
      guard let photo, photo.id == src else {
        picture.image = nil
        self.photo = nil
        active = false
        sync()
        return try emitUnavailable("expired")
      }
      picture.image = photo.image
    } else if picture.image != nil {
      picture.image = nil
      photo = nil
    }
    sync()
  }

  override func destroy() {
    NotificationCenter.default.removeObserver(self)
    active = false
    sync()
    photo = nil
    picture.image = nil
  }

  @objc private func sync() {
    let state = picture.window?.windowScene?.activationState
    let visible = state == .foregroundActive || state == .foregroundInactive
    let wanted = active && visible && picture.image == nil
    if wanted, run?.front == front { return }
    stop()
    guard wanted, let owner else { return release() }
    if let current = owner.active, current !== self {
      if !owner.waiting.contains(where: { $0 === self }) {
        owner.waiting.append(self)
        try? emitUnavailable("busy")
      }
      return
    }
    owner.active = self
    let lens = Lens(front: front, frames: owner.frames)
    run = lens
    permission = Task { [weak self, lens] in
      let allowed = await AVCaptureDevice.requestAccess(for: .video)
      guard let self, run === lens else { return }
      permission = nil
      denied = !allowed
      guard allowed else {
        try? emitUnavailable("denied")
        return
      }
      picture.preview = lens.preview
      #if EXACT_PREVIEW_RATE
        lens.request(rate)
      #endif
      #if EXACT_PREVIEW_REPORT
        lens.changed = { [weak self, weak lens] report in
          guard let self, let lens, run === lens else { return }
          try? emitSettingschange(report)
        }
      #endif
      lens.start { [weak self, weak lens] reason in
        guard let self, let lens, run === lens, picture.preview != nil else { return }
        if let reason {
          stop()
          release()
          try? emitUnavailable(reason)
          return
        }
        picture.setNeedsLayout()
      }
    }
  }

  private func stop() {
    permission = nil
    picture.preview = nil
    run?.stop()
    run = nil
  }

  private func release() {
    guard let owner else { return }
    owner.waiting.removeAll { $0 === self }
    guard owner.active === self else { return }
    owner.active = nil
    // The same turn may still bind the shutter result for review.
    if picture.image == nil, let id = photo?.id {
      DispatchQueue.main.async { [weak self] in
        guard let self, run == nil, picture.image == nil, photo?.id == id else { return }
        photo = nil
      }
    }
    while owner.active == nil, !owner.waiting.isEmpty {
      owner.waiting.removeFirst().sync()
    }
  }

  func capture() async throws -> String {
    if denied { throw ModuleCallError.permissionDenied(detail: "Allow camera access in Settings.") }
    guard !taking, let run, let preview = picture.preview?.connection else { throw unavailable }
    taking = true
    defer { taking = false }
    let orientation = preview.videoOrientation
    let mirrored = preview.isVideoMirrored
    guard let image = await run.still(), self.run === run,
      picture.preview?.connection === preview, preview.videoOrientation == orientation,
      !Task.isCancelled
    else { throw unavailable }
    // Video data output delivers landscape-right pixels. Match the preview, including its mirror.
    let turn: UIImage.Orientation
    switch orientation {
    case .portrait: turn = mirrored ? .leftMirrored : .right
    case .portraitUpsideDown: turn = mirrored ? .rightMirrored : .left
    case .landscapeLeft: turn = mirrored ? .downMirrored : .down
    default: turn = mirrored ? .upMirrored : .up
    }
    let id = UUID().uuidString
    photo = (id, UIImage(cgImage: image, scale: 1, orientation: turn))
    return id
  }
}

#if EXACT_CAMERA_SHOTS
  extension Finder: ExactShotSource {
    func shot(_ id: String) async throws -> CGImage? {
      guard let photo, photo.id == id, let frames = owner?.frames,
        let image = photo.image.cgImage
      else { return nil }
      if photo.image.imageOrientation == .up && max(image.width, image.height) <= 4096 {
        return image
      }
      let turn: CGImagePropertyOrientation =
        switch photo.image.imageOrientation {
        case .leftMirrored: .leftMirrored
        case .right: .right
        case .rightMirrored: .rightMirrored
        case .left: .left
        case .downMirrored: .downMirrored
        case .down: .down
        case .upMirrored: .upMirrored
        default: .up
        }
      return try await withCheckedThrowingContinuation { reply in
        frames.queue.async {
          let source = CIImage(cgImage: image).oriented(turn)
          let scale = min(1, 4096 / max(source.extent.width, source.extent.height))
          let output = source.transformed(by: .init(scaleX: scale, y: scale))
          guard let result = frames.context.createCGImage(output, from: output.extent)
          else { return reply.resume(throwing: CocoaError(.fileReadCorruptFile)) }
          reply.resume(returning: result)
        }
      }
    }
  }
#endif

/// The camera queue creates the renderer on the first shot and reuses it across retakes.
private final class FrameQueue: @unchecked Sendable {
  let queue = DispatchQueue(label: "exact.viewfinder")
  lazy var context = CIContext()
}

/// Each run owns its output and last frame on the camera queue. A switch retires both together.
private final class Lens: NSObject, AVCaptureVideoDataOutputSampleBufferDelegate,
  @unchecked Sendable
{
  let front: Bool
  let session = AVCaptureSession()
  // Releasing the layer reconfigures the session. Keep it until the camera queue has stopped.
  @MainActor private(set) lazy var preview: AVCaptureVideoPreviewLayer? =
    AVCaptureVideoPreviewLayer(session: session)
  private let frames: FrameQueue
  private var queue: DispatchQueue { frames.queue }
  private var failure: NSObjectProtocol?
  private var latest: CVPixelBuffer?
  #if EXACT_PREVIEW_RATE || EXACT_PREVIEW_REPORT
    private var device: AVCaptureDevice?
  #endif
  #if EXACT_PREVIEW_RATE
    private var recording = false
    private var requested: Double?
    private var defaults: (AVCaptureDevice.Format, CMTime, CMTime)?
  #endif
  #if EXACT_PREVIEW_REPORT
    @MainActor var changed: ((CameraReport) -> Void)?
    private var lastSettings: CameraSettings?
    private var modes: CameraCapabilities?
    private var observations = [NSKeyValueObservation]()
  #endif

  init(front: Bool, frames: FrameQueue) {
    self.front = front
    self.frames = frames
  }

  func start(_ report: @escaping @MainActor @Sendable (String?) -> Void) {
    queue.async { [self] in
      guard
        let device = AVCaptureDevice.default(
          .builtInWideAngleCamera, for: .video, position: front ? .front : .back)
      else { return DispatchQueue.main.async { report("missing") } }
      let output = AVCaptureVideoDataOutput()
      guard let input = try? AVCaptureDeviceInput(device: device),
        session.canAddInput(input), session.canAddOutput(output)
      else { return DispatchQueue.main.async { report("failed") } }
      session.addInput(input)
      session.addOutput(output)
      guard let connection = output.connection(with: .video) else {
        return DispatchQueue.main.async { report("failed") }
      }
      connection.videoOrientation = .landscapeRight
      if connection.isVideoMirroringSupported {
        connection.automaticallyAdjustsVideoMirroring = false
        connection.isVideoMirrored = false
      }
      output.alwaysDiscardsLateVideoFrames = true
      output.setSampleBufferDelegate(self, queue: queue)
      failure = NotificationCenter.default.addObserver(
        forName: .AVCaptureSessionRuntimeError, object: session, queue: nil
      ) { _ in
        DispatchQueue.main.async { report("failed") }
      }
      session.startRunning()
      let ready = session.isRunning
      #if EXACT_PREVIEW_RATE || EXACT_PREVIEW_REPORT
        guard ready else { return DispatchQueue.main.async { report("failed") } }
        self.device = device
      #endif
      #if EXACT_PREVIEW_RATE
        defaults = (
          device.activeFormat, device.activeVideoMinFrameDuration,
          device.activeVideoMaxFrameDuration
        )
        applyRate()
      #endif
      #if EXACT_PREVIEW_REPORT
        observations = [
          device.observe(\.activeFormat) { [weak self] _, _ in self?.refresh() },
          device.observe(\.activeVideoMinFrameDuration) { [weak self] _, _ in self?.refresh() },
        ]
        publish()
      #endif
      DispatchQueue.main.async { report(ready ? nil : "failed") }
    }
  }

  func captureOutput(
    _ output: AVCaptureOutput, didOutput sample: CMSampleBuffer,
    from connection: AVCaptureConnection
  ) {
    latest = sample.imageBuffer
  }

  func still() async -> CGImage? {
    await withCheckedContinuation { reply in
      queue.async { [self] in
        guard session.isRunning, !session.isInterrupted, let latest else {
          return reply.resume(returning: nil)
        }
        let image = CIImage(cvPixelBuffer: latest)
        reply.resume(returning: frames.context.createCGImage(image, from: image.extent))
      }
    }
  }

  func stop() {
    queue.async { [self] in
      #if EXACT_PREVIEW_REPORT
        observations.removeAll()
      #endif
      #if EXACT_PREVIEW_RATE || EXACT_PREVIEW_REPORT
        device = nil
      #endif
      if let failure {
        NotificationCenter.default.removeObserver(failure)
        self.failure = nil
      }
      if session.isRunning || session.isInterrupted { session.stopRunning() }
      latest = nil
      DispatchQueue.main.async { self.preview = nil }
    }
  }
}

#if EXACT_PREVIEW_RATE
  protocol PreviewRecording: AnyObject {
    func recordingChanged(_ recording: Bool)
  }

  extension Lens: PreviewRecording {
    func recordingChanged(_ recording: Bool) {
      self.recording = recording
      if !recording { applyRate() }
    }
  }
#endif

#if EXACT_PREVIEW_RATE || EXACT_PREVIEW_REPORT
  private func usable(_ format: AVCaptureDevice.Format) -> Bool {
    format.mediaType == .video
      && !format.unsupportedCaptureOutputClasses.contains {
        $0 == AVCaptureVideoDataOutput.self
      }
  }
#endif

#if EXACT_PREVIEW_RATE
  extension Lens {
    func request(_ rate: Double?) {
      queue.async { [self] in
        guard requested != rate else { return }
        requested = rate
        guard !recording else { return }
        applyRate()
        #if EXACT_PREVIEW_REPORT
          publish()
        #endif
      }
    }

    private func applyRate() {
      guard let device, let (original, minimum, maximum) = defaults else { return }
      var chosen = original
      var shortest = minimum
      var longest = maximum
      if let rate = requested, rate.isFinite, rate > 0 {
        let size = original.formatDescription.dimensions
        var best = Double.infinity
        for format in device.formats where usable(format) {
          let pixels = format.formatDescription.dimensions
          guard pixels.width == size.width, pixels.height == size.height else { continue }
          for range in format.videoSupportedFrameRateRanges {
            let fps = min(max(rate, range.minFrameRate), range.maxFrameRate)
            let distance = abs(fps - rate) / max(fps, rate)
            guard distance < best || (distance == best && format === original) else { continue }
            best = distance
            chosen = format
            let duration = CMTime(seconds: 1 / fps, preferredTimescale: 600_000_000)
            shortest = min(range.maxFrameDuration, max(range.minFrameDuration, duration))
            longest = shortest
          }
        }
      }
      guard
        device.activeFormat !== chosen || device.activeVideoMinFrameDuration != shortest
          || device.activeVideoMaxFrameDuration != longest
      else { return }
      session.beginConfiguration()
      defer { session.commitConfiguration() }
      // Under any other preset the session resets the rate when only the rate changes.
      session.sessionPreset = .inputPriority
      // If the device refuses the lock, keep reporting its actual settings.
      guard (try? device.lockForConfiguration()) != nil else { return }
      defer { device.unlockForConfiguration() }
      device.activeFormat = chosen
      device.activeVideoMinFrameDuration = shortest
      device.activeVideoMaxFrameDuration = longest
    }
  }
#endif

#if EXACT_PREVIEW_REPORT
  extension Lens {
    private func refresh() {
      queue.async { [weak self] in self?.publish() }
    }

    private func publish() {
      guard let device, session.isRunning else { return }
      let size = device.activeFormat.formatDescription.dimensions
      let seconds = device.activeVideoMinFrameDuration.seconds
      let settings = CameraSettings(
        width: Int64(size.width), height: Int64(size.height),
        frameRate: seconds.isFinite && seconds > 0 ? 1 / seconds : nil,
        facingMode: device.position == .front ? "user" : "environment")
      guard settings != lastSettings else { return }
      lastSettings = settings
      let capabilities = modes ?? readCapabilities(device)
      modes = capabilities
      let report = CameraReport(settings: settings, capabilities: capabilities)
      DispatchQueue.main.async { [weak self] in self?.changed?(report) }
    }

    private func readCapabilities(_ device: AVCaptureDevice) -> CameraCapabilities {
      var formats = [CameraFormat]()
      for format in device.formats where usable(format) {
        let size = format.formatDescription.dimensions
        for range in format.videoSupportedFrameRateRanges {
          let mode = CameraFormat(
            width: Int64(size.width), height: Int64(size.height),
            frameRate: FrameRateRange(min: range.minFrameRate, max: range.maxFrameRate))
          if !formats.contains(mode) { formats.append(mode) }
        }
      }
      let limits: FrameRateRange?
      if let low = formats.map(\.frameRate.min).min(), let high = formats.map(\.frameRate.max).max()
      {
        limits = FrameRateRange(min: low, max: high)
      } else {
        limits = nil
      }
      return CameraCapabilities(frameRate: limits, formats: formats)
    }
  }
#endif
