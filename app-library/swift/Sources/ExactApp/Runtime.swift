// Open library session, turn loop, batching with `EXACT_AGAIN`, and `close` (LLP 1279 D1,
// LLP 1279.000 D3, D5).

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

/// Maximum job waves per `exact_turn`, bounding a task that yields forever while letting normal
/// calls with multiple structured hops settle in one turn.
private let maxWavesPerTurn = 16

/// Maximum drain turns in `close` for tasks that ignore cancellation.
private let maxCloseTurns = 64

/// Task-local context binding a running task to its open library and call id.
internal enum CurrentContext {
  @TaskLocal static var runtime: Runtime?
  @TaskLocal static var callID: UInt64 = 0
}

internal func currentRuntimeOnTurnThread() -> Runtime? {
  guard let runtime = CurrentContext.runtime, runtime.shared.isOnTurnThread() else {
    return nil
  }
  return runtime
}

/// Maximum records emitted per batch before continuing in the next turn with `EXACT_AGAIN`.
private let maxRecordsPerBatch = 4_096

/// An outgoing answer, failure, table handoff, HTTP send, or host service op waiting for a batch.
private struct WorkItem {
  enum Payload {
    case record([Value])
    case answerTable(SlabBox)
    case answerHandle(UInt64, Kept?, ExactHoldBox?)
    case platformMain(PendingMainClosure)
  }

  let call: UInt64
  let request: UInt64?
  var payload: Payload
  let body: [UInt8]?
  let timeout: HTTP.Timeout?
  let viewIndex: Int?
}

private enum OutView {
  case body([UInt8])
  case ownedTable(SlabBox)
}

/// O(1) amortized FIFO deque with front push-back for batch overflow.
private struct WorkQueue {
  private var front: [WorkItem] = []
  private var back: [WorkItem] = []
  private var backHead = 0

  mutating func pushBack(_ item: WorkItem) {
    back.append(item)
  }

  mutating func pushFront(_ item: WorkItem) {
    front.append(item)
  }

  mutating func popFront() -> WorkItem? {
    if let item = front.popLast() {
      return item
    }
    guard backHead < back.count else { return nil }
    let item = back[backHead]
    backHead += 1
    if backHead == back.count {
      back.removeAll(keepingCapacity: true)
      backHead = 0
    } else if backHead > 64 && backHead * 2 >= back.count {
      back.removeFirst(backHead)
      backHead = 0
    }
    return item
  }

  mutating func removeAll(where shouldRemove: (WorkItem) -> Bool) {
    front.removeAll(where: shouldRemove)
    if backHead > 0 {
      back.removeFirst(backHead)
      backHead = 0
    }
    back.removeAll(where: shouldRemove)
  }

  mutating func removeAll() {
    front.removeAll()
    back.removeAll()
    backHead = 0
  }
}

/// Pins C buffers returned from `exact_turn` until `exact_release` or `exact_close`.
private final class OutBuffer {
  private var recordsData: UnsafeMutablePointer<UInt8>?
  private var recordsCapacity = 0
  private var viewsData: UnsafeMutablePointer<exact_view>?
  private var viewsCapacity = 0
  private var bodies: [UnsafeMutableBufferPointer<UInt8>] = []

  deinit {
    freeAll()
  }

  func prepare(records: [UInt8], views inputViews: [OutView]) -> exact_batch {
    releaseBodies()

    if records.count > recordsCapacity {
      recordsData?.deallocate()
      let newCap = max(records.count, 256)
      recordsData = UnsafeMutablePointer<UInt8>.allocate(capacity: newCap)
      recordsCapacity = newCap
    }
    if !records.isEmpty, let dest = recordsData {
      records.withUnsafeBytes { src in
        if let base = src.baseAddress {
          UnsafeMutableRawPointer(dest).copyMemory(from: base, byteCount: records.count)
        }
      }
    }

    if inputViews.count > viewsCapacity {
      viewsData?.deallocate()
      let newCap = max(inputViews.count, 8)
      viewsData = UnsafeMutablePointer<exact_view>.allocate(capacity: newCap)
      viewsCapacity = newCap
    }

    if !inputViews.isEmpty, let viewsPtr = viewsData {
      bodies.reserveCapacity(inputViews.count)
      for (index, item) in inputViews.enumerated() {
        switch item {
        case .body(let body):
          if body.isEmpty {
            viewsPtr[index] = exact_view(handle: 0, bytes: exact_bytes(data: nil, length: 0))
          } else {
            let buf = UnsafeMutableBufferPointer<UInt8>.allocate(capacity: body.count)
            _ = buf.initialize(from: body)
            bodies.append(buf)
            viewsPtr[index] = exact_view(
              handle: 0,
              bytes: exact_bytes(data: UnsafePointer(buf.baseAddress), length: body.count)
            )
          }
        case .ownedTable(let box):
          let handle = UInt64(UInt(bitPattern: Unmanaged.passRetained(box).toOpaque()))
          viewsPtr[index] = exact_view(
            handle: handle,
            bytes: exact_bytes(data: box.data, length: box.length)
          )
        }
      }
    }

    return exact_batch(
      records: exact_bytes(
        data: records.isEmpty ? nil : UnsafePointer(recordsData),
        length: records.count
      ),
      views: inputViews.isEmpty ? nil : UnsafePointer(viewsData),
      view_count: inputViews.count
    )
  }

