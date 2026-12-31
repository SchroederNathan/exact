import BackgroundTasks
import ExactBackgroundAdapter
import ExactModules
import Foundation
import ObjectiveC
import UIKit

@MainActor private let backgroundHostKey = unsafeBitCast(
  ExactBackgroundAppHost.self, to: UnsafeRawPointer.self)

typealias ExactBackgroundRunHandler =
  @Sendable (String, ExactBackgroundWakeContext) -> ExactBackgroundHandlerOutcome

/// App-owned background task host attached to `AppDelegate` (`LLP 1266.003`, `P12`).
/// Never owned by a UI scene; zero process-wide mutable state.
final class ExactBackgroundAppHost: Sendable {
  let coordinator: ExactBackgroundCoordinator
  private let declarations: [String: ExactBackgroundTaskDeclaration]
  private let invokeHandler: ExactBackgroundRunHandler

  init(
    coordinator: ExactBackgroundCoordinator,
    declarations: [ExactBackgroundTaskDeclaration],
    invokeHandler: @escaping ExactBackgroundRunHandler
  ) {
    self.coordinator = coordinator
    self.declarations = Dictionary(uniqueKeysWithValues: declarations.map { ($0.id, $0) })
    self.invokeHandler = invokeHandler
  }

  func handler(for taskId: String) -> (any ExactBackgroundTaskHandler)? {
    declarations[taskId].map {
      ExactBundledBackgroundHandler(handlerName: $0.handler, invokeHandler: invokeHandler)
    }
  }
}

private struct ExactBundledBackgroundHandler: ExactBackgroundTaskHandler {
  let handlerName: String
  let invokeHandler: ExactBackgroundRunHandler

  func run(context: ExactBackgroundWakeContext) -> ExactBackgroundHandlerOutcome {
    context.isAuthorized ? invokeHandler(handlerName, context) : .retry
  }
}

#if targetEnvironment(simulator)
  private final class ExactSimulatorBackgroundScheduler: ExactBackgroundTaskScheduling,
    @unchecked Sendable
  {
    func submit(_ taskRequest: BGTaskRequest) throws {
      do {
        try BGTaskScheduler.shared.submit(taskRequest)
      } catch BGTaskScheduler.Error.unavailable {
        // Simulator lacks dasd; keep registrations so debugger _simulateLaunch wakes them.
      }
    }

    func cancel(taskRequestWithIdentifier identifier: String) {
      BGTaskScheduler.shared.cancel(taskRequestWithIdentifier: identifier)
    }
  }
#endif

private func exactRegisterBGTaskSlot(_ slotId: String, launch: @escaping @Sendable (BGTask) -> Void)
  -> Bool
{
  let accepted = BGTaskScheduler.shared.register(
    forTaskWithIdentifier: slotId, using: nil, launchHandler: launch)
  if !accepted {
    NSLog(
      "Exact background slot %@ was refused. Rebuild the app so Info.plist lists it under BGTaskSchedulerPermittedIdentifiers.",
      slotId)
  }
  return accepted
}

@MainActor
func exactBackgroundHost(for app: AppDelegate) -> ExactBackgroundAppHost? {
  objc_getAssociatedObject(app, backgroundHostKey) as? ExactBackgroundAppHost
}

/// Selects the bundle-identifier prefix for declared physical `BGTaskScheduler` slots,
/// preferring `liveBundleId` and accepting an alternate prefix only when it uniquely
/// reproduces the `permitted` entries ending in a declared dot-delimited suffix.
func exactResolveBackgroundSlotPrefix(
  suffixes: [String], permitted: Set<String>?, liveBundleId: String?
) -> String {
  let live = liveBundleId.flatMap { $0.isEmpty ? nil : $0 }
  let unique = Set(suffixes)
  if let live, permitted.map({ p in unique.allSatisfy { p.contains("\(live).\($0)") } }) ?? true {
    return live
  }
  if let permitted, !unique.isEmpty {
    var (relevant, candidates): (Set<String>, Set<String>) = ([], [])
    for entry in permitted {
      for s in unique where entry.hasSuffix(".\(s)") {
        relevant.insert(entry)
        let prefix = String(entry.dropLast(s.count + 1))
        if !prefix.isEmpty { candidates.insert(prefix) }
      }
    }
    let matches = candidates.filter { p in Set(unique.map { "\(p).\($0)" }) == relevant }
    if matches.count == 1, let matched = matches.first { return matched }
  }
  return live ?? "exact.app"
}

