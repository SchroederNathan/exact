// What an app's Swift code uses to answer its sources and direct functions (LLP 1279.000 D2, D3, D5).
//
// Each call runs as a Swift Task on the library's own executor on Exact's turn thread. A turn
// drains jobs until none are ready or a wave limit is reached, and ends without touching the global
// pool on macOS 15+ / iOS 18+ unless the app explicitly spawns a thread or an unstructured Task.

import CExactLibrary

/// Low-level untyped app interface implemented by the build-generated `ExactEntry.swift` wrapper
/// and low-level runtime fixtures. Authors of `app.swift` write an ordinary class with typed
/// `async throws` methods instead.
public protocol App: AnyObject {
  /// `afterFailure` says that an earlier library of this session failed, so its state is gone.
  init(afterFailure: Bool)
  func call(source: String, args: [Value], tables: [RawTable]) async throws -> Value
  /// Called on the library's thread when Exact closes this opening, after the last turn's tables
  /// have expired and before Exact joins threads and waits for kept tables to release.
  func close()
}

extension App {
  public func close() {}
}

/// Optional protocol for typed `app.swift` classes that want a cleanup hook when Exact closes the
/// opening (for example, to signal a background thread before Exact joins it).
public protocol ClosableApp: AnyObject {
  func close()
}

/// Why a source has no value. Any other `Error` thrown by a source ends the turn with a failure,
/// because a Swift trap would terminate the process instead of failing only the library.
public struct ExactError: Error, Equatable, Sendable {
  public let code: String
  public let message: String

  public init(code: String, message: String) {
    self.code = code
    self.message = message
  }

  public static func code(_ code: String, _ message: String) -> ExactError {
    ExactError(code: code, message: message)
  }
}

/// Non-zero error code thrown by a synchronous direct function (`exact:app`).
public struct DirectError: Error, Equatable, Sendable {
  public let code: Int32

  public init(_ code: Int32) {
    self.code = code
  }
}

/// Wakes Exact from any thread. Exact ignores wakes for a closed opening, and `host.context` stays
/// valid for the life of the process.
public struct Waker: @unchecked Sendable {
  private let host: exact_host

  internal init(host: exact_host) {
    self.host = host
  }

  public func wake() {
    host.wake?(host.context, host.opening)
  }
}

/// Whether an earlier library of this session failed, so its state is gone.
public func afterFailure() -> Bool {
  CurrentContext.runtime?.afterFailure ?? false
}

/// Closes this library after the turn. The next call opens a new one.
public func reopen() throws {
  guard let runtime = currentRuntimeOnTurnThread() else {
    throw ExactError.code(
      "E_CONTEXT", "only the code of a source can do this, on the library's thread")
  }
  runtime.requestReopen()
}

/// Runs `body` as work owned by the open library rather than by the active call (LLP 1279.000 D3).
/// Requests started inside `body` name the session as their cause, outlive the call that spawned
/// them, and are cancelled when the library closes. `body` runs strictly on Exact's single turn
/// thread, so it may mutate `App` properties safely without locks.
public func spawn(_ body: @escaping () async -> Void) throws {
  guard let runtime = currentRuntimeOnTurnThread() else {
    throw ExactError.code(
      "E_CONTEXT", "only the code of a source can do this, on the library's thread")
  }
  runtime.startSpawned(body)
}

/// Returns a waker for the open library, callable from any thread.
public func waker() throws -> Waker {
  guard let runtime = currentRuntimeOnTurnThread() else {
    throw ExactError.code(
      "E_CONTEXT", "only the code of a source can do this, on the library's thread")
  }
  return Waker(host: runtime.shared.host)
}

/// Number of executor jobs run during the previous turn of this opening (tests only).
@_spi(ExactTesting)
public func lastTurnJobCount() -> Int {
  currentRuntimeOnTurnThread()?.lastTurnJobCount ?? -1
}

/// Opens a session forced onto the `SerialExecutor` fallback path (tests only).
@_spi(ExactTesting)
public func openSerialFallback<A: App>(_ type: A.Type, host: UnsafePointer<exact_host>?)
  -> UnsafeMutableRawPointer?
{
  guard let host else { return nil }
  let session = OpenSession(
    host: host.pointee,
    makeApp: { A(afterFailure: $0) },
    forceSerial: true
  )
  return Unmanaged.passRetained(session).toOpaque()
}

