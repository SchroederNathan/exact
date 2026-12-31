import AppKit
import AudioToolbox
import CoreAudio
import ExactAppModules
import ExactModules
import Foundation
import UniformTypeIdentifiers
import os

struct Take: Sendable {
  let url: URL
  let teardown: OSStatus
}

protocol Recorder: Sendable {
  @available(macOS 14.2, *)
  func start(_ pid: pid_t) async throws
  @available(macOS 14.2, *)
  func open(_ pid: pid_t) async throws -> UUID
  @available(macOS 14.2, *)
  func listen(_ pid: pid_t, _ input: any ProcessListener) async throws
  func detach(_ input: any ProcessListener) async throws
  func read() async -> ProcessAudioRead
  func close(_ opening: UUID?) async throws -> Bool
  func abandon() async
  func stop() async throws -> Take
  func destroy() async
}

class SystemAudioModule: ExactModule {
  private enum State {
    case idle
    case starting(Task<Void, Error>)
    case recording, stopping, closed
  }
  private var state = State.idle
  var recorder: any Recorder = ProcessRecorder()
  private var pending: Take?
  private var panel: NSSavePanel?

  fileprivate func checkLive() throws {
    if case .closed = state { throw CancellationError() }
    try Task.checkCancellation()
  }

  fileprivate func process(_ value: Double) throws -> pid_t {
    guard let pid = pid_t(exactly: value), pid > 0, pid != getpid() else {
      throw refusal("Choose the PID of another process playing audio.")
    }
    return pid
  }

  func openProcessAudio(
    context: CallContext, args: LocalSystemAudio_OpenProcessAudioArgs
  ) async throws -> Bool {
    try checkLive()
    guard #available(macOS 14.2, *) else {
      throw refusal("Process audio needs macOS 14.2 or later.")
    }
    let opening = try await recorder.open(process(args.pid))
    if case .closed = state { throw CancellationError() }
    if Task.isCancelled {
      _ = try? await recorder.close(opening)
      throw CancellationError()
    }
    return true
  }

  func readProcessAudio(
    context: CallContext, args: LocalSystemAudio_ReadProcessAudioArgs
  ) async throws -> ProcessAudioRead {
    try checkLive()
    return await recorder.read()
  }

  func closeProcessAudio(
    context: CallContext, args: LocalSystemAudio_CloseProcessAudioArgs
  ) async throws -> Bool {
    try checkLive()
    return try await recorder.close(nil)
  }

  func startProcessRecording(
    context: CallContext, args: LocalSystemAudio_StartProcessRecordingArgs
  ) async throws -> Bool {
    try checkLive()
    guard case .idle = state else { throw ModuleCallError.busy(resource: "process audio") }
    guard pending == nil else {
      throw refusal("Save or discard the last recording first.")
    }
    guard #available(macOS 14.2, *) else {
      throw refusal("Process recording needs macOS 14.2 or later.")
    }
    let pid = try process(args.pid)
    let setup = Task { [recorder] in try await recorder.start(pid) }
    state = .starting(setup)
    let result = await withTaskCancellationHandler {
      await setup.result
    } onCancel: {
      setup.cancel()
    }
    guard case .starting(let current) = state, current == setup else { throw CancellationError() }
    state = .idle
    try result.get()
    state = .recording
    if Task.isCancelled {
      state = .stopping
      await recorder.abandon()
      if case .stopping = state { state = .idle }
      throw CancellationError()
    }
    return true
  }

  func stopProcessRecording(
    context call: CallContext, args: LocalSystemAudio_StopProcessRecordingArgs
  ) async throws -> Bool {
    try checkLive()
    let setup: Task<Void, Error>?
    switch state {
    case .starting(let task): setup = task
    case .recording: setup = nil
    case .idle where pending != nil: setup = nil
    case .idle: throw refusal("Start a process recording first.")
    default: throw ModuleCallError.busy(resource: "process audio")
    }
    state = .stopping
    defer {
      if case .closed = state { discard() } else { state = .idle }
    }
    try await setup?.value
    if pending == nil { pending = try await recorder.stop() }
    try checkLive()
    guard let take = pending else { throw CancellationError() }
    let destination = try await chooseDestination(call)
    try checkLive()
    guard let destination else { return false }
    try await Task.detached {
      try Data(contentsOf: take.url, options: .alwaysMapped).write(
        to: destination, options: .atomic)
    }.value
    discard()
    try checkLive()
    if take.teardown != noErr {
      throw refusal("Recording saved. Core Audio reported error \(take.teardown) during cleanup.")
    }
    return true
  }

  private func chooseDestination(_ call: CallContext) async throws -> URL? {
    defer { panel = nil }
    return try await context.present(call) { window, reply in
      let panel = NSSavePanel()
      self.panel = panel
      panel.nameFieldStringValue = "Recording.caf"
      panel.allowedContentTypes = [.init(filenameExtension: "caf")!]
      panel.beginSheetModal(for: window) { answer in
        _ = reply.send(answer == .OK ? panel.url : nil)
      }
      return { panel.cancel(nil) }
    }
  }

  func discardProcessRecording(
    context: CallContext, args: LocalSystemAudio_DiscardProcessRecordingArgs
  ) async throws -> Bool {
    try checkLive()
    guard case .idle = state else { throw ModuleCallError.busy(resource: "process audio") }
    guard pending != nil else { return false }
    discard()
    return true
  }

  private func discard() {
    if let pending { try? FileManager.default.removeItem(at: pending.url) }
    pending = nil
  }

  override func destroy() {
    let previous = state
    state = .closed
    switch previous {
    case .closed: return
    case .starting(let setup): setup.cancel()
    case .stopping: panel?.cancel(nil)
    case .idle, .recording: discard()
    }
    Task { [recorder] in
      if case .starting(let setup) = previous { _ = await setup.result }
      await recorder.destroy()
    }
  }
}