  func release() {
    releaseBodies()
    // Shrink huge buffers so a single multi-megabyte batch does not stay resident.
    if recordsCapacity > 65_536 {
      recordsData?.deallocate()
      recordsData = nil
      recordsCapacity = 0
    }
    if viewsCapacity > 64 {
      viewsData?.deallocate()
      viewsData = nil
      viewsCapacity = 0
    }
  }

  func freeAll() {
    releaseBodies()
    recordsData?.deallocate()
    recordsData = nil
    recordsCapacity = 0
    viewsData?.deallocate()
    viewsData = nil
    viewsCapacity = 0
  }

  private func releaseBodies() {
    for body in bodies {
      body.deallocate()
    }
    bodies.removeAll(keepingCapacity: true)
  }
}

internal struct SpawnBox: @unchecked Sendable {
  let run: () async -> Void
}

/// Safe wrapper for passing `any App` into call tasks that strictly execute on the single turn
/// thread owned by this library's executor.
internal struct AppBox: @unchecked Sendable {
  let app: any App
}

private struct ReplyEntry {
  let call: UInt64
  let waiter: Waiter<HTTP.Reply>
}

private struct KeepEntry {
  let bytes: exact_bytes
  var waiters: [Waiter<Kept>]
}

/// Turn-thread runtime state of one open library.
internal final class Runtime: @unchecked Sendable {
  let shared: SharedState
  let executor: ExecutorDriver
  var serialActor: TurnActor?

  var turn: UInt64 = 0
  var afterFailure = false
  var lastTurnJobCount = 0
  var reopenRequested = false
  var turnFailed = false

  fileprivate var calls: [UInt64: Task<Void, Never>] = [:]
  fileprivate var spawned: [UInt64: Task<Void, Never>] = [:]
  fileprivate var nextSpawned: UInt64 = 0
  fileprivate var work = WorkQueue()
  fileprivate var keeps: [UInt64] = []
  fileprivate var nextRequest: UInt64 = 0
  fileprivate var replies: [UInt64: ReplyEntry] = [:]
  fileprivate var keeping: [UInt64: KeepEntry] = [:]
  fileprivate var threads: [TrackedThread] = []
  var wallSecs: UInt64 = 0
  var wallNanos: UInt32 = 0
  var monoSecs: UInt64 = 0
  var monoNanos: UInt32 = 0
  var random = ChaChaRandom()
  fileprivate var nextTimer: UInt64 = 0
  fileprivate var timers: [UInt64: (call: UInt64, waiter: Waiter<Void>)] = [:]
  var lifeState: LifeState = .foreground
  fileprivate var lifeQueue: [LifeEvent] = []
  fileprivate var lifeWaiters: [Waiter<LifeEvent>] = []
  fileprivate var lifeTaskWaiters: [UInt64: (call: UInt64, waiter: Waiter<LifeTaskInfo>)] = [:]
  fileprivate var secretWaiters: [UInt64: (call: UInt64, waiter: Waiter<ServiceDataReply>)] = [:]
  fileprivate var fileWaiters: [UInt64: (call: UInt64, waiter: Waiter<ServiceDataReply>)] = [:]
  fileprivate var bgWaiters: [UInt64: (call: UInt64, waiter: Waiter<Value>)] = [:]
  fileprivate var platformMainWaiters: [UInt64: (call: UInt64, waiter: Waiter<Void>)] = [:]

  var opening: UInt64 {
    shared.host.opening
  }

  init(host: exact_host, forceSerial: Bool = false) {
    let shared = SharedState(host: host)
    let driver = ExecutorDriver(shared: shared, forceSerial: forceSerial)
    self.shared = shared
    self.executor = driver
    if let serial = driver.serialExec {
      self.serialActor = TurnActor(executor: serial, runtime: self)
    }
  }

  func requestReopen() {
    reopenRequested = true
  }

  func registerThread(_ tracked: TrackedThread) {
    threads.append(tracked)
  }

  func reapFinishedThreads() {
    var index = 0
    while index < threads.count {
      if threads[index].isFinished {
        let tracked = threads.remove(at: index)
        if let handle = tracked.handle {
          pthread_join(handle, nil)
        }
      } else {
        index += 1
      }
    }
  }

  func joinAllThreads() {
    let all = threads
    threads.removeAll()
    for tracked in all {
      if let handle = tracked.handle {
        pthread_join(handle, nil)
      }
    }
  }

  func send(
    method: String,
    url: String,
    headers: [HTTP.Header],
    body: [UInt8]?,
    timeout: HTTP.Timeout
  ) async throws -> HTTP.Reply {
    let call = CurrentContext.callID
    if call != UInt64(EXACT_SESSION) {
      guard calls[call] != nil else {
        throw ExactError.code("E_NETWORK", "the call that sent it was dropped")
      }
    }
    nextRequest += 1
    let number = nextRequest
    let waiter = Waiter<HTTP.Reply>()
    replies[number] = ReplyEntry(call: call, waiter: waiter)
    let encodedHeaders = Value.list(headers.map { .list([.text($0.name), .text($0.value)]) })
    work.pushBack(
      WorkItem(
        call: call,
        request: number,
        payload: .record([
          .number(Double(EXACT_SEND)),
          .number(Double(call)),
          .number(Double(number)),
          .text(method),
          .text(url),
          encodedHeaders,
        ]),
        body: body,
        timeout: timeout,
        viewIndex: nil
      )
    )
    return try await waiter.wait()
  }