/// One entry in a library's `exports` list.
public struct Export: Sendable {
  public let isFunction: Bool
  public let name: String
  public let digest: String

  public static func source(_ name: String, digest: String) -> Export {
    Export(isFunction: false, name: name, digest: digest)
  }

  public static func function(_ name: String, digest: String) -> Export {
    Export(isFunction: true, name: name, digest: digest)
  }

  public static func encode(_ exports: [Export]) -> [UInt8] {
    let list = exports.map { export in
      Value.list([
        .number(Double(export.isFunction ? EXACT_EXPORT_FUNCTION : EXACT_EXPORT_SOURCE)),
        .text(export.name),
        .text(export.digest),
      ])
    }
    var bytes: [UInt8] = []
    _ = Value.list(list).tryEncode(into: &bytes, depth: 0)
    return bytes
  }
}

public typealias OpenCallback =
  @convention(c) (UnsafePointer<exact_host>?) -> UnsafeMutableRawPointer?

/// Opens an instance of `A` for Exact. Called from a library's `@convention(c)` `open` callback.
public func open<A: App>(_ type: A.Type, host: UnsafePointer<exact_host>?)
  -> UnsafeMutableRawPointer?
{
  open(host: host, makeApp: { A(afterFailure: $0) })
}

/// Opens an `App` built by `makeApp` for Exact.
public func open(
  host: UnsafePointer<exact_host>?,
  makeApp: @escaping (Bool) -> any App
) -> UnsafeMutableRawPointer? {
  guard let host else { return nil }
  let session = OpenSession(host: host.pointee, makeApp: makeApp)
  return Unmanaged.passRetained(session).toOpaque()
}

/// Marker returned by `exactExport(...)` in `app.swift`. The build reads the export line from
/// `app.swift` and generates typed dispatch in `ExactEntry.swift`.
public struct ExactExportMarker: Sendable {
  public init() {}
}

/// Names the app class and its exported Contract sources (and optional direct functions) once in
/// `app.swift`.
public func exactExport<A>(
  _ type: A.Type,
  _ sources: String...,
  direct: String...
) -> ExactExportMarker {
  ExactExportMarker()
}

/// Names exported synchronous direct functions in a direct-only `app.swift`.
public func exactExport(direct: String...) -> ExactExportMarker {
  ExactExportMarker()
}

/// Constant `exact_library` table pointer, safe to store in a `static let` under Swift 6.
public struct LibraryTable: @unchecked Sendable {
  public let pointer: UnsafePointer<exact_library>
}

/// Builds the constant `exact_library` table exported by a Swift app library.
///
/// The returned table, its encoded exports, and its function pointer table live for the duration
/// of the process, matching C's static `exact_library` table.
public func makeLibrary(
  exports: [UInt8],
  functions: [UnsafeRawPointer],
  open: @escaping OpenCallback
) -> LibraryTable {
  let exportsBuffer = UnsafeMutableBufferPointer<UInt8>.allocate(capacity: exports.count)
  _ = exportsBuffer.initialize(from: exports)

  let functionsPointer: UnsafePointer<UnsafeRawPointer?>?
  if functions.isEmpty {
    functionsPointer = nil
  } else {
    let buffer = UnsafeMutableBufferPointer<UnsafeRawPointer?>.allocate(capacity: functions.count)
    for (index, fn) in functions.enumerated() {
      buffer[index] = fn
    }
    functionsPointer = UnsafePointer(buffer.baseAddress!)
  }

  let table = UnsafeMutablePointer<exact_library>.allocate(capacity: 1)
  table.initialize(
    to: exact_library(
      version: UInt32(EXACT_LIBRARY_VERSION),
      size: UInt32(MemoryLayout<exact_library>.size),
      exports: exact_bytes(data: exportsBuffer.baseAddress, length: exports.count),
      functions: functionsPointer,
      function_count: functions.count,
      open: open,
      turn: exactTurnCallback,
      release: exactReleaseCallback,
      close: exactCloseCallback,
      drop_view: exactDropViewCallback
    )
  )
  return LibraryTable(pointer: UnsafePointer(table))
}