private func refusal(_ reason: String) -> ModuleCallError {
  .declaredRefusal(reason: reason)
}

private func check(_ status: OSStatus, _ operation: String) throws {
  guard status == noErr else {
    throw refusal("Could not \(operation) (Core Audio \(status)).")
  }
}

// Serialize setup and teardown off the main actor, including a stop during a permission prompt.
private actor ProcessRecorder: Recorder {
  private let tap: any Tap
  private var watch: DispatchSourceProcess?
  private var consumers: Consumers?
  private var output: RecordingFile?
  private var meter: Meter?
  private var teardown = noErr
  private var closed = false

  init(tap: sending any Tap = ProcessTap()) { self.tap = tap }

  @available(macOS 14.2, *)
  static func source(_ process: AudioObjectID) -> CATapDescription {
    let description = CATapDescription(stereoMixdownOfProcesses: [process])
    description.isPrivate = true
    description.name = "Process recording"
    if #available(macOS 26, *) { description.isProcessRestoreEnabled = false }
    return description
  }

  @available(macOS 14.2, *)
  private func join(_ pid: pid_t, attach: (Consumers) throws -> Void) throws {
    try Task.checkCancellation()
    guard !closed else { throw CancellationError() }
    if let consumers {
      guard consumers.pid == pid else { throw ModuleCallError.busy(resource: "process audio") }
      try attach(consumers)
      return
    }
    guard meter == nil && output == nil else {
      throw refusal("The process exited. Close the track and stop any recording first.")
    }
    let id = UUID()
    let watch = DispatchSource.makeProcessSource(identifier: pid, eventMask: .exit)
    watch.setEventHandler { [weak self] in
      Task { await self?.exited(id) }
    }
    self.watch = watch
    watch.activate()
    do {
      let format = try tap.connect(pid)
      let sink = Consumers(pid: pid, id: id, format: format)
      try Task.checkCancellation()
      try attach(sink)
      consumers = sink
      try tap.run(sink)
      teardown = noErr
    } catch {
      disconnect()
      meter = nil
      output = nil
      throw error
    }
  }

  private func exited(_ id: UUID) {
    guard consumers?.id == id else { return }
    let listener = consumers?.listener
    disconnect()
    listener?.exited()
  }

  private func disconnect() {
    guard let watch else { return }
    watch.cancel()
    self.watch = nil
    teardown = tap.disconnect()
    // A new tap can open after process exit, before the listener detaches.
    if output == nil, meter == nil, let listener = consumers?.listener {
      listener.releaseStatus = takeTeardown()
    }
    consumers?.setListener(nil)
    consumers?.setFile(nil)
    consumers?.setMeter(nil)
    meter?.publish()
    consumers = nil
  }

  // Report a failed release once.
  private func takeTeardown() -> OSStatus {
    defer { teardown = noErr }
    return teardown
  }

  @available(macOS 14.2, *)
  func start(_ pid: pid_t) throws {
    guard output == nil else { throw ModuleCallError.busy(resource: "recording") }
    try join(pid) { sink in
      output = try RecordingFile(sink.format)
      sink.setFile(output)
    }
    if Task.isCancelled {
      abandon()
      throw CancellationError()
    }
  }

  @available(macOS 14.2, *)
  func open(_ pid: pid_t) throws -> UUID {
    guard meter == nil else { throw ModuleCallError.busy(resource: "meter") }
    let opening = Meter()
    try join(pid) { sink in
      let flags = kAudioFormatFlagIsFloat | kAudioFormatFlagIsBigEndian
      guard sink.format.mFormatID == kAudioFormatLinearPCM,
        sink.format.mFormatFlags & flags == kAudioFormatFlagIsFloat | kAudioFormatFlagsNativeEndian,
        sink.format.mBitsPerChannel == 32
      else { throw refusal("Meter needs Float32 audio.") }
      meter = opening
      sink.setMeter(opening)
    }
    if Task.isCancelled {
      _ = try? close(opening.id)
      throw CancellationError()
    }
    return opening.id
  }

  @available(macOS 14.2, *)
  func listen(_ pid: pid_t, _ input: any ProcessListener) throws {
    try join(pid) { sink in
      guard sink.listener == nil else { throw ModuleCallError.busy(resource: "process speech") }
      try input.configure(sink.format)
      sink.setListener(input)
    }
  }

  func detach(_ input: any ProcessListener) throws {
    if consumers?.listener === input {
      if meter == nil && output == nil {
        disconnect()
      } else {
        consumers?.setListener(nil)
      }
    }
    defer { input.releaseStatus = noErr }
    try check(input.releaseStatus, "release process audio")
  }

  func read() -> ProcessAudioRead {
    guard let meter else { return ProcessAudioRead(peak: 0, state: "closed") }
    return ProcessAudioRead(peak: meter.take(), state: consumers == nil ? "process-exited" : "live")
  }

  func close(_ opening: UUID?) throws -> Bool {
    guard let current = meter, opening == nil || current.id == opening else { return false }
    meter = nil
    consumers?.setMeter(nil)
    if output == nil && consumers?.listener == nil {
      disconnect()
      try check(takeTeardown(), "release process audio")
    }
    return true
  }

  func abandon() {
    consumers?.setFile(nil)
    output = nil
    if meter == nil && consumers?.listener == nil { disconnect() }
  }

  func stop() throws -> Take {
    guard let file = output else { throw refusal("Start a process recording first.") }
    abandon()
    return try file.finish(teardown: takeTeardown())
  }

  func destroy() {
    closed = true
    disconnect()
    meter = nil
    output = nil
  }
}

