import Speech

struct LocalProcessSpeech_StartProcessListeningArgs {
  let pid: Double
  let locale: String
}
struct LocalProcessSpeech_StopProcessListeningArgs {}
struct ProcessTranscript: Sendable {
  let source: String
  let pid: Double
  let text: String
  let state: String
}

extension ProcessInput {
  var signal: DispatchSourceUserDataAdd { ready }
}

extension ProcessSpeechModule {
  var signal: DispatchSourceUserDataAdd { input!.signal }
  var stopCount: Int { waiting.count }
  var captionState: String { transcript.state }
  func listen(_ locale: String = "en-US") async throws {
    _ = try await startProcessListening(
      context: .init(), args: .init(pid: Double(getppid()), locale: locale))
  }
  func stop() -> Task<ProcessTranscript, Error> {
    Task { try await stopProcessListening(context: .init(), args: .init()) }
  }
  var task: SFSpeechRecognitionTask? { recognition }
  func changeOutput() {
    var address = outputAddress
    route!(1, &address)
  }
}

extension ProcessRecorder {
  func endProcess() { exited(consumers!.id) }
}

extension CheckRecording {
  @MainActor @available(macOS 14.2, *)
  static func captionSetup() async throws {
    let module = ProcessSpeechModule()
    defer { module.destroy() }
    let tap = TestTap()
    module.recorder = ProcessRecorder(tap: tap)
    for (locale, message) in [
      ("tlh", "On-device speech is unavailable for this locale."),
      ("en-US", "Allow Speech Recognition in System Settings."),
    ] {
      do {
        try await SFSpeechRecognizer.permission.withValue(.denied) {
          try await module.listen(locale)
        }
        fatalError("Listened without authorization")
      } catch ModuleCallError.declaredRefusal(let reason) {
        precondition(reason == message && tap.starts == 0)
      }
    }
    for denied in [true, false] {
      tap.denied = denied
      tap.status = denied ? -77 : noErr
      let entered = OSAllocatedUnfairLock(initialState: false)
      let resume = DispatchSemaphore(value: 0)
      tap.duringSetup = {
        entered.withLock { $0 = true }
        precondition(resume.wait(timeout: .now() + 20) == .success)
      }
      let start = Task { try await module.listen() }
      await wait { entered.withLock { $0 } }
      let cancelled = module.stop()
      await wait { module.stopCount == 1 }
      cancelled.cancel()
      guard case .failure(is CancellationError) = await cancelled.result else { fatalError() }
      precondition(module.captionState == "starting", "Finished before the tap answered")
      let stop = module.stop()
      await wait { module.stopCount == 1 }
      resume.signal()
      if denied {
        guard case .failure(ModuleCallError.declaredRefusal(let reason)) = await start.result,
          case .failure(ModuleCallError.declaredRefusal(let other)) = await stop.result
        else { fatalError("Start and Finish must both report a failed tap") }
        precondition(reason == other && reason.contains("System Audio Recording"))
        precondition(reason.contains("-77"), "Lost the cleanup error after a refused tap")
        let last = try await module.stop().value
        precondition(last.state == "failed")
      } else {
        guard case .failure(is CancellationError) = await start.result else { fatalError() }
        let last = try await stop.value
        precondition(last.state == "finished")
      }
      precondition(tap.stops == tap.starts && module.task == nil)
    }
  }

  @MainActor @available(macOS 14.2, *)
  static func captionErrors() async throws {
    let module = ProcessSpeechModule()
    defer { module.destroy() }
    let tap = TestTap()
    module.recorder = ProcessRecorder(tap: tap)
    for (stopping, status) in [(true, noErr), (false, noErr), (true, -77), (false, -77)] {
      tap.status = status
      try await module.listen()
      let task = module.task!
      task.send(Words(formattedString: "last words"), nil)
      let pending = stopping ? module.stop() : nil
      if stopping { await wait { task.request.ended } }
      task.send(nil, CocoaError(.featureUnsupported))
      await wait { task.cancelled }
      var stop = pending ?? module.stop()
      if status != noErr {
        guard case .failure(ModuleCallError.declaredRefusal(let reason)) = await stop.result else {
          fatalError("Lost the cleanup error")
        }
        precondition(reason.contains("-77"))
        stop = module.stop()
      }
      let last = try await stop.value
      precondition(last.text == "last words" && last.state == (stopping ? "finished" : "failed"))
    }
  }

