import ExactModules
import Foundation
import UIKit

@MainActor public protocol ExactAPNsDelegate: AnyObject {
  var apns: ExactRemoteNotifications? { get }
}

extension ExactModuleContext {
  /// Register without prompting for permission. The app decides when to ask for alerts.
  public func remoteNotificationToken(for call: CallContext) async throws -> Data {
    _ = try sdk(call, grant: "notifications.push")
    guard let registration = (UIApplication.shared.delegate as? any ExactAPNsDelegate)?.apns else {
      throw ModuleCallError.declaredRefusal(reason: "APNs registration is unavailable")
    }
    return try await withSDKResult(call, facility: "notifications.push") { reply in
      let cancel = registration.attach(
        live: { [weak self] in
          guard let self else { return false }
          return (try? self.sdk(call, grant: "notifications.push")) != nil
        },
        complete: { result in
          switch result {
          case .success(let token): reply.send(token)
          case .failure(let error): reply.fail(error)
          }
        },
        start: { UIApplication.shared.registerForRemoteNotifications() })
      guard let cancel else { throw ModuleCallError.busy(resource: "notifications.push") }
      let timeout = after(20_000) {
        cancel()
        reply.fail(URLError(.timedOut))
      }
      return {
        timeout.stop()
        cancel()
      }
    }
  }
}