  func updateClock(
    wallSecs: UInt64, wallNanos: UInt32, monoSecs: UInt64, monoNanos: UInt32, entropy: [UInt32]
  ) {
    self.wallSecs = wallSecs
    self.wallNanos = wallNanos
    self.monoSecs = monoSecs
    self.monoNanos = monoNanos
    random.reseed(entropy)
  }

  func sleep(seconds: UInt64, nanos: UInt32) async throws {
    let call = CurrentContext.callID
    nextTimer += 1
    let id = nextTimer
    let waiter = Waiter<Void>()
    timers[id] = (call: call, waiter: waiter)
    work.pushBack(
      WorkItem(
        call: call,
        request: nil,
        payload: .record([
          .number(Double(EXACT_TIMER_SET)),
          .number(Double(call)),
          .number(Double(id)),
          .number(Double(seconds)),
          .number(Double(nanos)),
        ]),
        body: nil,
        timeout: nil,
        viewIndex: nil
      )
    )
    try await waiter.wait()
  }

  func nextLifeEvent() async throws -> LifeEvent {
    if !lifeQueue.isEmpty {
      return lifeQueue.removeFirst()
    }
    let waiter = Waiter<LifeEvent>()
    lifeWaiters.append(waiter)
    return try await waiter.wait()
  }

  func beginLifeTask(name: String) async throws -> LifeTaskInfo {
    let call = CurrentContext.callID
    nextRequest += 1
    let number = nextRequest
    let waiter = Waiter<LifeTaskInfo>()
    lifeTaskWaiters[number] = (call: call, waiter: waiter)
    work.pushBack(
      WorkItem(
        call: call,
        request: number,
        payload: .record([
          .number(Double(EXACT_LIFE_BEGIN_TASK)),
          .number(Double(call)),
          .number(Double(number)),
          .text(name),
        ]),
        body: nil,
        timeout: nil,
        viewIndex: nil
      )
    )
    return try await waiter.wait()
  }

  func endLifeTask(_ taskId: UInt64) {
    work.pushBack(
      WorkItem(
        call: UInt64(EXACT_SESSION),
        request: nil,
        payload: .record([
          .number(Double(EXACT_LIFE_END_TASK)),
          .number(Double(taskId)),
        ]),
        body: nil,
        timeout: nil,
        viewIndex: nil
      )
    )
  }

  func secretOp(action: UInt8, key: String, data: [UInt8]?, options: Value) async throws
    -> ServiceDataReply
  {
    let call = CurrentContext.callID
    nextRequest += 1
    let number = nextRequest
    let waiter = Waiter<ServiceDataReply>()
    secretWaiters[number] = (call: call, waiter: waiter)
    work.pushBack(
      WorkItem(
        call: call,
        request: number,
        payload: .record([
          .number(Double(EXACT_SECRET)),
          .number(Double(call)),
          .number(Double(number)),
          .number(Double(action)),
          .text(key),
          .option(nil),
          options,
        ]),
        body: data,
        timeout: nil,
        viewIndex: 5
      )
    )
    return try await waiter.wait()
  }

  func fileOp(action: UInt8, arg: String, data: [UInt8]?, extra: Value) async throws
    -> ServiceDataReply
  {
    let call = CurrentContext.callID
    nextRequest += 1
    let number = nextRequest
    let waiter = Waiter<ServiceDataReply>()
    fileWaiters[number] = (call: call, waiter: waiter)
    work.pushBack(
      WorkItem(
        call: call,
        request: number,
        payload: .record([
          .number(Double(EXACT_FILE)),
          .number(Double(call)),
          .number(Double(number)),
          .number(Double(action)),
          .text(arg),
          .option(nil),
          extra,
        ]),
        body: data,
        timeout: nil,
        viewIndex: 5
      )
    )
    return try await waiter.wait()
  }

  func bgOp(action: UInt8, taskId: String, extra: Value) async throws -> Value {
    let call = CurrentContext.callID
    nextRequest += 1
    let number = nextRequest
    let waiter = Waiter<Value>()
    bgWaiters[number] = (call: call, waiter: waiter)
    work.pushBack(
      WorkItem(
        call: call,
        request: number,
        payload: .record([
          .number(Double(EXACT_BG)),
          .number(Double(call)),
          .number(Double(number)),
          .number(Double(action)),
          .text(taskId),
          extra,
        ]),
        body: nil,
        timeout: nil,
        viewIndex: nil
      )
    )
    return try await waiter.wait()
  }

  func platformMain(_ closure: PendingMainClosure) async throws {
    let call = CurrentContext.callID
    nextRequest += 1
    let number = nextRequest
    let waiter = Waiter<Void>()
    platformMainWaiters[number] = (call: call, waiter: waiter)
    work.pushBack(
      WorkItem(
        call: call,
        request: number,
        payload: .platformMain(closure),
        body: nil,
        timeout: nil,
        viewIndex: nil
      )
    )
    try await waiter.wait()
  }

  func keep(handle: UInt64, bytes: exact_bytes) async throws -> Kept {
    let waiter = Waiter<Kept>()
    if keeping[handle] != nil {
      keeping[handle]?.waiters.append(waiter)
    } else {
      keeps.append(handle)
      keeping[handle] = KeepEntry(bytes: bytes, waiters: [waiter])
    }
    return try await waiter.wait()
  }