  @MainActor @available(macOS 14.2, *)
  static func exitedListener() async throws {
    let tap = TestTap()
    tap.status = -77
    let recorder = ProcessRecorder(tap: tap)
    let input = ProcessInput(drain: {}, exit: {})
    let other = ProcessInput(drain: {}, exit: {})
    try await recorder.listen(getppid(), input)
    do {
      try await recorder.listen(getppid(), other)
      fatalError("Attached a second listener")
    } catch ModuleCallError.busy {}
    await recorder.endProcess()
    try await recorder.detach(other)
    tap.status = noErr
    let opening = try await recorder.open(getppid())
    do {
      try await recorder.detach(input)
      fatalError("The new meter erased the listener's cleanup error")
    } catch ModuleCallError.declaredRefusal(let reason) {
      precondition(reason.contains("-77"))
    }
    try await recorder.detach(input)
    _ = try await recorder.close(opening)
    precondition(tap.stops == 2)
  }

  @MainActor @available(macOS 14.2, *)
  static func finalWords() async throws {
    let module = ProcessSpeechModule()
    defer { module.destroy() }
    let tap = TestTap()
    module.recorder = ProcessRecorder(tap: tap)
    try await module.listen()
    let take = module.task!
    let signal = module.signal
    let first = module.stop()
    let second = module.stop()
    await wait { take.request.ended && module.stopCount == 2 }
    first.cancel()
    await wait { module.stopCount != 2 }
    guard case .failure(is CancellationError) = await first.result else { fatalError() }
    precondition(!take.cancelled, "Another caller is waiting for the final words")
    second.cancel()
    await wait { take.cancelled }
    guard case .failure(is CancellationError) = await second.result else { fatalError() }
    precondition(signal.isCancelled && tap.stops == 1)

    module.limit = .milliseconds(1)
    try await module.listen()
    let next = module.task!
    take.send(Words(formattedString: "stale", isFinal: true), nil)
    next.send(Words(formattedString: "last partial"), nil)
    let stop = module.stop()
    await wait { next.cancelled }
    let result = try await stop.value
    precondition(next.request.ended && result.text == "last partial" && tap.stops == 2)
  }

  @MainActor @available(macOS 14.2, *)
  static func threeConsumers() async throws {
    let pid = Double(getppid())
    let format = AVAudioFormat(standardFormatWithSampleRate: 48000, channels: 2)!
    let buffer = AVAudioPCMBuffer(pcmFormat: format, frameCapacity: 1)!
    buffer.frameLength = 1
    buffer.floatChannelData![0][0] = 0.5
    buffer.floatChannelData![1][0] = 0
    enum Consumer { case meter, file, speech }
    let orders: [[Consumer]] = [
      [.file, .meter, .speech], [.file, .speech, .meter],
      [.speech, .meter, .file], [.meter, .file, .speech],
    ]
    for order in orders {
      let module = ProcessSpeechModule()
      defer { module.destroy() }
      let tap = TestTap()
      module.recorder = ProcessRecorder(tap: tap)
      _ = try await module.openProcessAudio(context: .init(), args: .init(pid: pid))
      try await module.listen()
      _ = try await module.startProcessRecording(context: .init(), args: .init(pid: pid))
      let task = module.task!
      for (index, consumer) in order.enumerated() {
        precondition(tap.starts == 1 && tap.stops == 0)
        tap.sink!.append(buffer.audioBufferList)
        if order[index...].contains(.speech) {
          await wait { task.request.samples.count == index + 1 }
          precondition(task.request.samples.last == 0.25)
        }
        let level = try await module.readProcessAudio(context: .init(), args: .init())
        if order[index...].contains(.meter) {
          precondition(level.state == "live" && level.peak == 0.5)
        } else {
          precondition(level.state == "closed")
        }
        switch consumer {
        case .meter:
          _ = try await module.closeProcessAudio(context: .init(), args: .init())
        case .speech:
          let stop = module.stop()
          await wait { task.request.ended }
          task.send(Words(formattedString: "done", isFinal: true), nil)
          _ = try await stop.value
        case .file:
          let file = try await module.recorder.stop()
          defer { try? FileManager.default.removeItem(at: file.url) }
          let saved = try AVAudioFile(forReading: file.url)
          precondition(saved.length == index + 1)
        }
      }
      precondition(tap.stops == 1)
    }
  }

