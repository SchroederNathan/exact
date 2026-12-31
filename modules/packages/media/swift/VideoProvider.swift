@preconcurrency import AVFoundation
@_spi(Recorder) import ExactAppModules
import ExactModules
import os

#if os(iOS)
  import UIKit
#endif

private let notRecording = ModuleCallError.custom(
  code: "NotRecording", message: "Start a video recording first.")

@MainActor protocol MoviePreview {
  func movieSource() async throws -> (DispatchQueue, @Sendable () throws -> AVCaptureSession)?
}

class ExactMediaModule: MovieBase, ExactMediaVideoSlice {
  nonisolated let packageId = "@exact/media"
  nonisolated let sliceName = "video"

  func destroy(sessionId: UInt64) async {
    if self.sessionId == sessionId { destroy() }
  }

  private let queue = DispatchQueue(label: "media.movie")
  private var movie: MovieCapture?
  private var finishing = false
  private var opening: Task<Void, Error>?

  override var busy: Bool {
    opening != nil || finishing || movie?.discarded == false || super.busy
  }

  func startVideoRecording(
    context call: CallContext, args: ExactMedia_StartVideoRecordingArgs
  ) async throws {
    guard !busy else {
      throw ModuleCallError.busy(resource: "microphone")
    }
    sessionId = call.sessionId
    let start = Task { [self] in
      guard try await context.request(.camera, for: call) else {
        throw ModuleCallError.permissionDenied(detail: "Allow camera access to record.")
      }
      guard try await context.request(.microphone, for: call) else {
        throw ModuleCallError.permissionDenied(detail: "Allow microphone access to record.")
      }
      try context.register(session, for: call)
      var fallbackRotation: CGFloat = 0
      #if os(iOS)
        if #unavailable(iOS 17) {
          fallbackRotation = try await context.present(call) { owner, reply in
            switch owner.viewIfLoaded?.window?.windowScene?.interfaceOrientation {
            case .landscapeLeft: reply.send(180)
            case .landscapeRight: reply.send(0)
            case .portraitUpsideDown: reply.send(270)
            default: reply.send(90)
            }
            return {}
          }
        }
      #endif
      // The view can switch cameras or disappear while a permission sheet is up.
      let source = try await (self as? MoviePreview)?.movieSource()
      try Task.checkCancellation()
      let take = MovieCapture(queue: source?.0 ?? queue, options: args, preview: source?.1)
      movie = take
      try await withTaskCancellationHandler {
        try await take.start(fallbackRotation: fallbackRotation)
      } onCancel: {
        take.cancel()
      }
      try Task.checkCancellation()
    }
    opening = start
    defer { opening = nil }
    do {
      try await withTaskCancellationHandler {
        try await start.value
      } onCancel: {
        start.cancel()
      }
      try Task.checkCancellation()
    } catch {
      self.movie?.cancel()
      movie = nil
      throw error
    }
  }

  private func current() throws -> MovieCapture {
    guard let movie, !movie.discarded, opening == nil, !finishing else {
      throw notRecording
    }
    return movie
  }

  func setVideoRecordingMuted(
    context: CallContext, args: ExactMedia_SetVideoRecordingMutedArgs
  ) async throws {
    if args.muted { opening?.cancel() }
    try await current().mute(args.muted)
  }

  func stopVideoRecording(
    context: CallContext, args: ExactMedia_StopVideoRecordingArgs
  ) async throws -> RecordingOutput {
    opening?.cancel()
    let take = try current()
    finishing = true
    defer {
      finishing = false
      movie = nil
    }
    return try await take.finish(session)
  }

  override func destroy() {
    opening?.cancel()
    movie?.cancel()
    movie = nil
    super.destroy()
  }
}