  fileprivate func refuse(
    call: UInt64,
    request: UInt64?,
    code: String = "E_TOO_LARGE",
    why: String = "it is larger than Exact takes from a library at once"
  ) {
    if let request {
      let err = ExactError.code(code, why)
      if replies[request] != nil {
        reply(request: request, result: .failure(ExactError.code("E_NETWORK", why)))
      } else if let entry = lifeTaskWaiters.removeValue(forKey: request) {
        entry.waiter.resolve(.failure(err))
      } else if let entry = secretWaiters.removeValue(forKey: request) {
        entry.waiter.resolve(.failure(err))
      } else if let entry = fileWaiters.removeValue(forKey: request) {
        entry.waiter.resolve(.failure(err))
      } else if let entry = bgWaiters.removeValue(forKey: request) {
        entry.waiter.resolve(.failure(err))
      } else if let entry = platformMainWaiters.removeValue(forKey: request) {
        entry.waiter.resolve(.failure(err))
      }
    } else {
      work.pushFront(
        WorkItem(
          call: call,
          request: nil,
          payload: .record([
            .number(Double(EXACT_FAIL)),
            .number(Double(call)),
            .text(code),
            .text(why),
          ]),
          body: nil,
          timeout: nil,
          viewIndex: nil
        )
      )
    }
  }

  fileprivate func reply(request: UInt64, result: Result<HTTP.Reply, any Error>) {
    if let entry = replies.removeValue(forKey: request) {
      entry.waiter.resolve(result)
    }
  }

  func startSpawned(_ body: @escaping () async -> Void) {
    nextSpawned += 1
    let sid = nextSpawned
    let runtime = self
    let driver = self.executor
    let box = SpawnBox(run: body)
    let task: Task<Void, Never>
    if #available(macOS 15.0, iOS 18.0, watchOS 11.0, tvOS 18.0, *),
      let taskExec = driver.taskExecutor
    {
      task = CurrentContext.$runtime.withValue(runtime) {
        CurrentContext.$callID.withValue(UInt64(EXACT_SESSION)) {
          Task(executorPreference: taskExec) {
            _ = driver
            await runtime.runSpawned(sid: sid, box: box)
          }
        }
      }
    } else {
      let actor = runtime.serialActor!
      task = actor.assumeIsolated { $0.startSpawnedTask(sid: sid, box: box) }
    }
    spawned[sid] = task
  }

  internal func runSpawned(sid: UInt64, box: SpawnBox) async {
    defer { spawned.removeValue(forKey: sid) }
    guard !Task.isCancelled else { return }
    await box.run()
  }

  fileprivate func startCall(
    id: UInt64,
    app: AppBox,
    source: String,
    args: [Value],
    tables: [RawTable]
  ) {
    let runtime = self
    let driver = self.executor
    let task: Task<Void, Never>
    if #available(macOS 15.0, iOS 18.0, watchOS 11.0, tvOS 18.0, *),
      let taskExec = driver.taskExecutor
    {
      task = CurrentContext.$runtime.withValue(runtime) {
        CurrentContext.$callID.withValue(id) {
          Task(executorPreference: taskExec) {
            _ = driver
            await runtime.runCall(
              id: id,
              app: app,
              source: source,
              args: args,
              tables: tables
            )
          }
        }
      }
    } else {
      let actor = runtime.serialActor!
      task = actor.assumeIsolated {
        $0.startCallTask(
          id: id,
          app: app,
          source: source,
          args: args,
          tables: tables
        )
      }
    }
    calls[id] = task
  }

  internal func runCall(
    id: UInt64,
    app: AppBox,
    source: String,
    args: [Value],
    tables: [RawTable]
  ) async {
    defer {
      calls.removeValue(forKey: id)
    }
    guard calls[id] != nil && !Task.isCancelled else { return }
    do {
      let value = try await app.app.call(source: source, args: args, tables: tables)
      guard calls[id] != nil else { return }
      let payload: WorkItem.Payload
      switch value {
      case .table(let bytes):
        payload = .answerTable(SlabBox(copying: bytes))
      case .slabBox(let box):
        payload = .answerTable(box)
      case .tableHandle(let handle):
        payload = .answerHandle(handle, nil, nil)
      case .keptTable(let kept):
        payload = .answerHandle(kept.handle, kept, nil)
      case .exactHold(let hold):
        payload = .answerHandle(hold.handle, nil, hold)
      default:
        payload = .record([
          .number(Double(EXACT_ANSWER)),
          .number(Double(id)),
          value,
        ])
      }
      work.pushBack(
        WorkItem(
          call: id,
          request: nil,
          payload: payload,
          body: nil,
          timeout: nil,
          viewIndex: nil
        )
      )
    } catch let error as ExactError {
      guard calls[id] != nil else { return }
      work.pushBack(
        WorkItem(
          call: id,
          request: nil,
          payload: .record([
            .number(Double(EXACT_FAIL)),
            .number(Double(id)),
            .text(error.code),
            .text(error.message),
          ]),
          body: nil,
          timeout: nil,
          viewIndex: nil
        )
      )
    } catch is CancellationError {
      // Dropped calls and closing libraries cancel tasks without failing the turn.
      guard calls[id] != nil else { return }
      work.pushBack(
        WorkItem(
          call: id,
          request: nil,
          payload: .record([
            .number(Double(EXACT_FAIL)),
            .number(Double(id)),
            .text("E_CANCELLED"),
            .text("the call was cancelled"),
          ]),
          body: nil,
          timeout: nil,
          viewIndex: nil
        )
      )
    } catch {
      // A Swift trap ends the process, so any non-ExactError ends only this library's turn.
      guard calls[id] != nil else { return }
      turnFailed = true
    }
  }

