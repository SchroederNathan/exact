import Network
import UIKit

extension Data {
  var integer: Int { reduce(0) { ($0 << 8) | Int($1) } }
}

func readPhoneBytes(_ count: Int, receive: (Int) async throws -> Data) async throws -> Data {
  var bytes = Data(capacity: count)
  while bytes.count < count {
    let part = try await receive(min(count - bytes.count, 64 * 1024))
    guard !part.isEmpty else { throw NWError.posix(.ECONNRESET) }
    bytes.append(part)
  }
  return bytes
}

extension NWConnection {
  func read(_ count: Int) async throws -> Data {
    try await readPhoneBytes(count) { limit in
      try await withCheckedThrowingContinuation { continuation in
        receive(minimumIncompleteLength: 1, maximumLength: limit) { data, _, _, error in
          if let data, error == nil {
            continuation.resume(returning: data)
          } else {
            continuation.resume(throwing: error ?? NWError.posix(.ECONNRESET))
          }
        }
      }
    }
  }

  func write(_ data: Data) async throws {
    try await withCheckedThrowingContinuation { (continuation: CheckedContinuation<Void, Error>) in
      send(
        content: data,
        completion: .contentProcessed { error in
          if let error { continuation.resume(throwing: error) } else { continuation.resume() }
        })
    }
  }
}

@MainActor
final class SessionSaves {
  weak var host: SessionView?

  init(_ host: SessionView) { self.host = host }

  func reply(_ edit: Data) async throws -> Data {
    let count = edit.prefix(4).integer
    guard (1...2_097_152).contains(count), edit.count >= count + 8,
      edit.dropFirst(count + 4).prefix(4).integer == edit.count - count - 8
    else {
      throw CocoaError(.fileReadCorruptFile)
    }
    try Task.checkCancellation()
    let reason = await apply(edit.dropFirst(4).prefix(count), edit.dropFirst(8 + count))
    return try JSONSerialization.data(
      withJSONObject: ["applied": reason == nil, "reason": reason ?? ""] as [String: Any])
  }

  /// Waits as the Simulator's listener does. A scene that closes meanwhile ends the wait.
  private func settled() async -> SessionView? {
    while !Task.isCancelled, let host {
      host.layoutIfNeeded()
      host.take()
      #if ALERTS
        let moving = host.dialogues.moving
      #else
        let moving = false
      #endif
      if !moving, host.presentationIsSettled { return host }
      try? await Task.sleep(nanoseconds: 10_000_000)
    }
    return nil
  }

  private func apply(_ plan: Data, _ sites: Data) async -> String? {
    guard let host = await settled() else { return "The scene closed." }
    guard let session = host.session, !host.publication.unapplied else {
      return "Wait for the current frame and save again."
    }
    let refused = host.refusedChanges
    let accepted = plan.withUnsafeBytes { bytes in
      sites.withUnsafeBytes { table in
        exact_phone_save(
          session, bytes.bindMemory(to: UInt8.self).baseAddress, bytes.count,
          table.bindMemory(to: UInt8.self).baseAddress, table.count)
      }
    }
    guard accepted else { return host.sessionError() }
    guard await settled() === host, host.session == session, host.refusedChanges == refused,
      host.failure == nil
    else {
      return host.failure?.text ?? "The app could not present this edit."
    }
    return nil
  }
}
