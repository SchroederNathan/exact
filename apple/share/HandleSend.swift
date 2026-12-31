import Foundation

extension Controller {
  /// The request of a share handler, with what the build read from share.ts.
  nonisolated static func send(_ reply: Data, _ deadline: ShareDeadline) async -> ShareAnswer? {
    func info<T>(_ key: String) -> T? { Bundle.main.object(forInfoDictionaryKey: key) as? T }
    let sender = SealedRequest(
      origins: info("ExactShareOrigins") ?? [], secrets: info("ExactShareSecrets") ?? [],
      session: info("ExactShareSession"), service: info("ExactShareSecretService") ?? "")
    return await post(sender, reply, deadline, Controller.self)
  }

  private nonisolated static func post<T>(
    _ sender: SealedRequest, _ reply: Data, _ deadline: ShareDeadline, _: T
  ) async -> ShareAnswer? {
    guard let budget = deadline.budget() else { return nil }
    return await sender.send(reply, milliseconds: budget, limit: shareLimit)
  }
}
