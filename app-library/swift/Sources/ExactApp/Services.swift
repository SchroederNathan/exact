// Exact-held services for app.swift: test-clock timers/clock/random, app life, grants-checked
// secrets and hardware keys, test/app folders, and background work (LLP 1279 step 5).
//
// Swift code can call Foundation, Security, and Apple frameworks directly; these wrappers expose
// the pieces Exact owns (the exact test clock, secret.keep grants, app life events, and isolated
// test folders).

import CExactLibrary

public enum LifeState: Sendable, Equatable {
  case foreground
  case background
}

public enum LifeEvent: Sendable, Equatable {
  case foreground
  case background
  case memoryWarning
  case taskExpiring(UInt64)
}

public struct LifeTaskInfo: Sendable, Equatable {
  public let id: UInt64
  public let remainingMs: UInt64?
}

public struct ServiceDataReply: Sendable {
  public let data: [UInt8]?
  public let meta: Value
}

/// Sleeps following the host timer or `exact test` clock.
public func sleep(milliseconds: UInt64) async throws {
  guard let runtime = currentRuntimeOnTurnThread() else {
    throw ExactError.code("E_THREAD", "sleep must run on the library's turn thread")
  }
  try await runtime.sleep(
    seconds: milliseconds / 1000, nanos: UInt32((milliseconds % 1000) * 1_000_000))
}

/// Current wall-clock milliseconds since Unix epoch following the host or `exact test` clock.
public func nowMs() -> UInt64 {
  guard let runtime = currentRuntimeOnTurnThread() else { return 0 }
  return runtime.wallSecs &* 1000 &+ UInt64(runtime.wallNanos / 1_000_000)
}

/// Current monotonic nanoseconds since library open following the host or `exact test` clock.
public func monoNs() -> UInt64 {
  guard let runtime = currentRuntimeOnTurnThread() else { return 0 }
  return runtime.monoSecs &* 1_000_000_000 &+ UInt64(runtime.monoNanos)
}

/// Draws `count` cryptographically secure random bytes. Inside a call they follow the test's seed
/// in `exact test`; on any other thread they come from the system.
public func randomBytes(_ count: Int) -> [UInt8] {
  if let runtime = currentRuntimeOnTurnThread(), runtime.random.seeded {
    return runtime.random.bytes(count)
  }
  var system = SystemRandomNumberGenerator()
  return (0..<max(count, 0)).map { _ in UInt8.random(in: .min ... .max, using: &system) }
}

/// Current app lifecycle state.
public func lifeState() -> LifeState {
  currentRuntimeOnTurnThread()?.lifeState ?? .foreground
}

/// Awaits the next lifecycle event delivered by Exact.
public func nextLifeEvent() async throws -> LifeEvent {
  guard let runtime = currentRuntimeOnTurnThread() else {
    throw ExactError.code("E_THREAD", "nextLifeEvent must run on the library's turn thread")
  }
  return try await runtime.nextLifeEvent()
}

/// Requests a host background finish task (`UIApplication.beginBackgroundTask` / `ProcessInfo`).
public func beginBackgroundTask(name: String) async throws -> LifeTaskInfo {
  guard let runtime = currentRuntimeOnTurnThread() else {
    throw ExactError.code("E_THREAD", "beginBackgroundTask must run on the library's turn thread")
  }
  return try await runtime.beginLifeTask(name: name)
}

/// Ends a host background finish task returned by `beginBackgroundTask`.
public func endBackgroundTask(_ id: UInt64) {
  currentRuntimeOnTurnThread()?.endLifeTask(id)
}

/// Grants-checked secret store (`secret.keep`) through Exact.
public enum Secrets {
  public static func read(_ key: String) async throws -> [UInt8]? {
    guard let runtime = currentRuntimeOnTurnThread() else {
      throw ExactError.code("E_THREAD", "Secrets.read must run on the library's turn thread")
    }
    let reply = try await runtime.secretOp(
      action: UInt8(EXACT_SECRET_READ), key: key, data: nil, options: .list([]))
    guard reply.meta.bool == true else { return nil }
    return reply.data ?? []
  }

  public static func write(_ key: String, bytes: [UInt8]) async throws {
    guard let runtime = currentRuntimeOnTurnThread() else {
      throw ExactError.code("E_THREAD", "Secrets.write must run on the library's turn thread")
    }
    _ = try await runtime.secretOp(
      action: UInt8(EXACT_SECRET_WRITE), key: key, data: bytes, options: .list([]))
  }

  public static func delete(_ key: String) async throws {
    guard let runtime = currentRuntimeOnTurnThread() else {
      throw ExactError.code("E_THREAD", "Secrets.delete must run on the library's turn thread")
    }
    _ = try await runtime.secretOp(
      action: UInt8(EXACT_SECRET_DELETE), key: key, data: nil, options: .list([]))
  }
}

/// App directories, bundled assets, and private storage (using isolated test folders under `exact test`).
public enum Files {
  public struct Dirs: Sendable, Equatable {
    public let data: String
    public let caches: String
    public let temp: String
    public let shared: String?
    public let assets: String?
  }

  public static func dirs() async throws -> Dirs {
    guard let runtime = currentRuntimeOnTurnThread() else {
      throw ExactError.code("E_THREAD", "Files.dirs must run on the library's turn thread")
    }
    let reply = try await runtime.fileOp(
      action: UInt8(EXACT_FILE_DIRS), arg: "", data: nil, extra: .unit)
    guard case .list(let items) = reply.meta, items.count == 5,
      let data = items[0].text, let caches = items[1].text, let temp = items[2].text
    else {
      throw ExactError.code("E_PROTOCOL", "invalid dirs reply")
    }
    let shared: String? = {
      if case .option(let inner) = items[3] { return inner?.text }
      return nil
    }()
    let assets: String? = {
      if case .option(let inner) = items[4] { return inner?.text }
      return nil
    }()
    return Dirs(data: data, caches: caches, temp: temp, shared: shared, assets: assets)
  }

  public static func asset(_ path: String) async throws -> [UInt8] {
    guard let runtime = currentRuntimeOnTurnThread() else {
      throw ExactError.code("E_THREAD", "Files.asset must run on the library's turn thread")
    }
    let reply = try await runtime.fileOp(
      action: UInt8(EXACT_FILE_ASSET), arg: path, data: nil, extra: .unit)
    return reply.data ?? []
  }
}

/// Scheduled headless background work through Exact.
public enum Background {
  public static func availability() async throws -> (lifetime: String, reason: String) {
    guard let runtime = currentRuntimeOnTurnThread() else {
      throw ExactError.code(
        "E_THREAD", "Background.availability must run on the library's turn thread")
    }
    let val = try await runtime.bgOp(action: UInt8(EXACT_BG_AVAILABILITY), taskId: "", extra: .unit)
    guard case .list(let items) = val, items.count == 2,
      let lifetime = items[0].text, let reason = items[1].text
    else {
      throw ExactError.code("E_PROTOCOL", "invalid background availability")
    }
    return (lifetime, reason)
  }
}