  @MainActor @available(macOS 14.2, *)
  static func captions() async throws {
    try await captionSetup()
    try await captionErrors()
    try await exitedListener()
    try await finalWords()
    try await threeConsumers()
    let mic = SpeechModule()
    _ = try await mic.startListening(context: .init(), args: .init())
    let local = mic.take!
    defer { mic.destroy() }
    for end in ["denied", "stop", "exit", "route", "final", "destroy"] {
      defer { precondition(mic.microphone.running && !local.cancelled && !local.request.ended) }
      let child = Process()
      let pipe = Pipe()
      child.standardInput = pipe
      child.executableURL = URL(fileURLWithPath: "/bin/cat")
      try child.run()
      defer { try? pipe.fileHandleForWriting.close() }
      let pid = Double(child.processIdentifier)
      let module = ProcessSpeechModule()
      let tap = TestTap()
      let format = AVAudioFormat(
        commonFormat: .pcmFormatFloat32, sampleRate: 48000,
        channels: 2, interleaved: end == "route")!
      tap.format = format.streamDescription.pointee
      module.recorder = ProcessRecorder(tap: tap)
      var events = module.processTranscript(context: .init()).makeAsyncIterator()
      _ = await events.next()
      tap.denied = end == "denied"
      do {
        _ = try await module.startProcessListening(
          context: .init(), args: .init(pid: pid, locale: "en-US"))
        precondition(!tap.denied)
      } catch ModuleCallError.declaredRefusal(let reason) {
        precondition(tap.denied && reason.contains("System Audio Recording") && tap.stops == 1)
        let failed = try await module.stop().value
        precondition(failed.state == "failed")
        module.destroy()
        continue
      }
      let task = module.task!
      precondition(task.request.requiresOnDeviceRecognition)
      _ = try await module.startProcessRecording(context: .init(), args: .init(pid: pid))
      precondition(tap.starts == 1)
      let buffer = AVAudioPCMBuffer(pcmFormat: format, frameCapacity: 64)!
      buffer.frameLength = 64
      for i in 0..<64 {
        buffer.floatChannelData![0][i * buffer.stride] = 0
        buffer.floatChannelData![1][i * buffer.stride] = 0.5
      }
      tap.sink!.append(buffer.audioBufferList)
      await wait { task.request.samples.count == 64 }
      precondition(task.request.samples.allSatisfy { $0 == 0.25 })
      task.send(Words(formattedString: "meeting"), nil)
      precondition(local.request.samples.isEmpty)
      let heard = await events.next()!
      precondition(heard.pid == pid && heard.source == "process" && heard.text == "meeting")
      if end == "destroy" {
        module.destroy()
        await wait { tap.stops == 1 }
        precondition(task.cancelled)
        continue
      }
      if end == "stop" {
        await module.recorder.abandon()
        precondition(tap.stops == 0)
      } else if end == "exit" {
        try pipe.fileHandleForWriting.close()
        await wait { task.request.ended }
      } else if end == "route" {
        module.changeOutput()
        await wait { task.request.ended }
      } else {
        task.send(Words(formattedString: "meeting over", isFinal: true), nil)
        await wait { task.cancelled }
      }
      if end == "route" || end == "exit" {
        let event = await events.next()!
        precondition(event.state == (end == "route" ? "output-changed" : "process-exited"))
      }
      let stop = Task { try await module.stopProcessListening(context: .init(), args: .init()) }
      await wait { task.request.ended }
      task.send(Words(formattedString: "meeting over", isFinal: true), nil)
      let result = try await stop.value
      precondition(result.text == "meeting over" && result.source == "process")
      let expected =
        end == "exit" ? "process-exited" : end == "route" ? "output-changed" : "finished"
      precondition(result.state == expected)
      if end == "route" || end == "final" { precondition(tap.stops == 0) }
      if end != "stop" {
        let take = try await module.recorder.stop()
        defer { try? FileManager.default.removeItem(at: take.url) }
        let saved = try AVAudioFile(forReading: take.url)
        precondition(saved.length == 64 && saved.processingFormat.channelCount == 2)
      }
      precondition(tap.stops == 1)
      module.destroy()
    }
  }
}
