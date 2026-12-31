import AVFoundation

@MainActor final class NSSavePanel {
  var nameFieldStringValue = ""
  var allowedContentTypes: [UTType] = []
  var url: URL?
  var answer: ((NSApplication.ModalResponse) -> Void)?
  func beginSheetModal(
    for host: ExactModule, completion: @escaping (NSApplication.ModalResponse) -> Void
  ) {
    host.sheet = self
    answer = completion
  }
  func cancel(_ sender: Any?) { answer?(.cancel) }
}

@MainActor struct Reply {
  let send: (URL?) -> Bool
}

@MainActor class ExactModule {
  var context: ExactModule { self }
  var limit = Duration.seconds(60)
  var sheet: NSSavePanel?
  var occupied = false
  var cancel: (() -> Void)?
  func present(_ call: CallContext, start: (ExactModule, Reply) -> () -> Void) async throws -> URL?
  {
    guard !occupied else { throw ModuleCallError.busy(resource: "presentation") }
    defer {
      sheet = nil
      cancel = nil
    }
    return await withTaskCancellationHandler {
      await withCheckedContinuation { continuation in
        cancel = start(
          self,
          Reply { value in
            self.sheet?.answer = nil
            continuation.resume(returning: value)
            return true
          })
      }
    } onCancel: {
      Task { @MainActor in self.cancel?() }
    }
  }
  func destroy() {}
}

@MainActor final class Capture: Recorder {
  let url = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
  var resume: CheckedContinuation<Void, Never>?
  var stops = 0
  var closed = false
  fileprivate let tap = TestTap()
  fileprivate lazy var track = ProcessRecorder(tap: tap)
  @available(macOS 14.2, *)
  func open(_ pid: pid_t) async throws -> UUID {
    let opening = try await track.open(pid)
    withUnsafeCurrentTask { $0?.cancel() }
    return opening
  }
  @available(macOS 14.2, *)
  func listen(_ pid: pid_t, _ input: any ProcessListener) async throws {
    try await track.listen(pid, input)
  }
  func detach(_ input: any ProcessListener) async throws { try await track.detach(input) }
  func read() async -> ProcessAudioRead { fatalError() }
  func close(_ opening: UUID?) async throws -> Bool { try await track.close(opening) }
  func abandon() async { closed = true }
  var status = noErr
  func start(_ pid: pid_t) async throws {
    await withCheckedContinuation { resume = $0 }
  }
  func stop() async throws -> Take {
    stops += 1
    try Data([42]).write(to: url)
    return Take(url: url, teardown: status)
  }
  func destroy() async { closed = true }
}

struct LocalProcessSpeech_DiscardProcessRecordingArgs {}
struct CallContext {}
struct LocalProcessSpeech_OpenProcessAudioArgs { let pid: Double }
struct LocalProcessSpeech_ReadProcessAudioArgs {}
struct LocalProcessSpeech_CloseProcessAudioArgs {}
struct ProcessAudioRead: Sendable {
  let peak: Double
  let state: String
}

private final class TestTap: Tap, @unchecked Sendable {
  var starts = 0
  private let disconnects = OSAllocatedUnfairLock(initialState: 0)
  var stops: Int { disconnects.withLock { $0 } }
  var status = noErr
  var format = {
    let format = AVAudioFormat(standardFormatWithSampleRate: 48000, channels: 2)!
    return withExtendedLifetime(format) { format.streamDescription.pointee }
  }()
  var sink: Consumers?
  var denied = false
  var duringSetup: (@Sendable () -> Void)?
  func connect(_ pid: pid_t) throws -> AudioStreamBasicDescription {
    starts += 1
    return format
  }
  func run(_ sink: Consumers) throws {
    duringSetup?()
    if denied { try check(-1, "start capture. Check System Audio Recording access") }
    self.sink = sink
  }
  func disconnect() -> OSStatus {
    disconnects.withLock { $0 += 1 }
    return status
  }
}
struct LocalProcessSpeech_StartProcessRecordingArgs { let pid: Double }
struct LocalProcessSpeech_StopProcessRecordingArgs {}
enum ModuleCallError: Error {
  case busy(resource: String)
  case declaredRefusal(reason: String)
}

extension Consumers {
  func appendDuringRead(_ input: UnsafePointer<AudioBufferList>) {
    let current = meter.withLockUnchecked { $0! }
    current.whileReading { append(input) }
  }
}

extension Meter {
  func whileReading(_ body: () -> Void) { lock.withLock(body) }
}

@main struct CheckRecording {
  @MainActor static func wait(until ready: () -> Bool) async {
    let deadline = ContinuousClock.now + .seconds(20)
    while !ready() {
      precondition(ContinuousClock.now < deadline)
      await Task.yield()
    }
  }

