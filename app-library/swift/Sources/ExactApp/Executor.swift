// Per-library executor (TaskExecutor on macOS 15+/iOS 18+/non-Apple; SerialExecutor + TurnActor
// fallback on macOS 14 / iOS 16–17) and background thread helper (LLP 1279.000 D5).

import CExactLibrary
#if canImport(Darwin)
import Darwin
#elseif canImport(Glibc)
import Glibc
#elseif canImport(Android)
import Android
#elseif canImport(Musl)
import Musl
#endif

internal func currentThreadID() -> UInt64 {
  #if canImport(Darwin)
  var tid: UInt64 = 0
  pthread_threadid_np(nil, &tid)
  return tid
  #else
  return UInt64(UInt(bitPattern: pthread_self()))
  #endif
}

private struct AutoHoldEntry {
  var count: Int
  var pendingKeep: Bool
  var keptSent: Bool
}

/// Cross-thread state belonging to one open library. Nothing is shared across openings (P12).
internal final class SharedState: @unchecked Sendable {
  let host: exact_host
  private var mutex = pthread_mutex_t()
  private var released = pthread_cond_t()
  private var queue: [UnownedJob] = []
  private var turning = false
  private var closing = false
  private var closed = false
  private var activeTid: UInt64 = 0
  /// Live explicit `Kept` references per handle.
  private var held: [UInt64: Int] = [:]
  /// Live auto-kept `Table<Row>` references per handle.
  private var autoHeld: [UInt64: AutoHoldEntry] = [:]
  /// Auto-kept handles whose `EXACT_KEEP` was sent and awaiting `EXACT_KEPT`.
  private var pendingAutoKeeps: Set<UInt64> = []
  /// Handles whose last hold dropped after `EXACT_KEEP`, waiting for `EXACT_RELEASE`.
  private var free: [UInt64] = []

  init(host: exact_host) {
    self.host = host
    pthread_mutex_init(&mutex, nil)
    pthread_cond_init(&released, nil)
  }

  deinit {
    pthread_cond_destroy(&released)
    pthread_mutex_destroy(&mutex)
  }

  func wakeHost() {
    host.wake?(host.context, host.opening)
  }

  func enqueue(_ job: UnownedJob) {
    pthread_mutex_lock(&mutex)
    if closed {
      pthread_mutex_unlock(&mutex)
      return
    }
    queue.append(job)
    if closing {
      pthread_cond_broadcast(&released)
    }
    let shouldWake = !turning && !closing
    pthread_mutex_unlock(&mutex)
    if shouldWake {
      wakeHost()
    }
  }

  func prependJobs(_ jobs: ArraySlice<UnownedJob>) {
    guard !jobs.isEmpty else { return }
    pthread_mutex_lock(&mutex)
    if !closed {
      queue.insert(contentsOf: jobs, at: 0)
    }
    pthread_mutex_unlock(&mutex)
  }

  func beginTurn(tid: UInt64) {
    pthread_mutex_lock(&mutex)
    turning = true
    activeTid = tid
    pthread_mutex_unlock(&mutex)
  }

  func isOnTurnThread() -> Bool {
    let tid = currentThreadID()
    pthread_mutex_lock(&mutex)
    let matches = turning && activeTid == tid
    pthread_mutex_unlock(&mutex)
    return matches
  }

  func takeQueuedJobs() -> [UnownedJob] {
    pthread_mutex_lock(&mutex)
    if queue.isEmpty {
      pthread_mutex_unlock(&mutex)
      return []
    }
    let batch = queue
    queue.removeAll(keepingCapacity: true)
    pthread_mutex_unlock(&mutex)
    return batch
  }

  func drainFree(limit: Int) -> [UInt64] {
    guard limit > 0 else { return [] }
    pthread_mutex_lock(&mutex)
    if free.isEmpty {
      pthread_mutex_unlock(&mutex)
      return []
    }
    let count = min(free.count, limit)
    let taken = Array(free[0..<count])
    free.removeFirst(count)
    pthread_mutex_unlock(&mutex)
    return taken
  }