protocol ProcessListener: AnyObject, Sendable {
  // Only the recorder actor reads and writes this status.
  var releaseStatus: OSStatus { get set }
  func configure(_ description: AudioStreamBasicDescription) throws
  func append(_ input: UnsafePointer<AudioBufferList>)
  func exited()
}

// The callback borrows the input only for this call. Reading a level never locks the file.
private final class Consumers: @unchecked Sendable {
  let pid: pid_t
  let id: UUID
  let format: AudioStreamBasicDescription
  private let reader = OSAllocatedUnfairLock<(any ProcessListener)?>(initialState: nil)
  var listener: (any ProcessListener)? { reader.withLock { $0 } }
  func setListener(_ value: (any ProcessListener)?) { reader.withLock { $0 = value } }

  private let file = OSAllocatedUnfairLock<RecordingFile?>(uncheckedState: nil)
  private let meter = OSAllocatedUnfairLock<Meter?>(uncheckedState: nil)

  init(pid: pid_t, id: UUID, format: AudioStreamBasicDescription) {
    self.pid = pid
    self.id = id
    self.format = format
  }

  func setFile(_ value: RecordingFile?) { file.withLockUnchecked { $0 = value } }
  func setMeter(_ value: Meter?) { meter.withLockUnchecked { $0 = value } }

