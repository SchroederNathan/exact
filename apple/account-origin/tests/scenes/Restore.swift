import UIKit

typealias Raw = UnsafeMutableRawPointer
func exact_session_free(_: Raw) {}
@_cdecl("exact_account_origin_login") func login(_: Raw) -> UInt32 { 1 }
func exact_account_view_waiting_for_login(_ raw: Raw) -> Bool { Int(bitPattern: raw) == 1 }
func exact_account_view_export_nav() {}
func exact_account_view_restore_nav() {}
func accountOriginRecord() -> String { "" }
func accountOriginAuthorize(_: SessionView, _: String, _: String, _: (Int32, String?) -> Void) {}

extension AccountOriginEntries {
  static func linked(
    record: String, support: String, appId: String, viewport: (Float, Float, Float),
    measure: @escaping ExactMeasure
  ) -> Self { fatalError("the test supplies the mounts") }
}

struct UIApplication {
  static let significantTimeChangeNotification = UIKit.UIApplication
    .significantTimeChangeNotification
  static let shared = UIApplication()
  var delegate: Any? { nil }
  enum State { case active }
  var applicationState: State { .active }
  static let protectedDataDidBecomeAvailableNotification = Notification.Name("unlock")
  static let didBecomeActiveNotification = Notification.Name("active")
}

func exact_account_view_refresh_wall_clock(_ raw: Raw, _ changed: Bool) -> Int32 {
  precondition(Int(bitPattern: raw) == 3)
  return changed ? 1 : 0
}

@main struct Restore {
  @MainActor static func main() {
    let owner = AccountOriginStartup()
    let center = NotificationCenter.default
    func drain() {
      var drained = false
      DispatchQueue.main.async { drained = true }
      while !drained { RunLoop.main.run(mode: .default, before: .distantFuture) }
    }
    for urls in [[], ["exact3:///"], ["callback:/done"], ["exact3:///a", "exact3:///b"]] {
      let connection = Connection()
      connection.urls = Set(urls.map { unsafeBitCast(Context($0), to: UIOpenURLContext.self) })
      owner.prepareLaunch(
        unsafeBitCast(connection, to: UISceneSession.self),
        unsafeBitCast(connection, to: UIScene.ConnectionOptions.self))
      let scene = unsafeBitCast(NSObject(), to: UIWindowScene.self)
      let saved = urls == ["exact3:///"] ? nil : connection.stateRestorationActivity
      guard owner.stateRestorationActivity(for: scene) === saved else {
        fputs("Unexpected activity at launch with \(urls)\n", stderr)
        exit(2)
      }
      owner.mount(Raw(bitPattern: 1))
      guard owner.mounted!.restored == nil, owner.stateRestorationActivity(for: scene) === saved
      else { exit(3) }
      owner.mount(nil)
      owner.mount(Raw(bitPattern: 2))
      guard owner.mounted!.restored === saved else { exit(4) }
      center.post(name: .NSSystemTimeZoneDidChange, object: nil)
      owner.mount(Raw(bitPattern: 3))
      guard let view = owner.mounted, view.restored == nil else { exit(5) }
      drain()
      precondition(view.updates == 1)
      owner.sceneDidBecomeActive(scene)
      precondition(view.updates == 1)
      for name in [
        UIKit.UIApplication.significantTimeChangeNotification, .NSSystemTimeZoneDidChange,
        NSLocale.currentLocaleDidChangeNotification,
      ] {
        let before = view.updates
        center.post(name: name, object: nil)
        drain()
        guard view.updates == before + 1 else {
          print("\(name.rawValue) delivered \(view.updates - before) updates")
          exit(6)
        }
      }
      owner.sceneDidDisconnect(scene)
      center.post(name: .NSSystemTimeZoneDidChange, object: nil)
      drain()
      precondition(owner.mounted == nil && view.updates == 4)
    }
    print("Account scene restored")
  }
}