  /// Registers an incoming typed `Table<Row>` so it emits `EXACT_KEEP` only if still live at turn
  /// end, costing zero ABI messages when dropped within the same turn.
  func acquireAutoHold(handle: UInt64) {
    pthread_mutex_lock(&mutex)
    if var existing = autoHeld[handle] {
      existing.count += 1
      autoHeld[handle] = existing
    } else {
      autoHeld[handle] = AutoHoldEntry(count: 1, pendingKeep: true, keptSent: false)
    }
    pthread_mutex_unlock(&mutex)
  }

  func releaseAutoHold(handle: UInt64) {
    pthread_mutex_lock(&mutex)
    guard var existing = autoHeld[handle] else {
      pthread_mutex_unlock(&mutex)
      return
    }
    existing.count -= 1
    if existing.count == 0 {
      autoHeld.removeValue(forKey: handle)
      let emitRelease = existing.keptSent && held[handle] == nil
      if emitRelease {
        free.append(handle)
      }
      pthread_cond_broadcast(&released)
      let shouldWake = emitRelease && !turning && !closing && !closed
      pthread_mutex_unlock(&mutex)
      if shouldWake {
        wakeHost()
      }
    } else {
      autoHeld[handle] = existing
      pthread_mutex_unlock(&mutex)
    }
  }

  /// Collects handles that arrived in this turn and are still live as typed `Table<Row>` values.
  func takeAutoKeeps() -> [UInt64] {
    pthread_mutex_lock(&mutex)
    var out: [UInt64] = []
    for (handle, var entry) in autoHeld where entry.pendingKeep {
      entry.pendingKeep = false
      entry.keptSent = true
      autoHeld[handle] = entry
      pendingAutoKeeps.insert(handle)
      out.append(handle)
    }
    pthread_mutex_unlock(&mutex)
    return out
  }

  /// Consumes one `EXACT_KEPT` acknowledgment for an auto-kept typed `Table<Row>`.
  func consumeAutoKeepAck(handle: UInt64) -> Bool {
    pthread_mutex_lock(&mutex)
    let existed = pendingAutoKeeps.remove(handle) != nil
    pthread_mutex_unlock(&mutex)
    return existed
  }

  /// Ends the turn and returns whether queued jobs or pending releases need another turn.
  func endTurn() -> Bool {
    pthread_mutex_lock(&mutex)
    turning = false
    activeTid = 0
    let hasWork = !queue.isEmpty || !free.isEmpty
    pthread_mutex_unlock(&mutex)
    return hasWork
  }

  func beginClosing() {
    pthread_mutex_lock(&mutex)
    closing = true
    turning = false
    activeTid = 0
    pthread_mutex_unlock(&mutex)
  }

  func markClosed() {
    pthread_mutex_lock(&mutex)
    closing = false
    closed = true
    queue.removeAll()
    pendingAutoKeeps.removeAll()
    pthread_mutex_unlock(&mutex)
  }

  func addHolds(handle: UInt64, count: Int) {
    guard count > 0 else { return }
    pthread_mutex_lock(&mutex)
    held[handle, default: 0] += count
    pthread_mutex_unlock(&mutex)
  }

  func releaseHold(handle: UInt64) {
    pthread_mutex_lock(&mutex)
    guard let current = held[handle] else {
      pthread_mutex_unlock(&mutex)
      return
    }
    let next = current - 1
    if next == 0 {
      held.removeValue(forKey: handle)
      let emitRelease = autoHeld[handle] == nil
      if emitRelease {
        free.append(handle)
      }
      pthread_cond_broadcast(&released)
      let shouldWake = emitRelease && !turning && !closing && !closed
      pthread_mutex_unlock(&mutex)
      if shouldWake {
        wakeHost()
      }
    } else {
      held[handle] = next
      pthread_mutex_unlock(&mutex)
    }
  }