/// Attaches the single app-owned `ExactBackgroundCoordinator` to `app`, registers every
/// declared physical `BGTaskScheduler` slot synchronously before scenes connect, and
/// dispatches pending-slot reconciliation off `@MainActor` (`LLP 1266.003` D2/D4).
@MainActor
@discardableResult
func exactStartBackgroundHost(
  _ app: AppDelegate,
  tasks: [(
    id: String, handler: String, slotSuffix: String, processing: Bool, requiresNetwork: Bool,
    requiresExternalPower: Bool
  )],
  invokeHandler: @escaping ExactBackgroundRunHandler
) -> ExactBackgroundAppHost {
  if let existing = exactBackgroundHost(for: app) { return existing }
  let permitted =
    (Bundle.main.object(forInfoDictionaryKey: "BGTaskSchedulerPermittedIdentifiers") as? [String])
    .map(Set.init)
  let bundleId = exactResolveBackgroundSlotPrefix(
    suffixes: tasks.map(\.slotSuffix), permitted: permitted,
    liveBundleId: Bundle.main.bundleIdentifier
  )
  let declarations = tasks.map { task in
    ExactBackgroundTaskDeclaration(
      id: task.id,
      kind: task.processing ? .processing : .refresh,
      handler: task.handler,
      constraints: ExactBackgroundConstraints(
        network: task.requiresNetwork ? .connected : .any,
        charging: task.requiresExternalPower,
        requiresProcessing: task.processing
      ),
      slotIdentifier: "\(bundleId).\(task.slotSuffix)"
    )
  }
  #if targetEnvironment(simulator)
    let scheduler = ExactSimulatorBackgroundScheduler()
  #else
    let scheduler = BGTaskScheduler.shared
  #endif
  let coordinator = ExactBackgroundCoordinator(
    store: ExactBackgroundFileRegistrationStore.canonicalApplicationSupport(),
    scheduler: scheduler,
    bundleId: bundleId,
    declarations: declarations,
    strictDeclarations: true
  )
  let host = ExactBackgroundAppHost(
    coordinator: coordinator, declarations: declarations, invokeHandler: invokeHandler)
  objc_setAssociatedObject(app, backgroundHostKey, host, .OBJC_ASSOCIATION_RETAIN_NONATOMIC)
  coordinator.serve(app)
  _ = coordinator.registerDeclaredSlots(using: exactRegisterBGTaskSlot, reconcile: false) {
    host.handler(for: $0)
  }
  DispatchQueue.global(qos: .utility).async { coordinator.reconcilePendingSlots() }
  return host
}
/// Strictly decodes a canonical `exact_plan::Value` reply (`unit`, `bool`, or `string`)
/// returned by a background handler. Fails closed to `.retry` for empty,
/// truncated, trailing-byte, unknown-tag, or non-matching replies.
func exactDecodeBackgroundReply(_ data: Data) -> ExactBackgroundHandlerOutcome {
  let bytes = [UInt8](data)
  guard !bytes.isEmpty else { return .retry }
  switch bytes[0] {
  case 3:
    return bytes.count == 1 ? .done : .retry
  case 1:
    guard bytes.count == 2 else { return .retry }
    return bytes[1] == 1 ? .done : .retry
  case 2:
    guard bytes.count >= 5 else { return .retry }
    let len =
      Int(bytes[1])
      | (Int(bytes[2]) << 8)
      | (Int(bytes[3]) << 16)
      | (Int(bytes[4]) << 24)
    guard len >= 0, bytes.count == 5 + len else { return .retry }
    guard let text = String(bytes: bytes[5..<(5 + len)], encoding: .utf8) else { return .retry }
    return text == "done" ? .done : .retry
  default:
    return .retry
  }
}

/// Fallback wall-clock budget matching iOS's execution window for each task kind
/// (`BGAppRefreshTask` / module / Live Activity press: 30 s; `BGProcessingTask`: several minutes).
/// OS `expirationHandler` and revocation always cancel earlier through `context.onExpire`.
func exactBackgroundBudgetMs(
  for context: ExactBackgroundWakeContext,
  tasks: [(
    id: String, handler: String, slotSuffix: String, processing: Bool, requiresNetwork: Bool,
    requiresExternalPower: Bool
  )] = []
) -> UInt64 {
  tasks.first(where: { $0.id == context.taskId })?.processing == true ? 600_000 : 30_000
}

/// Runs a compiled app-code background or Live Activity press handler (`app.rs`, `app.c`,
/// `app.cpp`, `app.zig`, `app.lsr`, `app.blood`, `app.swift`) through the single
/// `exact_library_background_run` path: arguments, active plan, host services, OS time budget,
/// expiration/revocation cancellation, and fail-closed `exact_plan::Value` reply decoding.
func exactRunCompiledBackgroundHandler(
  _ handlerName: String,
  context: ExactBackgroundWakeContext,
  args: Data = Data([6, 0, 0, 0, 0]),
  plan: Data,
  timeoutMs: UInt64 = 30_000,
  onCancel: @escaping @Sendable () -> Void,
  invoke: (
    UnsafePointer<UInt8>?, Int, UnsafePointer<UInt8>?, Int, UnsafePointer<UInt8>?, Int,
    UInt64,
    UnsafeMutableRawPointer?,
    @convention(c) (UnsafeMutableRawPointer?, UnsafePointer<UInt8>?, Int) -> Void
  ) -> Int32
) -> ExactBackgroundHandlerOutcome {
  guard context.isAuthorized else { return .retry }
  context.onExpire { onCancel() }
  guard context.isAuthorized else {
    onCancel()
    return .retry
  }
  final class Box { var reply = Data() }
  let box = Box()
  let ctx = Unmanaged.passUnretained(box).toOpaque()
  var nameCopy = handlerName
  let rc = plan.withUnsafeBytes { p in
    nameCopy.withUTF8 { src in
      args.withUnsafeBytes { argBuf in
        invoke(
          p.bindMemory(to: UInt8.self).baseAddress, p.count,
          src.baseAddress, src.count,
          argBuf.bindMemory(to: UInt8.self).baseAddress, argBuf.count,
          timeoutMs,
          ctx,
          { raw, ptr, len in
            guard let raw, let ptr, len > 0 else { return }
            Unmanaged<Box>.fromOpaque(raw).takeUnretainedValue().reply = Data(
              bytes: ptr, count: len)
          }
        )
      }
    }
  }
  guard rc == 0, context.isAuthorized else { return .retry }
  return exactDecodeBackgroundReply(box.reply)
}