  func append(_ input: UnsafePointer<AudioBufferList>) {
    _ = file.withLockIfAvailableUnchecked { $0?.append(input) }
    _ = meter.withLockIfAvailableUnchecked { $0?.append(input) }
    _ = reader.withLockIfAvailableUnchecked { $0?.append(input) }
  }
}

private final class Meter {
  let id = UUID()
  private let lock = NSLock()
  private var peak: Float = 0
  // Only the callback touches pending until the meter is detached.
  private var pending: Float = 0

  func append(_ input: UnsafePointer<AudioBufferList>) {
    let list = UnsafeMutableAudioBufferListPointer(UnsafeMutablePointer(mutating: input))
    var value = pending
    for buffer in list {
      guard let data = buffer.mData else { continue }
      let samples = data.assumingMemoryBound(to: Float.self)
      for i in 0..<(Int(buffer.mDataByteSize) / 4) where samples[i].isFinite {
        value = max(value, abs(samples[i]))
      }
    }
    pending = value
    publish()
  }

  func publish() {
    guard lock.try() else { return }
    peak = max(peak, pending)
    pending = 0
    lock.unlock()
  }

  func take() -> Double {
    lock.withLock {
      defer { peak = 0 }
      return Double(peak)
    }
  }
}

private protocol Tap {
  @available(macOS 14.2, *)
  func connect(_ pid: pid_t) throws -> AudioStreamBasicDescription
  func run(_ sink: Consumers) throws
  func disconnect() -> OSStatus
}

private final class ProcessTap: Tap {
  private var tap = AudioObjectID(kAudioObjectUnknown)
  private var device = AudioObjectID(kAudioObjectUnknown)
  private var callback: AudioDeviceIOProcID?

  @available(macOS 14.2, *)
  func connect(_ pid: pid_t) throws -> AudioStreamBasicDescription {
    var address = AudioObjectPropertyAddress(
      mSelector: kAudioHardwarePropertyTranslatePIDToProcessObject,
      mScope: kAudioObjectPropertyScopeGlobal, mElement: kAudioObjectPropertyElementMain)
    var process = AudioObjectID(kAudioObjectUnknown)
    var size = UInt32(MemoryLayout.size(ofValue: process))
    var selected = pid
    guard
      AudioObjectGetPropertyData(
        AudioObjectID(kAudioObjectSystemObject), &address, UInt32(MemoryLayout<pid_t>.size),
        &selected, &size, &process) == noErr, process != kAudioObjectUnknown
    else { throw refusal("Choose a running process that has opened audio.") }

    let description = ProcessRecorder.source(process)
    try check(
      AudioHardwareCreateProcessTap(description, &tap),
      "tap the selected process. Check System Audio Recording access")
    let settings: [String: Any] = [
      kAudioAggregateDeviceNameKey: description.name,
      kAudioAggregateDeviceUIDKey: UUID().uuidString,
      kAudioAggregateDeviceIsPrivateKey: true,
      kAudioAggregateDeviceTapAutoStartKey: true,
      kAudioAggregateDeviceTapListKey: [[kAudioSubTapUIDKey: description.uuid.uuidString]],
    ]
    try check(
      AudioHardwareCreateAggregateDevice(settings as CFDictionary, &device),
      "create a private recording device")
    var format = AudioStreamBasicDescription()
    size = UInt32(MemoryLayout.size(ofValue: format))
    address.mSelector = kAudioTapPropertyFormat
    try check(
      AudioObjectGetPropertyData(tap, &address, 0, nil, &size, &format),
      "read the tap format")
    return format
  }