  func waitForAllHoldsReleased(drain: ([UnownedJob]) -> Void) {
    while true {
      pthread_mutex_lock(&mutex)
      while (!held.isEmpty || !autoHeld.isEmpty) && queue.isEmpty {
        pthread_cond_wait(&released, &mutex)
      }
      if held.isEmpty && autoHeld.isEmpty {
        pthread_mutex_unlock(&mutex)
        return
      }
      let batch = queue
      queue.removeAll(keepingCapacity: true)
      pthread_mutex_unlock(&mutex)
      drain(batch)
      sched_yield()
    }
  }
}

/// Holds one reference to a raw table that Exact keeps. When the last `Hold` for a handle drops,
/// `SharedState` schedules one `EXACT_RELEASE`.
internal final class Hold: @unchecked Sendable {
  private let shared: SharedState
  let handle: UInt64
  let data: UnsafePointer<UInt8>?
  let length: Int

  init(shared: SharedState, handle: UInt64, bytes: exact_bytes) {
    self.shared = shared
    self.handle = handle
    self.data = bytes.data
    self.length = bytes.length
  }

  deinit {
    shared.releaseHold(handle: handle)
  }
}

/// Preferred TaskExecutor used on macOS 15+, iOS 18+, watchOS 11+, and non-Apple Swift 6 hosts.
/// Runs every job and structured child task (`withThrowingTaskGroup`) strictly on Exact's turn
/// thread with zero global-pool hops.
@available(macOS 15.0, iOS 18.0, watchOS 11.0, tvOS 18.0, *)
internal final class LibraryTaskExecutor: TaskExecutor, @unchecked Sendable {
  let shared: SharedState

  init(shared: SharedState) {
    self.shared = shared
  }

  func enqueue(_ job: consuming ExecutorJob) {
    shared.enqueue(UnownedJob(job))
  }

  func asUnownedTaskExecutor() -> UnownedTaskExecutor {
    UnownedTaskExecutor(ordinary: self)
  }

  @discardableResult
  func drain(maxWaves: Int, shouldStop: () -> Bool) -> Int {
    let unowned = asUnownedTaskExecutor()
    var ran = 0
    for _ in 0..<maxWaves {
      if shouldStop() { return ran }
      let batch = shared.takeQueuedJobs()
      if batch.isEmpty { return ran }
      for index in batch.indices {
        if shouldStop() {
          shared.prependJobs(batch[index...])
          return ran
        }
        ran += 1
        batch[index].runSynchronously(on: unowned)
      }
    }
    return ran
  }
}

/// SerialExecutor fallback used on macOS 14 and iOS 16–17 where `TaskExecutor` is unavailable in
/// the OS `libswift_Concurrency.dylib`. Combined with `NonisolatedNonsendingByDefault`, all
/// `App` methods run serially on Exact's turn thread.
internal final class LibrarySerialExecutor: SerialExecutor, @unchecked Sendable {
  let shared: SharedState

  init(shared: SharedState) {
    self.shared = shared
  }

  func enqueue(_ job: UnownedJob) {
    shared.enqueue(job)
  }

  func asUnownedSerialExecutor() -> UnownedSerialExecutor {
    UnownedSerialExecutor(ordinary: self)
  }

  func checkIsolated() {
    precondition(shared.isOnTurnThread(), "TurnActor accessed off Exact's turn thread")
  }

  @discardableResult
  func drain(maxWaves: Int, shouldStop: () -> Bool) -> Int {
    let unowned = asUnownedSerialExecutor()
    var ran = 0
    for _ in 0..<maxWaves {
      if shouldStop() { return ran }
      let batch = shared.takeQueuedJobs()
      if batch.isEmpty { return ran }
      for index in batch.indices {
        if shouldStop() {
          shared.prependJobs(batch[index...])
          return ran
        }
        ran += 1
        batch[index].runSynchronously(on: unowned)
      }
    }
    return ran
  }
}

