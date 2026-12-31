import UIKit

typealias IconScreen = AccountOriginStartup
func holdIconRow(_: IconScreen, _: UIApplicationShortcutItem) {}
@MainActor func pressIconRow(_ screen: IconScreen, _ item: UIApplicationShortcutItem) -> Bool {
  guard let name = item.userInfo?["button"] as? String else { return false }
  UIApplication.shared.presses.append(name)
  return true
}

typealias Raw = UnsafeMutableRawPointer
func exact_session_free(_: Raw) {}
@_cdecl("exact_account_origin_login") func login(_: Raw) -> UInt32 { 2 }
func accountOriginRecord() -> String { "" }
func accountOriginAuthorize(_: SessionView, _: String, _: String, _: (Int32, String?) -> Void) {}

@MainActor final class UIApplication {
  static let shared = UIApplication()
  let delegate: Any = AppDelegate()
  let launch = AppModuleHost()
  var reader = AppModuleHost()
  weak var readerView: SessionView?
  enum State { case active, background }
  let applicationState = State.background
  static let protectedDataDidBecomeAvailableNotification = Notification.Name("unlock")
  static let didBecomeActiveNotification = Notification.Name("active")

  var begins = 0
  var mount: UInt64 = 0
  var refusal: String?
  var busy = false
  var presses = [String]()
  var reads = 0
  var signedOut = false
}

extension AccountOriginEntries {
  @MainActor static func linked(
    record: String, support: String, appId: String, viewport: (Float, Float, Float),
    measure: @escaping ExactMeasure
  ) -> Self {
    let app = UIApplication.shared
    return AccountOriginEntries(
      begin: { host, _ in
        app.begins += 1
        host.release!(host.context)
        return Raw(bitPattern: 1)!
      }, pump: { _ in false }, mount: { _ in app.mount }, view: { _ in Raw(bitPattern: 2) },
      refused: { _ in app.refusal }, protectedData: { _ in }, deadline: { _ in .max },
      free: { _ in }, authorized: { _, _, _, _ in }, answered: { _, _, _, _ in }, bodyCeiling: 64)
  }
}

@MainActor func exact_account_view_registration(
  _ raw: Raw, _ size: UnsafeMutablePointer<Int>
) -> UnsafePointer<UInt8>? {
  guard !UIApplication.shared.busy else { return nil }
  UIApplication.shared.reads += 1
  let key: StaticString = UIApplication.shared.signedOut ? "" : "login"
  size.pointee = key.utf8CodeUnitCount
  return key.utf8Start
}

@MainActor final class AppModuleHost {
  let calls = ExactCallsModule()
  static func attached(to: AppDelegate) -> AppModuleHost? { UIApplication.shared.launch }
  static func owned(by view: SessionView) -> AppModuleHost {
    let app = UIApplication.shared
    if app.readerView !== view {
      app.readerView = view
      app.reader = AppModuleHost()
    }
    return app.reader
  }
  var audio = [Bool]()
  func module(_ type: ExactModule.Type) -> ExactModule? { calls }
}
func ExactCallsProvider() -> ExactModule.Type { ExactCallsModule.self }
extension SessionView {
  func pumpAppModules() {}
}

