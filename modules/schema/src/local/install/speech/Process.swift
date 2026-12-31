@preconcurrency import AVFoundation
@preconcurrency import Speech

// Core Audio lends the stereo buffers only for this callback. Keep a bounded
// mono copy and wake the main queue once for all buffers since the last drain.
private final class ProcessInput: ProcessListener, @unchecked Sendable {
  private let ready = DispatchSource.makeUserDataAddSource(queue: .main)
  private let lock = NSLock()
  private let capacity = 96000
  private var pending = [Float]()
  private var spare = [Float]()
  private var format: AVAudioFormat?
  private var interleaved = false
  private let exit: @Sendable () -> Void
  var releaseStatus = noErr

  init(drain: @escaping @MainActor @Sendable () -> Void, exit: @escaping @Sendable () -> Void) {
    self.exit = exit
    ready.setEventHandler { MainActor.assumeIsolated { drain() } }
    ready.activate()
  }

  deinit { ready.cancel() }

  func exited() { exit() }

  func configure(_ description: AudioStreamBasicDescription) throws {
    var source = description
    guard source.mFormatID == kAudioFormatLinearPCM, source.mSampleRate > 0,
      source.mChannelsPerFrame == 2, source.mBitsPerChannel == 32,
      let stereo = AVAudioFormat(streamDescription: &source),
      stereo.commonFormat == .pcmFormatFloat32, stereo.channelCount == 2,
      let mono = AVAudioFormat(standardFormatWithSampleRate: stereo.sampleRate, channels: 1)
    else { throw refusal("Process speech needs stereo Float32 audio.") }
    format = mono
    interleaved = stereo.isInterleaved
    pending.reserveCapacity(capacity)
    spare.reserveCapacity(capacity)
  }

  func append(_ input: UnsafePointer<AudioBufferList>) {
    let list = UnsafeMutableAudioBufferListPointer(UnsafeMutablePointer(mutating: input))
    guard list.count == (interleaved ? 1 : 2), let first = list[0].mData,
      let last = list[list.count - 1].mData
    else { return }
    let step = interleaved ? 2 : 1
    let frames = Int(min(list[0].mDataByteSize, list[list.count - 1].mDataByteSize)) / (4 * step)
    let left = first.assumingMemoryBound(to: Float.self)
    let right = last.assumingMemoryBound(to: Float.self) + (step - 1)
    guard frames > 0, lock.try() else { return }
    defer { lock.unlock() }
    guard frames <= capacity - pending.count else { return }
    for i in 0..<frames { pending.append((left[i * step] + right[i * step]) * 0.5) }
    ready.add(data: 1)
  }

  @MainActor func drain(into request: SFSpeechAudioBufferRecognitionRequest) {
    lock.withLock { swap(&pending, &spare) }
    defer { spare.removeAll(keepingCapacity: true) }
    guard !spare.isEmpty, let format,
      let buffer = AVAudioPCMBuffer(pcmFormat: format, frameCapacity: UInt32(spare.count))
    else { return }
    buffer.frameLength = buffer.frameCapacity
    buffer.floatChannelData![0].update(from: spare, count: spare.count)
    request.append(buffer)
  }
}

final class ProcessSpeechModule: SystemAudioModule {
  private var transcript = ProcessTranscript(source: "process", pid: 0, text: "", state: "idle") {
    didSet { for observer in observers.values { observer.yield(transcript) } }
  }
  private var observers = [UUID: AsyncStream<ProcessTranscript>.Continuation]()
  private var generation = 0
  private var starting = false
  private var input: ProcessInput?
  private var request: SFSpeechAudioBufferRecognitionRequest?
  private var recognition: SFSpeechRecognitionTask?
  private var route: AudioObjectPropertyListenerBlock?
  private var ending: String?
  private var finalReceived = false
  private var timeout: Task<Void, Never>?
  private var waiting = [UUID: CheckedContinuation<ProcessTranscript, Error>]()
  private var teardownError: Error?

  private func publish(_ state: String, text: String? = nil) {
    transcript = ProcessTranscript(
      source: "process", pid: transcript.pid, text: text ?? transcript.text, state: state)
  }

  func processTranscript(context: CallContext) -> AsyncStream<ProcessTranscript> {
    let key = UUID()
    return AsyncStream(bufferingPolicy: .bufferingNewest(1)) { observer in
      observers[key] = observer
      observer.yield(transcript)
      observer.onTermination = { [weak self] _ in
        Task { @MainActor in self?.observers[key] = nil }
      }
    }
  }