  fileprivate func dropCall(id: UInt64) {
    let task = calls.removeValue(forKey: id)
    work.removeAll { $0.call == id }

    var stopped: [Waiter<HTTP.Reply>] = []
    for (request, entry) in replies where entry.call == id {
      stopped.append(entry.waiter)
      replies.removeValue(forKey: request)
    }
    for waiter in stopped {
      waiter.resolve(.failure(ExactError.code("E_NETWORK", "the call that sent it was dropped")))
    }
    let dropErr = ExactError.code("E_CANCELLED", "the call was dropped")
    for (tid, entry) in timers where entry.call == id {
      timers.removeValue(forKey: tid)
      entry.waiter.resolve(.failure(dropErr))
    }
    for (req, entry) in lifeTaskWaiters where entry.call == id {
      lifeTaskWaiters.removeValue(forKey: req)
      entry.waiter.resolve(.failure(dropErr))
    }
    for (req, entry) in secretWaiters where entry.call == id {
      secretWaiters.removeValue(forKey: req)
      entry.waiter.resolve(.failure(dropErr))
    }
    for (req, entry) in fileWaiters where entry.call == id {
      fileWaiters.removeValue(forKey: req)
      entry.waiter.resolve(.failure(dropErr))
    }
    for (req, entry) in bgWaiters where entry.call == id {
      bgWaiters.removeValue(forKey: req)
      entry.waiter.resolve(.failure(dropErr))
    }
    for (req, entry) in platformMainWaiters where entry.call == id {
      platformMainWaiters.removeValue(forKey: req)
      entry.waiter.resolve(.failure(dropErr))
    }
    task?.cancel()
  }
}

/// One open library instance owned by Exact between `open` and `close`.
internal final class OpenSession {
  private let makeApp: (Bool) -> any App
  private var app: (any App)?
  private let runtime: Runtime
  private let outBuffer = OutBuffer()
  private var recordsScratch: [UInt8] = []

  init(host: exact_host, makeApp: @escaping (Bool) -> any App, forceSerial: Bool = false) {
    self.makeApp = makeApp
    self.runtime = Runtime(host: host, forceSerial: forceSerial)
  }

  func turn(events: UnsafePointer<exact_batch>, out: UnsafeMutablePointer<exact_batch>) -> Int32 {
    let tid = currentThreadID()
    runtime.shared.beginTurn(tid: tid)
    defer {
      // Invalidate this turn's RawTable handles before returning and before any later `close`.
      runtime.turn &+= 1
    }

    let batch = events.pointee
    let recordBytes =
      batch.records.length == 0
      ? UnsafeRawBufferPointer(start: nil, count: 0)
      : UnsafeRawBufferPointer(start: batch.records.data, count: batch.records.length)
    let views =
      batch.view_count == 0
      ? UnsafeBufferPointer<exact_view>(start: nil, count: 0)
      : UnsafeBufferPointer(start: batch.views, count: batch.view_count)

    guard case .list(let records) = Value.decode(recordBytes) else {
      _ = runtime.shared.endTurn()
      return 2
    }

    for record in records {
      guard case .list(let fields) = record, hear(fields: fields, views: views) else {
        _ = runtime.shared.endTurn()
        return 2
      }
    }

    let ran = runtime.executor.drain(maxWaves: maxWavesPerTurn, shouldStop: { runtime.turnFailed })
    runtime.lastTurnJobCount = ran
    runtime.reapFinishedThreads()

    if runtime.turnFailed {
      _ = runtime.shared.endTurn()
      return 1
    }

    out.pointee = buildOutput()
    return 0
  }

  func release() {
    outBuffer.release()
  }

  func close() {
    outBuffer.freeAll()
    runtime.shared.beginClosing()

    // Cancel every running call and spawned task and fail all pending continuations.
    do {
      let activeCalls = runtime.calls
      runtime.calls.removeAll()
      for (_, task) in activeCalls {
        task.cancel()
      }
      let activeSpawned = runtime.spawned
      runtime.spawned.removeAll()
      for (_, task) in activeSpawned {
        task.cancel()
      }
    }

    let pendingReplies = runtime.replies
    runtime.replies.removeAll()
    for (_, entry) in pendingReplies {
      entry.waiter.resolve(.failure(CancellationError()))
    }

    let pendingKeeps = runtime.keeping
    runtime.keeping.removeAll()
    for (_, entry) in pendingKeeps {
      for waiter in entry.waiters {
        waiter.resolve(.failure(CancellationError()))
      }
    }
    for (_, entry) in runtime.timers { entry.waiter.resolve(.failure(CancellationError())) }
    runtime.timers.removeAll()
    for waiter in runtime.lifeWaiters { waiter.resolve(.failure(CancellationError())) }
    runtime.lifeWaiters.removeAll()
    for (_, entry) in runtime.lifeTaskWaiters {
      entry.waiter.resolve(.failure(CancellationError()))
    }
    runtime.lifeTaskWaiters.removeAll()
    for (_, entry) in runtime.secretWaiters { entry.waiter.resolve(.failure(CancellationError())) }
    runtime.secretWaiters.removeAll()
    for (_, entry) in runtime.fileWaiters { entry.waiter.resolve(.failure(CancellationError())) }
    runtime.fileWaiters.removeAll()
    for (_, entry) in runtime.bgWaiters { entry.waiter.resolve(.failure(CancellationError())) }
    runtime.bgWaiters.removeAll()
    for (_, entry) in runtime.platformMainWaiters {
      entry.waiter.resolve(.failure(CancellationError()))
    }
    runtime.platformMainWaiters.removeAll()
    runtime.work.removeAll()
    runtime.keeps.removeAll()

    // Tell the app it is closing before draining so it can signal background threads and
    // cancel any stored continuations.
    app?.close()

    // Run cancelled tasks until they exit or a bounded number of turns elapses.
    for _ in 0..<maxCloseTurns {
      let batch = runtime.shared.takeQueuedJobs()
      if batch.isEmpty { break }
      runtime.executor.runBatch(batch)
    }

    // Drop `app` while `runtime.turn` is already invalidated so `deinit` cannot read a `RawTable`.
    CurrentContext.$runtime.withValue(runtime) {
      app = nil
    }

    // Wait for every thread spawned through `ExactApp.thread`, then wait until no thread holds
    // any `Kept` or auto-kept `Table` (draining continuations whose cleanup drops holds).
    runtime.joinAllThreads()
    runtime.shared.waitForAllHoldsReleased { batch in
      runtime.executor.runBatch(batch)
    }

    runtime.shared.markClosed()
    runtime.serialActor = nil
  }