@main struct AccountCalls {
  @MainActor static func main() async throws {
    let app = UIApplication.shared
    DispatchQueue.main.asyncAfter(deadline: .now() + 15) { exit(10) }
    setenv("ActivePrewarm", "1", 1)
    let module = app.launch.calls
    module.launch()
    requireCallRegistration(module)
    var audio = [Bool]()
    configureCallReceiver(
      module, open: { openCallSession(app.launch, failed: $0) },
      audio: { _, active in
        audio.append(active)
        if let host = accountCallHost(app.launch), app.readerView?.session != nil {
          host.audio.append(active)
        }
      })
    let receiver = module.receiver!
    let kit = receiver.provider
    let scene = unsafeBitCast(NSObject(), to: UIScene.self)
    func push(busyAtReply: Bool = false) async -> UUID {
      let id = UUID()
      await withCheckedContinuation { done in
        receiver.registry.send([
          "id": id.uuidString, "displayName": "Desk", "video": true, "registration": "login",
        ]) { done.resume() }
        let report = kit.reports.last!
        precondition(report.0 == id && report.1.localizedCallerName == nil && !report.1.hasVideo)
        if busyAtReply { app.busy = true }
        report.2(nil)
      }
      return id
    }

    // A scene can arrive before layout, and the open can fail after CallKit accepts.
    let first = connectingAccount(AccountOriginStartup())
    first.begin(.zero)
    guard app.begins == 0 else { exit(1) }
    let rejected = await push()
    guard app.begins == 1 && kit.ended.isEmpty else { exit(2) }
    app.refusal = "cannot open"
    first.host!.pump()
    guard kit.ended == [rejected] && kit.updates.isEmpty else { exit(3) }
    first.sceneDidDisconnect(scene)

    // A cold push opens its own origin. The first scene adopts it without another read.
    app.refusal = nil
    let call = await push()
    let sceneDelegate = AccountOriginStartup()
    let startup = connectingAccount(sceneDelegate)
    guard startup !== sceneDelegate && startup !== first && app.begins == 2 else { exit(4) }
    receiver.provider(kit, perform: CXAnswerCallAction(call))
    app.busy = true
    app.mount = 1
    startup.host!.pump()
    guard kit.ended == [rejected] && kit.updates.isEmpty else { exit(5) }
    startup.host!.pump()
    guard kit.ended == [rejected] && app.reader.calls.receiver == nil else { exit(5) }
    app.busy = false
    startup.host!.pump()
    guard kit.updates.map({ $0.0 }) == [call], accountCallHost(app.launch) === app.reader,
      app.reader.calls.receiver === receiver
    else { exit(6) }
    var failures = [String]()
    func check(_ ok: Bool, _ what: String) {
      if !ok { failures.append(what) }
    }
    check(app.reads == 1, "read the login again while binding")

    // Connection options must reach the reader's view without waiting for another mount.
    let view = startup.mounted!
    func connect(_ options: Connection) {
      startup.prepareLaunch(
        unsafeBitCast(options, to: UISceneSession.self),
        unsafeBitCast(options, to: UIScene.ConnectionOptions.self))
    }
    let link = Connection()
    link.urls = [unsafeBitCast(Context("exact3:///chat"), to: UIOpenURLContext.self)]
    connect(link)
    check(view.opened.last == "exact3:///chat" && startup.location.isEmpty, "URL")
    let web = Connection()
    let activity = NSUserActivity(activityType: NSUserActivityTypeBrowsingWeb)
    activity.webpageURL = URL(string: "https://example.org/chat")
    web.userActivities = [activity]
    connect(web)
    check(
      view.opened.last == "https://example.org/chat" && startup.location.isEmpty, "universal link")
    let quick = Connection()
    quick.shortcutItem = UIApplicationShortcutItem(
      type: "exact.link", localizedTitle: "Call", localizedSubtitle: nil, icon: nil,
      userInfo: ["url": "exact3:///call" as NSString])
    connect(quick)
    check(view.opened.last == "exact3:///call", "quick action")
    quick.shortcutItem = UIApplicationShortcutItem(
      type: "exact.button", localizedTitle: "Mute", localizedSubtitle: nil, icon: nil,
      userInfo: ["button": "Mute" as NSString])
    connect(quick)
    check(app.presses == ["Mute"], "quick action button")
    let saved = Connection()
    connect(saved)
    check(
      view.restored === saved.stateRestorationActivity && takeOriginRecord(startup) == nil,
      "restoration")
    let empty = Connection()
    empty.stateRestorationActivity = nil
    connect(empty)
    check(view.opened.count == 4 && startup.mounted === view, "adoption changed the session")

    var stream = app.reader.calls.callEvents(context: CallContext()).makeAsyncIterator()
    for kind in ["incoming", "answer"] {
      let event = try await stream.next()
      guard event?.kind == kind && event?.id == call.uuidString else { exit(7) }
    }
    let session = AVAudioSession()
    app.busy = true
    receiver.provider(kit, didActivate: session)
    check(audio.isEmpty, "unverified activation")
    app.busy = false
    startup.host!.pump()
    check(audio == [true], "lost activation")
    app.busy = true
    receiver.provider(kit, didDeactivate: session)
    check(audio == [true], "unverified deactivation")
    app.busy = false
    startup.host!.pump()
    check(audio == [true, false], "lost deactivation")

    for atReply in [false, true] {
      app.busy = !atReply
      let following = await push(busyAtReply: atReply)
      let stage = atReply ? "reply" : "push"
      startup.host!.pump()
      check(!kit.ended.contains(following) && kit.updates.last?.0 != following, "busy " + stage)
      app.busy = false
      startup.host!.pump()
      startup.host!.pump()
      check(kit.updates.filter { $0.0 == following }.count == 1, "retry " + stage)
      if kit.ended.contains(following) { continue }
      receiver.provider(kit, perform: CXEndCallAction(following))
      for kind in ["incoming", "decline"] {
        let event = try await stream.next()
        guard event?.kind == kind && event?.id == following.uuidString else { exit(8) }
      }
    }
    app.busy = true
    let stale = await push()
    app.signedOut = true
    app.busy = false
    startup.host!.pump()
    check(
      kit.ended.contains(stale) && kit.ended.contains(call) && kit.updates.count == 3,
      "lost login")
    app.signedOut = false
    startup.sceneDidDisconnect(scene)
    guard kit.ended.count == 3 && Set(kit.ended) == [rejected, call, stale],
      accountCallHost(app.launch) == nil && app.reader.calls.receiver == nil
    else { exit(9) }
    // A sign-out before the retry discards the answer, even if the next view
    // presents the same registration.
    app.mount = 0
    let pending = await push()
    receiver.provider(kit, perform: CXAnswerCallAction(pending))
    let next = connectingAccount(AccountOriginStartup())
    app.busy = true
    app.mount = 2
    next.host!.pump()
    app.mount = 0
    next.host!.pump()
    app.mount = 3
    next.host!.pump()
    next.host!.pump()
    app.busy = false
    next.host!.pump()
    check(app.reader.calls.receiver === receiver, "busy retry on a replacement view")
    guard kit.ended.last == pending && kit.updates.count == 3 else { exit(11) }
    let outgoing = app.reader
    let active = await push()
    receiver.provider(kit, perform: CXAnswerCallAction(active))
    receiver.provider(kit, didActivate: session)
    app.mount = 4
    next.host!.pump()
    check(outgoing !== app.reader && outgoing.audio == [true, false], "audio before disposal")
    check(app.reader.audio.isEmpty, "old audio reached the new transport")
    if !failures.isEmpty {
      fputs("Failed: \(failures)\n", stderr)
      exit(12)
    }
    next.sceneDidDisconnect(scene)
    print("Account calls passed")
  }
}