  func startProcessListening(
    context: CallContext, args: LocalProcessSpeech_StartProcessListeningArgs
  )
    async throws -> Bool
  {
    try checkLive()
    guard #available(macOS 14.2, *) else {
      throw refusal("Process speech needs macOS 14.2 or later.")
    }
    guard !starting, input == nil else { throw ModuleCallError.busy(resource: "process speech") }
    let pid = try process(args.pid)
    guard let recognizer = SFSpeechRecognizer(locale: Locale(identifier: args.locale)),
      recognizer.isAvailable, recognizer.supportsOnDeviceRecognition
    else { throw refusal("On-device speech is unavailable for this locale.") }
    starting = true
    defer { starting = false }
    generation += 1
    let take = generation
    let permission = await withCheckedContinuation { reply in
      SFSpeechRecognizer.requestAuthorization { @Sendable in reply.resume(returning: $0) }
    }
    try checkLive()
    guard take == generation else { throw CancellationError() }
    guard permission == .authorized else {
      throw refusal("Allow Speech Recognition in System Settings.")
    }
    let input = ProcessInput(
      drain: { [weak self] in
        guard let self, take == self.generation, let request = self.request else { return }
        self.input?.drain(into: request)
      },
      exit: { [weak self] in
        Task { @MainActor in
          if self?.generation == take { self?.end("process-exited") }
        }
      })
    let changed: AudioObjectPropertyListenerBlock = { [weak self] _, _ in
      Task { @MainActor in
        if self?.generation == take { self?.end("output-changed") }
      }
    }
    var address = outputAddress
    try check(
      AudioObjectAddPropertyListenerBlock(
        AudioObjectID(kAudioObjectSystemObject),
        &address, .main, changed), "observe the default output")
    route = changed
    self.input = input
    teardownError = nil
    transcript = ProcessTranscript(source: "process", pid: args.pid, text: "", state: "starting")
    do {
      try await recorder.listen(pid, input)
      try checkLive()
      guard generation == take else { throw CancellationError() }
    } catch {
      var failure = error
      do {
        try await recorder.detach(input)
      } catch {
        if case ModuleCallError.declaredRefusal(let reason) = failure,
          case ModuleCallError.declaredRefusal(let cleanup) = error
        {
          failure = refusal("\(reason) \(cleanup)")
        }
      }
      if generation == take { finish("failed", error: failure) }
      throw failure
    }
    if let ending {
      detach(input, state: ending)
      throw CancellationError()
    }
    let request = SFSpeechAudioBufferRecognitionRequest()
    request.requiresOnDeviceRecognition = true
    request.shouldReportPartialResults = true
    self.request = request
    publish("listening")
    recognition = recognizer.recognitionTask(with: request) { [weak self] result, error in
      guard let self, generation == take else { return }
      if let result {
        publish(transcript.state, text: result.bestTranscription.formattedString)
      }
      if error != nil || result?.isFinal == true {
        end(error == nil ? "finished" : "failed", final: true)
      }
    }
    input.drain(into: request)
    return true
  }

  private var outputAddress: AudioObjectPropertyAddress {
    .init(
      mSelector: kAudioHardwarePropertyDefaultOutputDevice, mScope: kAudioObjectPropertyScopeGlobal,
      mElement: kAudioObjectPropertyElementMain)
  }

  func stopProcessListening(context: CallContext, args: LocalProcessSpeech_StopProcessListeningArgs)
    async throws -> ProcessTranscript
  {
    try checkLive()
    guard input != nil else {
      if starting { generation += 1 }
      if let teardownError {
        self.teardownError = nil
        throw teardownError
      }
      return transcript
    }
    end("finished")
    let id = UUID()
    let result = try await withTaskCancellationHandler {
      try await withCheckedThrowingContinuation { waiting[id] = $0 }
    } onCancel: {
      Task { @MainActor in
        guard let stop = self.waiting.removeValue(forKey: id) else { return }
        stop.resume(throwing: CancellationError())
        if self.waiting.isEmpty { self.end("finished", final: true) }
      }
    }
    try Task.checkCancellation()
    return result
  }

  private func end(_ state: String, final: Bool = false) {
    guard let input else { return }
    if final { finalReceived = true }
    if let ending {
      // Until the final-result wait begins, setup or detach still owns completion.
      if final && timeout != nil { finish(ending) }
      return
    }
    ending = state
    if state == "output-changed" || state == "process-exited" {
      publish(state)
    }
    // During setup, Start must report a refused tap to every pending Stop.
    if request != nil { detach(input, state: state) }
  }

  private func detach(_ input: ProcessInput, state: String) {
    let take = generation
    Task {
      do {
        try await recorder.detach(input)
      } catch {
        guard generation == take else { return }
        teardownError = error
      }
      guard generation == take else { return }
      if let request {
        input.drain(into: request)
        self.request = nil
        request.endAudio()
        guard generation == take else { return }
      }
      if finalReceived || recognition == nil {
        finish(state)
      } else {
        timeout = Task {
          try? await Task.sleep(for: .seconds(5))
          if generation == take { finish(state) }
        }
      }
    }
  }

  private func finish(_ state: String, error: Error? = nil) {
    generation += 1
    if let route {
      var address = outputAddress
      AudioObjectRemovePropertyListenerBlock(
        AudioObjectID(kAudioObjectSystemObject), &address, .main, route)
      self.route = nil
    }
    timeout?.cancel()
    timeout = nil
    input = nil
    request = nil
    recognition?.cancel()
    recognition = nil
    ending = nil
    finalReceived = false
    publish(state)
    for stop in waiting.values {
      if let error = error ?? teardownError {
        stop.resume(throwing: error)
      } else {
        stop.resume(returning: transcript)
      }
    }
    if !waiting.isEmpty { teardownError = nil }
    waiting.removeAll()
  }

  override func destroy() {
    finish("closed", error: CancellationError())
    for observer in observers.values { observer.finish() }
    observers.removeAll()
    super.destroy()
  }
}