  @MainActor static func lifecycle() async throws {
    let module = SystemAudioModule()
    let capture = Capture()
    module.recorder = capture
    func start() async throws -> Bool {
      try await module.startProcessRecording(context: .init(), args: .init(pid: 1))
    }
    func stop() async throws -> Bool {
      try await module.stopProcessRecording(context: .init(), args: .init())
    }
    let setup = Task { try await start() }
    await wait { capture.resume != nil }
    do {
      _ = try await start()
      fatalError("Overlapping start")
    } catch ModuleCallError.busy {}
    module.occupied = true
    Task { @MainActor in capture.resume!.resume() }
    do {
      _ = try await stop()
      fatalError("Presented over another sheet")
    } catch ModuleCallError.busy(resource: "presentation") {}
    guard case .failure(is CancellationError) = await setup.result else { fatalError("Late start") }
    module.occupied = false
    let cancel = Task { try await stop() }
    await wait { module.sheet != nil }
    cancel.cancel()
    do {
      _ = try await cancel.value
      fatalError("Retired call returned")
    } catch is CancellationError {}
    let retry = Task { try await stop() }
    await wait { module.sheet != nil }
    module.sheet!.cancel(nil)
    let saved = try await retry.value
    precondition(!saved && FileManager.default.fileExists(atPath: capture.url.path))
    let failure = Task { try await stop() }
    await wait { module.sheet != nil }
    module.sheet!.url = capture.url.appendingPathComponent("missing")
    module.sheet!.answer!(.OK)
    do {
      _ = try await failure.value
      fatalError("Wrote into a file as a directory")
    } catch is CocoaError {}
    let destination = capture.url.appendingPathExtension("saved")
    defer { try? FileManager.default.removeItem(at: destination) }
    let save = Task { try await stop() }
    await wait { module.sheet != nil }
    module.sheet!.url = destination
    module.sheet!.answer!(.OK)
    let success = try await save.value
    let copy = try Data(contentsOf: destination)
    precondition(success && copy == Data([42]) && capture.stops == 1)
    precondition(!FileManager.default.fileExists(atPath: capture.url.path))

    for action in ["error", "discard", "close", "starting"] {
      let module = SystemAudioModule()
      let capture = Capture()
      module.recorder = capture
      let task = Task {
        try await module.startProcessRecording(context: .init(), args: .init(pid: 1))
      }
      await wait { capture.resume != nil }
      if action == "starting" {
        module.destroy()
        capture.resume!.resume()
        do {
          _ = try await task.value
          fatalError("Started after close")
        } catch is CancellationError {}
        await wait { capture.closed }
        return
      }
      capture.resume!.resume()
      _ = try await task.value
      capture.status = -1
      let finish = Task { try await module.stopProcessRecording(context: .init(), args: .init()) }
      await wait { module.sheet != nil }
      if action == "close" {
        module.destroy()
        guard case .failure(is CancellationError) = await finish.result else {
          fatalError("Late save")
        }
      } else if action == "error" {
        try FileManager.default.removeItem(at: destination)
        module.sheet!.url = destination
        module.sheet!.answer!(.OK)
        do {
          _ = try await finish.value
          fatalError("Lost teardown error")
        } catch ModuleCallError.declaredRefusal(let reason) {
          precondition(reason.contains("saved") && reason.contains("-1"))
        }
        let bytes = try Data(contentsOf: destination)
        precondition(bytes == Data([42]))
      } else {
        module.sheet!.cancel(nil)
        _ = try await finish.value
        _ = try await module.discardProcessRecording(context: .init(), args: .init())
      }
      precondition(!FileManager.default.fileExists(atPath: capture.url.path))
    }
  }
  @MainActor @available(macOS 14.2, *)
  static func duringSetup() async throws {
    for action in ["join", "destroy", "cancel"] {
      let module = SystemAudioModule()
      let tap = TestTap()
      let recorder = ProcessRecorder(tap: tap)
      module.recorder = recorder
      let resume = DispatchSemaphore(value: 0)
      let pid = Double(getppid())
      let began = OSAllocatedUnfairLock(initialState: false)
      tap.duringSetup = {
        began.withLock { $0 = true }
        precondition(resume.wait(timeout: .now() + 20) == .success)
      }
      let opening = Task {
        if action != "join" {
          return try await module.openProcessAudio(context: .init(), args: .init(pid: pid))
        }
        return try await module.startProcessRecording(context: .init(), args: .init(pid: pid))
      }
      await wait { began.withLock { $0 } }
      if action != "join" {
        tap.status = -1
        if action == "destroy" { module.destroy() } else { opening.cancel() }
        resume.signal()
        guard case .failure(is CancellationError) = await opening.result else {
          fatalError("Did not cancel the opening")
        }
      } else {
        Task { @MainActor in resume.signal() }
        _ = try await module.openProcessAudio(context: .init(), args: .init(pid: pid))
        _ = try await opening.value
        module.destroy()
      }
      await wait { tap.stops > 0 }
      precondition(tap.starts == 1 && tap.stops == 1)
    }
  }