/// Actor bound to `LibrarySerialExecutor` for macOS 14 / iOS 16–17.
internal actor TurnActor {
  private let executor: LibrarySerialExecutor
  private unowned let runtime: Runtime

  init(executor: LibrarySerialExecutor, runtime: Runtime) {
    self.executor = executor
    self.runtime = runtime
  }

  nonisolated var unownedExecutor: UnownedSerialExecutor {
    executor.asUnownedSerialExecutor()
  }

  func startCallTask(
    id: UInt64,
    app: AppBox,
    source: String,
    args: [Value],
    tables: [RawTable]
  ) -> Task<Void, Never> {
    let runtime = self.runtime
    return CurrentContext.$runtime.withValue(runtime) {
      CurrentContext.$callID.withValue(id) {
        Task {
          await self.runCall(id: id, app: app, source: source, args: args, tables: tables)
        }
      }
    }
  }

  func startSpawnedTask(sid: UInt64, box: SpawnBox) -> Task<Void, Never> {
    let runtime = self.runtime
    return CurrentContext.$runtime.withValue(runtime) {
      CurrentContext.$callID.withValue(UInt64(EXACT_SESSION)) {
        Task {
          await self.runSpawned(sid: sid, box: box)
        }
      }
    }
  }

  private func runCall(
    id: UInt64,
    app: AppBox,
    source: String,
    args: [Value],
    tables: [RawTable]
  ) async {
    await runtime.runCall(id: id, app: app, source: source, args: args, tables: tables)
  }

  private func runSpawned(sid: UInt64, box: SpawnBox) async {
    await runtime.runSpawned(sid: sid, box: box)
  }

  func send(
    method: String,
    url: String,
    headers: [HTTP.Header],
    body: [UInt8]?,
    timeout: HTTP.Timeout
  ) async throws -> HTTP.Reply {
    try await runtime.send(
      method: method, url: url, headers: headers, body: body, timeout: timeout)
  }
}

/// Unified executor facade dispatching to `LibraryTaskExecutor` on macOS 15+/iOS 18+ and
/// `LibrarySerialExecutor` on macOS 14 / iOS 16–17.
internal final class ExecutorDriver: @unchecked Sendable {
  let shared: SharedState
  private let taskExecStorage: AnyObject?
  let serialExec: LibrarySerialExecutor?

  init(shared: SharedState, forceSerial: Bool = false) {
    self.shared = shared
    if !forceSerial, #available(macOS 15.0, iOS 18.0, watchOS 11.0, tvOS 18.0, *) {
      self.taskExecStorage = LibraryTaskExecutor(shared: shared)
      self.serialExec = nil
    } else {
      self.taskExecStorage = nil
      self.serialExec = LibrarySerialExecutor(shared: shared)
    }
  }

  @available(macOS 15.0, iOS 18.0, watchOS 11.0, tvOS 18.0, *)
  var taskExecutor: LibraryTaskExecutor? {
    taskExecStorage as? LibraryTaskExecutor
  }

  @discardableResult
  func drain(maxWaves: Int, shouldStop: () -> Bool) -> Int {
    if #available(macOS 15.0, iOS 18.0, watchOS 11.0, tvOS 18.0, *),
      let taskExec = taskExecutor
    {
      return taskExec.drain(maxWaves: maxWaves, shouldStop: shouldStop)
    }
    return serialExec?.drain(maxWaves: maxWaves, shouldStop: shouldStop) ?? 0
  }

  func runBatch(_ batch: [UnownedJob]) {
    if #available(macOS 15.0, iOS 18.0, watchOS 11.0, tvOS 18.0, *),
      let taskExec = taskExecutor
    {
      let unowned = taskExec.asUnownedTaskExecutor()
      for job in batch {
        job.runSynchronously(on: unowned)
      }
      return
    }
    if let serialExec {
      let unowned = serialExec.asUnownedSerialExecutor()
      for job in batch {
        job.runSynchronously(on: unowned)
      }
    }
  }
}

/// Bridges an asynchronous result or cancellation onto a `CheckedContinuation`, ensuring the
/// continuation is resumed at most once even if cancellation races with completion across threads.
internal final class Waiter<T: Sendable>: @unchecked Sendable {
  private var mutex = pthread_mutex_t()
  private var continuation: CheckedContinuation<T, any Error>?
  private var resolved: Result<T, any Error>?

  init() {
    pthread_mutex_init(&mutex, nil)
  }

  deinit {
    pthread_mutex_destroy(&mutex)
  }

