import UIKit

private final class PendingLink {
  static let key = unsafeBitCast(PendingLink.self, to: UnsafeRawPointer.self)
}

extension OriginStartup {
  fileprivate func receiveLink(_ url: String) {
    _ = takeOriginRecord(self)
    if let mounted, mounted.window != nil {
      mounted.open(url)
    } else {
      objc_setAssociatedObject(self, PendingLink.key, url, .OBJC_ASSOCIATION_COPY_NONATOMIC)
    }
  }

  @objc func scene(_ scene: UIScene, openURLContexts contexts: Set<UIOpenURLContext>) {
    if contexts.count == 1, let raw = contexts.first?.url.absoluteString,
      let route = appProtocolRoute(raw)
    {
      receiveLink(route)
    }
  }

  @objc func scene(_ scene: UIScene, continue activity: NSUserActivity) {
    if let url = destination(activity) { receiveLink(url) }
  }
}

private func destination(_ activity: NSUserActivity) -> String? {
  if activity.activityType == "exact.window.open" {
    guard let url = activity.userInfo?["exactUrl"] as? String, !url.isEmpty else { return nil }
    return url
  }
  return activity.webpageURL?.absoluteString
}

@MainActor func connectOriginRoute(
  _ owner: OriginStartup, _ session: UISceneSession, _ options: UIScene.ConnectionOptions
) {
  let launch = (UIApplication.shared.delegate as? AppDelegate)?.takeLaunchURL()
  let raw =
    options.urlContexts.first?.url.absoluteString
    ?? options.userActivities.lazy.compactMap(destination).first ?? launch
  if options.urlContexts.count <= 1, let raw, let url = appProtocolRoute(raw) {
    owner.receiveLink(url)
  } else {
    keepOriginRecord(owner, session, options)
  }
}

@MainActor func takeOriginLink(_ owner: OriginStartup) -> String? {
  let key = PendingLink.key
  defer { objc_setAssociatedObject(owner, key, nil, .OBJC_ASSOCIATION_ASSIGN) }
  return objc_getAssociatedObject(owner, key) as? String
}

private func appProtocolRoute(_ raw: some StringProtocol) -> String? { String(raw) }