  func run(_ sink: Consumers) throws {
    try check(
      AudioDeviceCreateIOProcIDWithBlock(&callback, device, nil) {
        @Sendable _, input, _, _, _ in sink.append(input)
      }, "connect the recorder")
    try check(
      AudioDeviceStart(device, callback), "start capture. Check System Audio Recording access")
  }

  func disconnect() -> OSStatus {
    var status = noErr
    if let callback {
      status = AudioDeviceStop(device, callback)
      let result = AudioDeviceDestroyIOProcID(device, callback)
      if status == noErr { status = result }
      self.callback = nil
    }
    if device != kAudioObjectUnknown {
      let result = AudioHardwareDestroyAggregateDevice(device)
      if status == noErr { status = result }
      device = AudioObjectID(kAudioObjectUnknown)
    }
    if #available(macOS 14.2, *), tap != kAudioObjectUnknown {
      let result = AudioHardwareDestroyProcessTap(tap)
      if status == noErr { status = result }
      tap = AudioObjectID(kAudioObjectUnknown)
    }
    return status
  }
}

// Detach under the file lock before finishing, even if Core Audio fails to disconnect.
private final class RecordingFile {
  let url = FileManager.default.temporaryDirectory.appendingPathComponent(
    UUID().uuidString + ".caf")
  private let stride: UInt32
  private var file: ExtAudioFileRef?
  private var status = noErr
  private var received = false
  private var saved = false

  init(_ format: AudioStreamBasicDescription) throws {
    guard format.mFormatID == kAudioFormatLinearPCM, format.mBytesPerFrame > 0 else {
      throw refusal("The tap did not supply PCM audio.")
    }
    stride = format.mBytesPerFrame
    var disk = format
    if disk.mFormatFlags & kAudioFormatFlagIsNonInterleaved != 0 {
      disk.mFormatFlags &= ~kAudioFormatFlagIsNonInterleaved
      disk.mBytesPerPacket *= disk.mChannelsPerFrame
      disk.mBytesPerFrame *= disk.mChannelsPerFrame
    }
    try check(
      ExtAudioFileCreateWithURL(url as CFURL, kAudioFileCAFType, &disk, nil, 0, &file),
      "create a recording")
    var client = format
    try check(
      ExtAudioFileSetProperty(
        file!, kExtAudioFileProperty_ClientDataFormat,
        UInt32(MemoryLayout.size(ofValue: format)), &client), "set the tap format")
    try check(ExtAudioFileWriteAsync(file!, 0, nil), "prepare the recording buffer")
  }

  func append(_ buffers: UnsafePointer<AudioBufferList>) {
    guard let file else { return }
    let list = UnsafeMutableAudioBufferListPointer(UnsafeMutablePointer(mutating: buffers))
    guard !list.isEmpty else { return }
    var frames = UInt32.max
    for buffer in list {
      guard buffer.mData != nil else { return }
      frames = min(frames, buffer.mDataByteSize / stride)
    }
    guard status == noErr, frames > 0 else { return }
    received = true
    status = ExtAudioFileWriteAsync(file, frames, buffers)
  }

  func finish(teardown: OSStatus) throws -> Take {
    try check(status, "write the recording")
    guard received else {
      throw refusal("No audio buffers arrived. Check the process and capture permission.")
    }
    let result = ExtAudioFileDispose(file!)
    file = nil
    try check(result, "finish the recording")
    saved = true
    return Take(url: url, teardown: teardown)
  }

  deinit {
    if let file { ExtAudioFileDispose(file) }
    if !saved { try? FileManager.default.removeItem(at: url) }
  }
}