  private func hear(fields: [Value], views: UnsafeBufferPointer<exact_view>) -> Bool {
    guard let first = fields.first, let kind = first.whole, let kindCode = Int32(exactly: kind)
    else { return false }
    switch kindCode {
    case Int32(EXACT_OPENED):
      guard fields.count == 2, let afterFailure = fields[1].bool else { return false }
      runtime.afterFailure = afterFailure
      app = CurrentContext.$runtime.withValue(runtime) {
        makeApp(afterFailure)
      }
      return true

    case Int32(EXACT_CALL):
      guard fields.count == 5,
        let id = fields[1].whole,
        let source = fields[2].text,
        case .list(let args) = fields[3],
        case .list(let places) = fields[4],
        let app
      else { return false }
      var tables: [RawTable] = []
      tables.reserveCapacity(places.count)
      for placeValue in places {
        guard let place = placeValue.whole, place < UInt64(views.count) else {
          return false
        }
        let view = views[Int(place)]
        tables.append(
          RawTable(
            opening: runtime.opening,
            turn: runtime.turn,
            handle: view.handle,
            bytes: view.bytes
          )
        )
      }
      runtime.startCall(
        id: id,
        app: AppBox(app: app),
        source: source,
        args: args,
        tables: tables
      )
      return true

    case Int32(EXACT_DROPPED):
      guard fields.count == 2, let id = fields[1].whole else { return false }
      runtime.dropCall(id: id)
      return true

    case Int32(EXACT_REPLY):
      guard fields.count == 5,
        let request = fields[1].whole,
        let status = fields[2].whole,
        status <= UInt64(UInt16.max),
        case .list(let rawHeaders) = fields[3],
        let place = fields[4].whole,
        place < UInt64(views.count)
      else { return false }
      var headers: [HTTP.Header] = []
      headers.reserveCapacity(rawHeaders.count)
      for pair in rawHeaders {
        guard case .list(let items) = pair,
          items.count == 2,
          let name = items[0].text,
          let value = items[1].text
        else { return false }
        headers.append(HTTP.Header(name: name, value: value))
      }
      let viewBytes = views[Int(place)].bytes
      let body: [UInt8]
      if viewBytes.length == 0 {
        body = []
      } else if let data = viewBytes.data {
        body = Array(UnsafeBufferPointer(start: data, count: viewBytes.length))
      } else {
        return false
      }
      runtime.reply(
        request: request,
        result: .success(HTTP.Reply(status: UInt16(status), headers: headers, body: body)))
      return true

    case Int32(EXACT_REPLY_FAILED):
      guard fields.count == 3,
        let request = fields[1].whole,
        let reason = fields[2].text
      else { return false }
      runtime.reply(request: request, result: .failure(ExactError.code("E_NETWORK", reason)))
      return true

    case Int32(EXACT_KEPT):
      guard fields.count == 3,
        let handle = fields[1].whole,
        let ok = fields[2].bool
      else { return false }
      if let entry = runtime.keeping.removeValue(forKey: handle) {
        if ok {
          runtime.shared.addHolds(handle: handle, count: entry.waiters.count)
          for waiter in entry.waiters {
            let hold = Hold(shared: runtime.shared, handle: handle, bytes: entry.bytes)
            waiter.resolve(.success(Kept(hold: hold)))
          }
        } else {
          let error = ExactError.code("E_MEMORY", "Exact cannot keep another table")
          for waiter in entry.waiters {
            waiter.resolve(.failure(error))
          }
        }
        return true
      }
      if runtime.shared.consumeAutoKeepAck(handle: handle) {
        if !ok {
          runtime.turnFailed = true
        }
        return true
      }
      return false

    case Int32(EXACT_CLOCK):
      guard fields.count == 6,
        let ws = fields[1].whole,
        let wn = fields[2].whole,
        let ms = fields[3].whole,
        let mn = fields[4].whole,
        case .list(let words) = fields[5],
        words.count == 8
      else { return false }
      var entropy: [UInt32] = []
      entropy.reserveCapacity(8)
      for w in words {
        guard let v = w.whole else { return false }
        entropy.append(UInt32(truncatingIfNeeded: v))
      }
      runtime.updateClock(
        wallSecs: ws, wallNanos: UInt32(truncatingIfNeeded: wn),
        monoSecs: ms, monoNanos: UInt32(truncatingIfNeeded: mn),
        entropy: entropy
      )
      return true

    case Int32(EXACT_TIMER_FIRED):
      guard fields.count == 2, let tid = fields[1].whole else { return false }
      if let entry = runtime.timers.removeValue(forKey: tid) {
        entry.waiter.resolve(.success(()))
      }
      return true

    case Int32(EXACT_LIFE):
      guard fields.count == 3,
        let kind = fields[1].whole,
        let taskId = fields[2].whole
      else { return false }
      let ev: LifeEvent?
      switch Int32(kind) {
      case Int32(EXACT_LIFE_FOREGROUND):
        runtime.lifeState = .foreground
        ev = .foreground
      case Int32(EXACT_LIFE_BACKGROUND):
        runtime.lifeState = .background
        ev = .background
      case Int32(EXACT_LIFE_MEMORY_WARNING):
        ev = .memoryWarning
      case Int32(EXACT_LIFE_TASK_EXPIRING):
        ev = .taskExpiring(taskId)
      default:
        ev = nil
      }
      if let ev {
        if !runtime.lifeWaiters.isEmpty {
          let w = runtime.lifeWaiters.removeFirst()
          w.resolve(.success(ev))
        } else {
          runtime.lifeQueue.append(ev)
        }
      }
      return true

    case Int32(EXACT_LIFE_TASK_RESULT):
      guard fields.count == 7,
        let req = fields[1].whole,
        let ok = fields[2].bool,
        let taskId = fields[3].whole,
        let code = fields[5].text,
        let msg = fields[6].text
      else { return false }
      let rem: UInt64? = {
        if case .option(let inner) = fields[4] { return inner?.whole }
        return nil
      }()
      if let entry = runtime.lifeTaskWaiters.removeValue(forKey: req) {
        if ok {
          entry.waiter.resolve(.success(LifeTaskInfo(id: taskId, remainingMs: rem)))
        } else {
          entry.waiter.resolve(.failure(ExactError.code(code, msg)))
        }
      }
      return true

    case Int32(EXACT_SECRET_RESULT), Int32(EXACT_FILE_RESULT):
      guard fields.count == 7,
        let req = fields[1].whole,
        let ok = fields[2].bool,
        let code = fields[5].text,
        let msg = fields[6].text
      else { return false }
      var bytes: [UInt8]? = nil
      if case .option(let somePlace) = fields[3], let place = somePlace?.whole {
        guard place < UInt64(views.count) else { return false }
        let vb = views[Int(place)].bytes
        if vb.length == 0 {
          bytes = []
        } else if let ptr = vb.data {
          bytes = Array(UnsafeBufferPointer(start: ptr, count: vb.length))
        } else {
          return false
        }
      }
      let res: Result<ServiceDataReply, any Error> =
        ok
        ? .success(ServiceDataReply(data: bytes, meta: fields[4]))
        : .failure(ExactError.code(code, msg))
      if kindCode == Int32(EXACT_SECRET_RESULT) {
        runtime.secretWaiters.removeValue(forKey: req)?.waiter.resolve(res)
      } else {
        runtime.fileWaiters.removeValue(forKey: req)?.waiter.resolve(res)
      }
      return true

    case Int32(EXACT_FILE_CHANGED):
      return fields.count == 4

    case Int32(EXACT_BG_RESULT):
      guard fields.count == 6,
        let req = fields[1].whole,
        let ok = fields[2].bool,
        let code = fields[4].text,
        let msg = fields[5].text
      else { return false }
      if let entry = runtime.bgWaiters.removeValue(forKey: req) {
        if ok {
          entry.waiter.resolve(.success(fields[3]))
        } else {
          entry.waiter.resolve(.failure(ExactError.code(code, msg)))
        }
      }
      return true

    case Int32(EXACT_PLATFORM_MAIN_RESULT):
      guard fields.count == 5,
        let req = fields[1].whole,
        let ok = fields[2].bool,
        let code = fields[3].text,
        let msg = fields[4].text
      else { return false }
      if let entry = runtime.platformMainWaiters.removeValue(forKey: req) {
        if ok {
          entry.waiter.resolve(.success(()))
        } else {
          entry.waiter.resolve(.failure(ExactError.code(code, msg)))
        }
      }
      return true

    case Int32(EXACT_PACKAGE_RESULT), Int32(EXACT_PACKAGE_EVENT):
      return fields.count == 7

    case Int32(EXACT_STREAM_DEMAND):
      return fields.count == 3

    default:
      return false
    }
  }