// Separate delegates isolate late samples. The provider queue orders teardown before restart.
private final class MovieCapture: NSObject, @unchecked Sendable,
  AVCaptureAudioDataOutputSampleBufferDelegate, AVCaptureVideoDataOutputSampleBufferDelegate
{
  private let queue: DispatchQueue
  private let url = FileManager.default.temporaryDirectory.appendingPathComponent("\(UUID()).mp4")
  private let cancelled = OSAllocatedUnfairLock(initialState: false)
  var discarded: Bool { cancelled.withLock { $0 } }

  private let options: ExactMedia_StartVideoRecordingArgs
  private let preview: (@Sendable () throws -> AVCaptureSession)?
  private var restore: (() -> Void)?
  private var still: AVCaptureVideoDataOutputSampleBufferDelegate?
  private var firstPicture: CMSampleBuffer?
  private var deadline: CMTime?
  private var limit: Int64 {
    min(
      options.maxDuration ?? ExactMediaSession.maxRecordingDurationMs,
      ExactMediaSession.maxRecordingDurationMs)
  }
  private var capture: AVCaptureSession?
  private var transform = CGAffineTransform.identity
  private var pendingSound = MovieSound()
  private var movie: MovieWriter?
  private var observers: [NSObjectProtocol] = []
  private let failed = ModuleCallError.declaredRefusal(
    reason: "Start again with a camera and a microphone in the foreground.")

  private var now: CMTime { capture?.synchronizationClock?.time ?? .invalid }

  init(
    queue: DispatchQueue, options: ExactMedia_StartVideoRecordingArgs = .init(),
    preview: (@Sendable () throws -> AVCaptureSession)? = nil
  ) {
    self.options = options
    self.preview = preview
    self.queue = queue
  }

  private func perform(_ work: @escaping @Sendable () throws -> Void) async throws {
    try await withCheckedThrowingContinuation { done in
      queue.async { [self] in
        do {
          try work()
          done.resume()
        } catch {
          if capture != nil { discard() }
          done.resume(throwing: error)
        }
      }
    }
  }

  private func endOn(_ name: Notification.Name, from source: AnyObject) {
    observers.append(
      NotificationCenter.default.addObserver(forName: name, object: source, queue: nil) {
        [weak self] _ in
        self?.queue.async { [weak self] in self?.end() }
      })
  }

  func start(fallbackRotation: CGFloat) async throws {
    try await perform { [self] in
      guard !discarded else { throw CancellationError() }
      let session = try preview?() ?? AVCaptureSession()
      capture = session
      try ExactMediaAudioSessions.process.acquire(holder: ObjectIdentifier(self))
      for name in [
        AVCaptureSession.wasInterruptedNotification, AVCaptureSession.runtimeErrorNotification,
        AVCaptureSession.didStopRunningNotification,
      ] {
        endOn(name, from: session)
      }
      guard !discarded else { throw CancellationError() }
      try configure(session, fallbackRotation: fallbackRotation)
      try pendingSound.setMuted(false, at: now)
      // A camera that never delivers its first picture must still release the microphone.
      queue.asyncAfter(deadline: .now() + .milliseconds(max(1000, Int(limit)))) { [weak self] in
        if self?.deadline == nil { self?.end() }
      }
    }
  }

  private func camera(at position: AVCaptureDevice.Position) -> AVCaptureDevice? {
    #if os(macOS)
      let cameras = AVCaptureDevice.DiscoverySession(
        deviceTypes: [.builtInWideAngleCamera, .external, .continuityCamera],
        mediaType: .video, position: position)
      return cameras.devices.first
    #else
      return AVCaptureDevice.default(.builtInWideAngleCamera, for: .video, position: position)
    #endif
  }

  private func configure(_ session: AVCaptureSession, fallbackRotation: CGFloat) throws {
    session.beginConfiguration()
    let prior = session.sessionPreset
    #if os(iOS)
      let automatic = session.automaticallyConfiguresApplicationAudioSession
    #endif
    let live = session.inputs.first as? AVCaptureDeviceInput
    let screen = session.outputs.first as? AVCaptureVideoDataOutput
    let delegate = screen?.sampleBufferDelegate
    let audio = AVCaptureAudioDataOutput()
    #if os(macOS)
      // Device-native audio can be planar. Mute operates on whole interleaved PCM frames.
      audio.audioSettings = [
        AVFormatIDKey: kAudioFormatLinearPCM, AVSampleRateKey: 48000, AVNumberOfChannelsKey: 1,
        AVLinearPCMBitDepthKey: 16, AVLinearPCMIsFloatKey: false,
        AVLinearPCMIsBigEndianKey: false, AVLinearPCMIsNonInterleaved: false,
      ]
    #endif
    var microphone: AVCaptureDeviceInput?
    if preview != nil {
      still = delegate
      #if EXACT_PREVIEW_RATE
        (delegate as? PreviewRecording)?.recordingChanged(true)
      #endif
      restore = { [queue] in
        session.beginConfiguration()
        if let microphone { session.removeInput(microphone) }
        if session.outputs.contains(audio) { session.removeOutput(audio) }
        screen?.setSampleBufferDelegate(delegate, queue: queue)
        #if os(iOS)
          session.automaticallyConfiguresApplicationAudioSession = automatic
        #endif
        if session.canSetSessionPreset(prior) { session.sessionPreset = prior }
        session.commitConfiguration()
        #if EXACT_PREVIEW_RATE
          (delegate as? PreviewRecording)?.recordingChanged(false)
        #endif
      }
    }
    #if os(macOS)
      // The session can reselect the format at startup unless the camera stays locked.
      var locked: AVCaptureDevice?
      defer { locked?.unlockForConfiguration() }
    #endif
    let ready: () -> Bool
    do {
      #if os(iOS)
        session.automaticallyConfiguresApplicationAudioSession = false
      #endif
      let position: AVCaptureDevice.Position = options.facingMode == .environment ? .back : .front
      guard
        let camera = live?.device ?? camera(at: position)
          ?? AVCaptureDevice.default(for: .video),
        let mic = AVCaptureDevice.default(for: .audio)
      else { throw failed }
      for device in [camera, mic] {
        endOn(AVCaptureDevice.wasDisconnectedNotification, from: device)
      }
      for device in live == nil ? [camera, mic] : [mic] {
        let input = try AVCaptureDeviceInput(device: device)
        guard session.canAddInput(input) else { throw failed }
        session.addInput(input)
        if device === mic { microphone = input }
      }
      let video = screen ?? AVCaptureVideoDataOutput()
      for output in screen == nil ? [video, audio] as [AVCaptureOutput] : [audio] {
        guard session.canAddOutput(output) else { throw failed }
        session.addOutput(output)
      }
      #if os(iOS)
        session.sessionPreset = .inputPriority
      #endif
      let (format, duration) = try select(camera)
      do {
        try camera.lockForConfiguration()
        #if os(macOS)
          locked = camera
        #else
          defer { camera.unlockForConfiguration() }
        #endif
        camera.activeFormat = format
        camera.activeVideoMinFrameDuration = duration
        camera.activeVideoMaxFrameDuration = duration
      }
      func matches(_ actual: CMTime) -> Bool {
        abs(duration.seconds / actual.seconds - 1) <= 0.01
      }
      ready = {
        camera.isConnected && mic.isConnected && !video.availableVideoPixelFormatTypes.isEmpty
          && camera.activeFormat === format
          && matches(camera.activeVideoMinFrameDuration)
          && matches(camera.activeVideoMaxFrameDuration)
      }
      video.setSampleBufferDelegate(self, queue: queue)
      audio.setSampleBufferDelegate(self, queue: queue)
      guard let connection = video.connection(with: .video) else { throw failed }
      let degrees: CGFloat
      if #available(iOS 17, macOS 14, *) {
        let rotation = AVCaptureDevice.RotationCoordinator(device: camera, previewLayer: nil)
        // The viewfinder may already turn the sensor buffers to landscape.
        degrees = rotation.videoRotationAngleForHorizonLevelCapture - connection.videoRotationAngle
      } else {
        connection.videoOrientation = .landscapeRight
        degrees = fallbackRotation
      }
      transform = CGAffineTransform(rotationAngle: degrees * .pi / 180)
      session.commitConfiguration()
    } catch {
      session.commitConfiguration()
      throw error
    }
    guard !discarded else { throw CancellationError() }
    if preview == nil { session.startRunning() }
    guard session.isRunning, ready(), !discarded else { throw failed }
  }

  private func select(_ camera: AVCaptureDevice) throws -> (AVCaptureDevice.Format, CMTime) {
    var best: ((Int, Double), AVCaptureDevice.Format, CMTime)?
    for format in camera.formats {
      guard format.mediaType == .video else { continue }
      let size = format.formatDescription.dimensions
      guard size.width > 0, size.height > 0, size.width <= 4096, size.height <= 2160 else {
        continue
      }
      #if os(iOS)
        if format.unsupportedCaptureOutputClasses.contains(where: {
          $0 == AVCaptureVideoDataOutput.self
        }) {
          continue
        }
      #endif
      for range in format.videoSupportedFrameRateRanges {
        let mode = MovieMode(
          options, width: size.width, height: size.height,
          minimum: range.minFrameRate, maximum: range.maxFrameRate)
        // Fall back to the nearest rate only when no format supports the request.
        let rank = (mode.rate == (options.frameRate ?? 30) ? 0 : 1, mode.distance)
        if let best, best.0 <= rank { continue }
        let duration = CMTime(seconds: 1 / mode.rate, preferredTimescale: 600_000_000)
        best = (rank, format, max(range.minFrameDuration, min(range.maxFrameDuration, duration)))
      }
    }
    guard let (_, format, duration) = best else { throw failed }
    return (format, duration)
  }

  func captureOutput(
    _ output: AVCaptureOutput, didOutput sample: CMSampleBuffer,
    from connection: AVCaptureConnection
  ) {
    do {
      let video = output is AVCaptureVideoDataOutput
      if video { still?.captureOutput?(output, didOutput: sample, from: connection) }
      try accept(sample, video: video)
    } catch {
      discard()
    }
  }

  private func accept(_ sample: CMSampleBuffer, video: Bool) throws {
    guard capture != nil else { return }
    // Hold one picture until sound reaches it. A short limit can expire between
    // the first picture and the first microphone packet.
    let time = sample.presentationTimeStamp
    if movie?.firstFrame == nil {
      if video {
        firstPicture = sample
        return
      }
      guard let picture = firstPicture, time >= picture.presentationTimeStamp else { return }
      firstPicture = nil
      // A data output can deliver a different size from the sensor format.
      if movie == nil {
        guard let image = picture.imageBuffer else { throw failed }
        let writer = try MovieWriter(
          url: url, width: Int32(CVPixelBufferGetWidth(image)),
          height: Int32(CVPixelBufferGetHeight(image)))
        writer.video.transform = transform
        writer.sound = pendingSound
        pendingSound = MovieSound()
        movie = writer
      }
      try movie?.append(picture, video: true, at: now, start: time)
    }
    guard let movie else { throw failed }
    if let end = deadline, time >= end {
      return self.end(at: end)
    }
    try movie.append(sample, video: video, at: now)
    if deadline == nil, let start = movie.firstFrame {
      let end = start + CMTime(value: limit, timescale: 1000)
      deadline = end
      queue.asyncAfter(deadline: .now() + .milliseconds(Int(limit))) { [weak self] in
        self?.end(at: end)
      }
    }
  }

  private func end(at time: CMTime? = nil) {
    guard capture != nil else { return }
    guard let movie, movie.firstFrame != nil else { return discard() }
    close()
    movie.seal(at: time)
  }

  func mute(_ muted: Bool) async throws {
    try await perform { [self] in
      guard capture != nil, !discarded else { throw notRecording }
      if let movie {
        try movie.sound.setMuted(muted, at: now)
      } else {
        try pendingSound.setMuted(muted, at: now)
      }
    }
  }

  private func close() {
    for observer in observers { NotificationCenter.default.removeObserver(observer) }
    observers.removeAll()
    guard let capture else { return }
    if preview == nil { capture.stopRunning() }
    restore?()
    restore = nil
    still = nil
    firstPicture = nil
    self.capture = nil
    ExactMediaAudioSessions.process.release(holder: ObjectIdentifier(self))
  }

  func cancel() {
    cancelled.withLock { cancelled in
      guard !cancelled else { return }
      queue.async { [self] in discard() }
      cancelled = true
    }
  }

  private func discard() {
    cancelled.withLock { $0 = true }
    guard capture != nil || movie != nil else { return }
    close()
    if movie?.writer.status == .writing { movie?.writer.cancelWriting() }
    movie = nil
    try? FileManager.default.removeItem(at: url)
  }

  func finish(_ session: ExactMediaSession) async throws -> RecordingOutput {
    let encoder: MovieWriter = try await withCheckedThrowingContinuation { done in
      queue.async { [self] in
        guard !discarded else { return done.resume(throwing: notRecording) }
        close()
        guard let movie else { return done.resume(throwing: failed) }
        self.movie = nil
        done.resume(returning: movie)
      }
    }
    return try await encoder.finish(in: session)
  }
}
