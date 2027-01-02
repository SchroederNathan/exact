import UIKit

/// The opening attempt belongs to the app. UIKit may disconnect its first scene
/// before the writer supplies the first read.
@MainActor final class OriginScenes: OriginStartup {
  private static let key = unsafeBitCast(OriginScenes.self, to: UnsafeRawPointer.self)
  private let members = NSHashTable<LocalScene>.weakObjects()
  private var opening = false
  private var nextID: UInt64 = 0

  static func current() -> OriginScenes? {
    objc_getAssociatedObject(UIApplication.shared.delegate!, key) as? OriginScenes
  }

  static func shared() -> OriginScenes {
    let app = UIApplication.shared.delegate!
    if let scenes = current() { return scenes }
    let scenes = OriginScenes()
    objc_setAssociatedObject(app, key, scenes, .OBJC_ASSOCIATION_RETAIN_NONATOMIC)
    return scenes
  }

  private var owner: UnsafeMutableRawPointer? {
    members.allObjects.lazy.compactMap { $0.collectionSession }.first
  }

  func add(_ scene: LocalScene) {
    guard !members.contains(scene) else { return }
    members.add(scene)
    if let owner {
      attach(scene, to: owner)
    } else if !opening {
      opening = true
      begin(viewport: scene.viewport)
    }
  }

  func remove(_ scene: LocalScene) {
    members.remove(scene)
    finishIfEmpty()
  }

  private func finishIfEmpty() {
    if !opening && members.allObjects.isEmpty {
      closeCollectionDelivery(self)
      objc_setAssociatedObject(
        UIApplication.shared.delegate!, Self.key, nil, .OBJC_ASSOCIATION_RETAIN_NONATOMIC)
    }
  }

  private func attach(_ scene: LocalScene, to raw: UnsafeMutableRawPointer) {
    let viewport = scene.viewport
    nextID += 1
    guard
      let joined = exact_origin_view_join(
        raw, nextID, Float(viewport.size.width),
        Float(viewport.size.height), viewport.font, measureStyledText)
    else {
      scene.show(stringBytes { exact_session_error(raw, $0) }, retry: ExactOriginNever)
      return
    }
    scene.mount(joined, viewport, nextID)
  }

  override func distribute(
    _ raw: UnsafeMutableRawPointer, viewport: (size: CGSize, font: Float), id: Int
  ) -> Bool {
    opening = false
    let scenes = members.allObjects
    guard let first = scenes.first else {
      exact_session_free(raw)
      finishIfEmpty()
      return true
    }
    nextID = UInt64(id)
    for scene in scenes.dropFirst() { attach(scene, to: raw) }
    first.mount(raw, viewport, UInt64(id))
    return true
  }

  override func woke(_ token: Int) {
    if opening { return super.woke(token) }
    guard let owner else { return }
    exact_origin_session_pump(owner)
    for scene in members.allObjects {
      if let host = scene.mounted { host.take() }
    }
  }

  override func show(_ message: String, retry: ExactOriginRetry) {
    opening = false
    finishIfEmpty()
    for scene in members.allObjects { scene.show(message, retry: retry) }
  }

  static func open(askedBy page: SessionView) {
    let app = UIApplication.shared
    let current = app.connectedScenes.first { ($0.delegate as? LocalScene)?.mounted === page }
    var opened = false
    while let raw = page.session {
      var url: UnsafePointer<UInt8>?
      var target: UnsafePointer<UInt8>?
      var length = 0
      var targetLength = 0
      var reuse = false
      var epoch: UInt64 = 0
      let kind = exact_origin_view_take_window_intent(
        raw, &url, &length, &target, &targetLength, &reuse, &epoch)
      if kind == 0 { return }
      if kind == 1 {
        let place = String(decoding: UnsafeBufferPointer(start: url, count: length), as: UTF8.self)
        guard app.supportsMultipleScenes else {
          DispatchQueue.main.async { [weak page] in page?.open(place) }
          continue
        }
        let shown =
          reuse
          ? app.connectedScenes.first {
            guard let raw = ($0.delegate as? LocalScene)?.mounted?.session else { return false }
            return stringBytes { exact_session_url(raw, $0) } == place
          } : nil
        if let shown {
          app.requestSceneSessionActivation(
            shown.session, userActivity: nil, options: nil, errorHandler: nil)
          opened = opened || shown !== current
          continue
        }
        let activity = NSUserActivity(activityType: "exact.window.open")
        activity.isEligibleForHandoff = false
        activity.userInfo = ["exactUrl": place]
        activity.requiredUserInfoKeys = ["exactUrl"]
        activity.targetContentIdentifier = "exact.window.open " + UUID().uuidString
        app.requestSceneSessionActivation(
          nil, userActivity: activity, options: nil, errorHandler: nil)
        opened = true
      } else if let current,
        opened || app.openSessions.count(where: { $0.role == .windowApplication }) > 1
      {
        app.requestSceneSessionDestruction(current.session, options: nil, errorHandler: nil)
      }
    }
  }
}

@MainActor final class LocalScene: OriginStartup {
  private var number: UInt64 = 0
  override var identity: UInt64 { number }
  override var isFirstScene: Bool { OriginScenes.current()?.openingIdentity == number }
  var viewport: (size: CGSize, font: Float) {
    (view.safeAreaLayoutGuide.layoutFrame.size, bodyFont)
  }

  override func scene(
    _ scene: UIScene, willConnectTo session: UISceneSession, options: UIScene.ConnectionOptions
  ) {
    let conditions = UISceneActivationConditions()
    conditions.canActivateForTargetContentIdentifierPredicate = NSPredicate(
      format: "NOT (self BEGINSWITH %@)", "exact.window.open ")
    scene.activationConditions = conditions
    super.scene(scene, willConnectTo: session, options: options)
  }

  override func begin(viewport predicted: (size: CGSize, font: Float)? = nil) {
    guard hasPositiveLayout else { return }
    startAttempt()
    OriginScenes.shared().add(self)
  }

  func mount(_ raw: UnsafeMutableRawPointer, _ viewport: (size: CGSize, font: Float), _ id: UInt64)
  {
    number = id
    receive(raw, viewport: viewport)
  }

  override func show(_ message: String, retry: ExactOriginRetry) {
    OriginScenes.current()?.remove(self)
    super.show(message, retry: retry)
  }

  override func sceneDidDisconnect(_ scene: UIScene) {
    // A press posts its run to the next main queue turn. Disposal cancels that
    // callback, so run the queued input before surrendering this membership.
    if let mounted, let raw = mounted.session {
      if !exact_session_run(raw) {
        NSLog("Cannot finish collection input. %@", mounted.sessionError())
      }
      releaseCollectionDelivery(mounted)
    }
    OriginScenes.current()?.remove(self)
    super.sceneDidDisconnect(scene)
  }
}

func originSceneDelegate(_: OriginStartup.Type) -> AnyClass { LocalScene.self }

private func releaseCollectionDelivery(_: some UIView) {}
private func closeCollectionDelivery(_: some UIViewController) {}