  /// Encodes outgoing work, chunking very long bursts with `EXACT_AGAIN` while placing no byte
  /// size limit on native answers, tables, or request bodies.
  private func buildOutput() -> exact_batch {
    recordsScratch.removeAll(keepingCapacity: true)
    recordsScratch.append(UInt8(EXACT_LIST))
    appendLittleEndian(UInt32(0), to: &recordsScratch)

    var count = 0
    var views: [OutView] = []

    if !runtime.keeps.isEmpty {
      let keeps = runtime.keeps
      runtime.keeps.removeAll(keepingCapacity: true)
      for handle in keeps {
        appendControlRecord(UInt8(EXACT_KEEP), handle: handle, to: &recordsScratch)
        count += 1
      }
    }

    var more = false
    var emittedWork = 0
    while let item = runtime.work.popFront() {
      if emittedWork >= maxRecordsPerBatch {
        runtime.work.pushFront(item)
        more = true
        break
      }
      let start = recordsScratch.count
      switch item.payload {
      case .answerTable(let box):
        let place = views.count
        views.append(.ownedTable(box))
        let fields: [Value] = [
          .number(Double(EXACT_ANSWER_VIEW)),
          .number(Double(item.call)),
          .number(Double(place)),
        ]
        _ = Value.list(fields).tryEncode(into: &recordsScratch, depth: 1)
        count += 1
        emittedWork += 1

      case .answerHandle(let handle, _, _):
        let fields: [Value] = [
          .number(Double(EXACT_ANSWER_HANDLE)),
          .number(Double(item.call)),
          .number(Double(handle)),
        ]
        _ = Value.list(fields).tryEncode(into: &recordsScratch, depth: 1)
        count += 1
        emittedWork += 1
      // Any `Kept` or `ExactHoldBox` attached to this item drops as `item` leaves scope.

      case .platformMain(let closure):
        guard let req = item.request else { continue }
        let place = views.count
        views.append(.body(closure.takeBytes()))
        let fields: [Value] = [
          .number(Double(EXACT_PLATFORM_MAIN)),
          .number(Double(item.call)),
          .number(Double(req)),
          .number(Double(place)),
        ]
        _ = Value.list(fields).tryEncode(into: &recordsScratch, depth: 1)
        count += 1
        emittedWork += 1

      case .record(var fields):
        if let viewIdx = item.viewIndex {
          fields[viewIdx] =
            item.body != nil ? .option(.number(Double(views.count))) : .option(nil)
        } else if item.request != nil && item.timeout != nil {
          let place: Value =
            item.body != nil ? .option(.number(Double(views.count))) : .option(nil)
          fields.append(place)
          let encodedTimeout: Value
          switch item.timeout ?? .idle {
          case .idle:
            encodedTimeout = .option(nil)
          case .none:
            encodedTimeout = .option(.number(0))
          case .milliseconds(let ms):
            encodedTimeout = .option(.number(Double(ms)))
          }
          fields.append(encodedTimeout)
        }
        if !Value.list(fields).tryEncode(into: &recordsScratch, depth: 1) {
          recordsScratch.removeSubrange(start..<recordsScratch.count)
          runtime.refuse(
            call: item.call,
            request: item.request,
            code: "E_TOO_DEEP",
            why: "value exceeds maximum nesting depth"
          )
          continue
        }
        count += 1
        emittedWork += 1
        if let body = item.body {
          views.append(.body(body))
        }
      }
    }

    // Emit `EXACT_KEEP` for any incoming typed `Table<Row>` still alive after this turn's work.
    let autoKeeps = runtime.shared.takeAutoKeeps()
    for handle in autoKeeps {
      appendControlRecord(UInt8(EXACT_KEEP), handle: handle, to: &recordsScratch)
      count += 1
    }

    let freed = runtime.shared.drainFree(limit: Int.max)
    for handle in freed {
      appendControlRecord(UInt8(EXACT_RELEASE), handle: handle, to: &recordsScratch)
      count += 1
    }

    let ready = runtime.shared.endTurn()
    let reopen = !more && runtime.reopenRequested
    if more || ready || reopen {
      let tag = reopen ? UInt8(EXACT_REOPEN) : UInt8(EXACT_AGAIN)
      appendControlRecord(tag, handle: nil, to: &recordsScratch)
      count += 1
    }

    var leCount = UInt32(count).littleEndian
    withUnsafeBytes(of: &leCount) { bytes in
      for i in 0..<4 {
        recordsScratch[1 + i] = bytes[i]
      }
    }

    return outBuffer.prepare(records: recordsScratch, views: views)
  }
}