  @MainActor @available(macOS 14.2, *)
  static func cancelAfterOpen() async throws {
    let module = SystemAudioModule()
    let capture = Capture()
    module.recorder = capture
    let pid = getppid()
    try await capture.track.start(pid)
    let opening = Task {
      try await module.openProcessAudio(context: .init(), args: .init(pid: Double(pid)))
    }
    guard case .failure(is CancellationError) = await opening.result else {
      fatalError("Returned success after cancellation")
    }
    let next = try await capture.track.open(pid)
    let stale = try await capture.track.close(UUID())
    let closed = try await capture.track.close(next)
    precondition(!stale && closed)
    precondition(!capture.closed && capture.tap.starts == 1 && capture.tap.stops == 0)
    await capture.track.abandon()
    precondition(capture.tap.stops == 1)
  }

  @MainActor @available(macOS 14.2, *)
  static func sharing() async throws {
    for first in ["meter", "file", "exit"] {
      let module = SystemAudioModule()
      let child = Process()
      let pipe = Pipe()
      child.standardInput = pipe
      child.executableURL = URL(fileURLWithPath: "/bin/cat")
      try child.run()
      defer { try? pipe.fileHandleForWriting.close() }
      let pid = Double(child.processIdentifier)
      let tap = TestTap()
      module.recorder = ProcessRecorder(tap: tap)
      func read() async throws -> ProcessAudioRead {
        try await module.readProcessAudio(context: .init(), args: .init())
      }
      func close() async throws {
        _ = try await module.closeProcessAudio(context: .init(), args: .init())
      }
      func open() async throws {
        _ = try await module.openProcessAudio(context: .init(), args: .init(pid: pid))
      }
      tap.status = -1
      func expectReleaseError(_ call: () async throws -> Void) async throws {
        do {
          try await call()
          fatalError("Lost the release error")
        } catch ModuleCallError.declaredRefusal(let reason) {
          precondition(reason.contains("-1"))
        }
      }
      if first != "file" { try await open() }
      if first == "meter" {
        do {
          _ = try await module.startProcessRecording(
            context: .init(), args: .init(pid: Double(Int32.max)))
          fatalError("Joined another process")
        } catch ModuleCallError.busy {}
      }
      _ = try await module.startProcessRecording(context: .init(), args: .init(pid: pid))
      if first == "file" { try await open() }
      precondition(tap.starts == 1)
      let format = AVAudioFormat(standardFormatWithSampleRate: 48000, channels: 2)!
      let buffer = AVAudioPCMBuffer(pcmFormat: format, frameCapacity: 64)!
      buffer.frameLength = 64
      for i in 0..<64 {
        buffer.floatChannelData![0][i] = 0
        buffer.floatChannelData![1][i] = 0.25
      }
      buffer.floatChannelData![1][0] = -0.75
      buffer.floatChannelData![0][0] = .infinity
      buffer.floatChannelData![0][1] = .nan
      tap.sink!.append(buffer.audioBufferList)
      let level = try await read()
      precondition(level.state == "live" && level.peak == 0.75)
      let quiet = try await read()
      precondition(quiet.state == "live" && quiet.peak == 0)
      if first == "meter" {
        try await close()
        precondition(tap.stops == 0)
        tap.sink!.append(buffer.audioBufferList)
      } else if first == "exit" {
        tap.sink!.appendDuringRead(buffer.audioBufferList)
        try pipe.fileHandleForWriting.close()
        await wait { tap.stops == 1 }
        let final = try await read()
        precondition(final.state == "process-exited" && final.peak == 0.75)
        tap.sink!.append(buffer.audioBufferList)
      }
      let save = Task { try await module.stopProcessRecording(context: .init(), args: .init()) }
      await wait { module.sheet != nil }
      if first == "file" {
        precondition(tap.stops == 0)
        for duringRead in [false, true] {
          buffer.floatChannelData![1][0] = -0.75
          if duringRead {
            tap.sink!.appendDuringRead(buffer.audioBufferList)
          } else {
            tap.sink!.append(buffer.audioBufferList)
          }
          buffer.floatChannelData![1][0] = 0.25
          tap.sink!.append(buffer.audioBufferList)
          let next = try await read()
          precondition(next.peak == 0.75, "Lost the louder buffer")
          let reset = try await read()
          precondition(reset.peak == 0)
        }
        try await expectReleaseError(close)
      } else {
        try await close()
      }
      let closed = try await read()
      precondition(closed.state == "closed" && closed.peak == 0, "Read from a closed meter")
      precondition(tap.stops == 1)
      let url = FileManager.default.temporaryDirectory.appendingPathComponent(
        UUID().uuidString + ".caf")
      defer { try? FileManager.default.removeItem(at: url) }
      module.sheet!.url = url
      module.sheet!.answer!(.OK)
      if first == "file" {
        _ = try await save.value
      } else {
        try await expectReleaseError { _ = try await save.value }
      }
      let file = try AVAudioFile(forReading: url)
      precondition(file.length == (first == "file" ? 64 : 128))
      module.destroy()
    }
  }