  func wait() async throws -> T {
    try await withTaskCancellationHandler {
      try await withCheckedThrowingContinuation { continuation in
        pthread_mutex_lock(&mutex)
        if let resolved {
          pthread_mutex_unlock(&mutex)
          continuation.resume(with: resolved)
        } else {
          self.continuation = continuation
          pthread_mutex_unlock(&mutex)
        }
      }
    } onCancel: {
      self.resolve(.failure(CancellationError()))
    }
  }

  @discardableResult
  func resolve(_ result: Result<T, any Error>) -> Bool {
    pthread_mutex_lock(&mutex)
    if resolved != nil {
      pthread_mutex_unlock(&mutex)
      return false
    }
    resolved = result
    let continuation = self.continuation
    self.continuation = nil
    pthread_mutex_unlock(&mutex)
    continuation?.resume(with: result)
    return true
  }
}

/// Tracks one POSIX thread started by `ExactApp.thread` so the library joins it before closing.
internal final class TrackedThread: @unchecked Sendable {
  private var mutex = pthread_mutex_t()
  private var finished = false
  private var runBody: (@Sendable () -> (@Sendable () -> Void))?
  var handle: pthread_t?

  init(_ body: @escaping @Sendable () -> (@Sendable () -> Void)) {
    self.runBody = body
    pthread_mutex_init(&mutex, nil)
  }

  deinit {
    pthread_mutex_destroy(&mutex)
  }

  private func takeAndRun() -> (@Sendable () -> Void)? {
    let body = runBody
    runBody = nil
    return body?()
  }

  func execute() {
    // Destroy `runBody` and everything `work` captured (such as `Kept`) and mark `finished`
    // before resolving the waiter so the woken turn reaps the thread and releases the hold at once.
    let notify = takeAndRun()
    pthread_mutex_lock(&mutex)
    finished = true
    pthread_mutex_unlock(&mutex)
    notify?()
  }

  var isFinished: Bool {
    pthread_mutex_lock(&mutex)
    let value = finished
    pthread_mutex_unlock(&mutex)
    return value
  }
}

#if canImport(Darwin)
private let threadEntry: @convention(c) (UnsafeMutableRawPointer) -> UnsafeMutableRawPointer? = {
  raw in
  let tracked = Unmanaged<TrackedThread>.fromOpaque(raw).takeRetainedValue()
  tracked.execute()
  return nil
}
#else
private let threadEntry: @convention(c) (UnsafeMutableRawPointer?) -> UnsafeMutableRawPointer? = {
  raw in
  guard let raw else { return nil }
  let tracked = Unmanaged<TrackedThread>.fromOpaque(raw).takeRetainedValue()
  tracked.execute()
  return nil
}
#endif

/// Runs `work` on a new OS thread and returns its result on the library's turn thread.
/// The library waits for all threads started through this function before `close` returns.
public func thread<T: Sendable>(
  _ work: @escaping @Sendable () throws -> T
) async throws -> T {
  guard let runtime = currentRuntimeOnTurnThread() else {
    throw ExactError.code(
      "E_CONTEXT", "only the code of a source can do this, on the library's thread")
  }
  let waiter = Waiter<T>()
  let tracked = TrackedThread {
    let outcome: Result<T, any Error>
    do {
      outcome = .success(try work())
    } catch let error as ExactError {
      outcome = .failure(error)
    } catch {
      outcome = .failure(ExactError.code("E_PANIC", String(describing: error)))
    }
    return { waiter.resolve(outcome) }
  }
  #if canImport(Darwin)
  var handle: pthread_t?
  #else
  var handle = pthread_t()
  #endif
  let raw = Unmanaged.passRetained(tracked).toOpaque()
  let status = pthread_create(&handle, nil, threadEntry, raw)
  if status != 0 {
    Unmanaged<TrackedThread>.fromOpaque(raw).release()
    throw ExactError.code("E_THREAD", "pthread_create failed with code \(status)")
  }
  tracked.handle = handle
  runtime.registerThread(tracked)
  return try await waiter.wait()
}