private func appendControlRecord(_ kind: UInt8, handle: UInt64?, to out: inout [UInt8]) {
  var fields: [Value] = [.number(Double(kind))]
  if let handle {
    fields.append(.number(Double(handle)))
  }
  _ = Value.list(fields).tryEncode(into: &out, depth: 1)
}

internal let exactTurnCallback:
  @convention(c) (
    UnsafeMutableRawPointer?, UnsafePointer<exact_batch>?, UnsafeMutablePointer<exact_batch>?
  ) -> Int32 = { app, events, work in
    guard let app, let events, let work else { return 2 }
    let session = Unmanaged<OpenSession>.fromOpaque(app).takeUnretainedValue()
    return session.turn(events: events, out: work)
  }

internal let exactReleaseCallback: @convention(c) (UnsafeMutableRawPointer?) -> Void = { app in
  guard let app else { return }
  let session = Unmanaged<OpenSession>.fromOpaque(app).takeUnretainedValue()
  session.release()
}

internal let exactCloseCallback: @convention(c) (UnsafeMutableRawPointer?) -> Void = { app in
  guard let app else { return }
  let session = Unmanaged<OpenSession>.fromOpaque(app).takeRetainedValue()
  session.close()
}

internal let exactDropViewCallback: @convention(c) (UInt64) -> Void = { handle in
  guard handle != 0, let raw = UnsafeRawPointer(bitPattern: UInt(handle)) else { return }
  Unmanaged<SlabBox>.fromOpaque(raw).release()
}