  @MainActor @available(macOS 14.2, *)
  static func formats() async throws {
    let changes: [(inout AudioStreamBasicDescription) -> Void] = [
      { $0.mFormatID = kAudioFormatMPEG4AAC },
      { $0.mFormatFlags |= kAudioFormatFlagIsBigEndian },
      { $0.mFormatFlags &= ~kAudioFormatFlagIsFloat },
      { $0.mBitsPerChannel = 64 },
    ]
    for change in changes {
      let tap = TestTap()
      change(&tap.format)
      let recorder = ProcessRecorder(tap: tap)
      do {
        _ = try await recorder.open(getppid())
        fatalError("Metered samples that are not native Float32")
      } catch ModuleCallError.declaredRefusal {}
      precondition(tap.stops == 1)
    }
  }

  static func main() async throws {
    guard #available(macOS 14.2, *) else { return }
    try await SpeechTest.main()
    try await cancelAfterOpen()
    try await lifecycle()
    try await duringSetup()
    try await sharing()
    try await formats()
    try await captions()
    let source = ProcessRecorder.source(37)
    precondition(source.processes == [37] && !source.isExclusive && source.isPrivate)
    if #available(macOS 26, *) { precondition(!source.isProcessRestoreEnabled) }
    let module = SystemAudioModule()
    for pid in [0, -1, 1.5, Double(getpid()), Double(Int32.max)] {
      do {
        _ = try await module.startProcessRecording(context: .init(), args: .init(pid: pid))
        fatalError("Captured an invalid source")
      } catch ModuleCallError.declaredRefusal {}
    }
    do {
      _ = try await module.stopProcessRecording(context: .init(), args: .init())
      fatalError("Returned a recording after a refusal")
    } catch ModuleCallError.declaredRefusal {}
    module.destroy()

    for interleaved in [true, false] {
      let format = AVAudioFormat(
        commonFormat: .pcmFormatFloat32, sampleRate: 48000,
        channels: 2, interleaved: interleaved)!
      let input = AVAudioPCMBuffer(pcmFormat: format, frameCapacity: 64)!
      input.frameLength = 64
      for i in 0..<64 {
        input.floatChannelData![0][i * input.stride] = 0.25
        input.floatChannelData![1][i * input.stride] = -0.5
      }
      let file = try RecordingFile(format.streamDescription.pointee)
      file.append(input.audioBufferList)
      file.append(input.audioBufferList)
      let take = try file.finish(teardown: -1)
      precondition(take.teardown == -1)
      let url = take.url
      defer { try? FileManager.default.removeItem(at: url) }
      let saved = try AVAudioFile(forReading: url)
      precondition(saved.length == 128 && saved.processingFormat.sampleRate == 48000)
      let samples = AVAudioPCMBuffer(pcmFormat: saved.processingFormat, frameCapacity: 128)!
      try saved.read(into: samples)
      for i in 0..<128 {
        precondition(samples.floatChannelData![0][i] == 0.25)
        precondition(samples.floatChannelData![1][i] == -0.5)
      }
      if !interleaved {
        let short = try RecordingFile(format.streamDescription.pointee)
        let buffers = UnsafeMutableAudioBufferListPointer(input.mutableAudioBufferList)
        buffers[1].mDataByteSize /= 2
        short.append(UnsafePointer(buffers.unsafeMutablePointer))
        let path = try short.finish(teardown: noErr).url
        defer { try? FileManager.default.removeItem(at: path) }
        let partial = try AVAudioFile(forReading: path)
        precondition(partial.length == 32)
      }
      let abandoned: URL
      do {
        let empty = try RecordingFile(format.streamDescription.pointee)
        abandoned = empty.url
        do {
          _ = try empty.finish(teardown: noErr)
          fatalError("Published an empty recording")
        } catch ModuleCallError.declaredRefusal {}
      }
      precondition(!FileManager.default.fileExists(atPath: abandoned.path))
    }
  }
}
