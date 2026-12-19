import Foundation

/// Only system push triggers can supply a location. A present but invalid top-level value
/// never falls through to an Expo envelope.
public struct ExactRemoteTap: Sendable {
  let request: String
  let date: Date
  let location: String

  public init?(
    remote: Bool, opened: Bool, request: String, date: Date, info: [AnyHashable: Any]
  ) {
    guard remote, opened else { return nil }
    let expo = info["experienceId"] is String || info["scopeKey"] is String
    let body = expo ? info["body"] as? [AnyHashable: Any] : nil
    guard let text = (info["navigate"] ?? body?["navigate"]) as? String,
      !text.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
    else { return nil }
    self.request = request
    self.date = date
    location = text
  }
}

/// Notification Center and a scene's connection options can describe the same tap.
/// Keep the receipt, never the payload, after delivery.
struct TapReceipts {
  private var order: [(String, Date)] = []

  mutating func accept(_ tap: ExactRemoteTap) -> Bool {
    let receipt = (tap.request, tap.date)
    guard !order.contains(where: { $0 == receipt }) else { return false }
    if order.count == 128 { order.removeFirst() }
    order.append(receipt)
    return true
  }
}

/// UIKit identifies the application, not the requesting scene or module call. Share a
/// registration among live callers. Once abandoned, wait for its answer before reusing
/// the channel. Never persist the device token or deliver it to a later batch.
@MainActor public final class ExactRemoteNotifications {
  private struct Reader {
    let live: () -> Bool
    let complete: (Result<Data, Error>) -> Void
  }
  private var readers: [UUID: Reader] = [:]
  private var registering = false

  private var receipts = TapReceipts()

  public init() {}

  /// The scene and center delegates can both report a single notification.
  public func location(for tap: ExactRemoteTap) -> String? {
    receipts.accept(tap) ? tap.location : nil
  }

  func attach(
    live: @escaping () -> Bool,
    complete: @escaping (Result<Data, Error>) -> Void,
    start: () -> Void
  ) -> (@MainActor @Sendable () -> Void)? {
    readers = readers.filter { $0.value.live() }
    guard !registering || !readers.isEmpty else { return nil }
    let id = UUID()
    readers[id] = Reader(live: live, complete: complete)
    if !registering {
      registering = true
      start()
    }
    return { self.readers[id] = nil }
  }

  public func finish(_ result: Result<Data, Error>) {
    let requests = readers.values
    readers.removeAll()
    registering = false
    for reader in requests where reader.live() { reader.complete(result) }
  }
}
