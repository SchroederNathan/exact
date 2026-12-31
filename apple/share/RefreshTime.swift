import UIKit

func accountLeaseRoot(_ bundle: Bundle) -> String? {
  FileManager.default.containerURL(forSecurityApplicationGroupIdentifier: shareGroup)?.path ?? ""
}

/// A player can switch to the sender while the app owns the refresh. Ask iOS for time to
/// commit the rotation so the extension can use it before its deadline.
func linkAccountRefresh(_ entries: inout AccountOriginEntries) {
  let pump = entries.pump
  let free = entries.free
  var refreshing = false
  var time = UIBackgroundTaskIdentifier.invalid
  func finish() {
    guard time != .invalid else { return }
    UIApplication.shared.endBackgroundTask(time)
    time = .invalid
  }
  entries.pump = { origin in
    let changed = pump(origin)
    let active = exact_account_origin_refreshing(origin)
    if active != refreshing {
      refreshing = active
      if active {
        time = UIApplication.shared.beginBackgroundTask(withName: "Refresh shared login") {
          finish()
        }
      } else {
        finish()
      }
    }
    return changed
  }
  entries.free = { origin in
    finish()
    free(origin)
  }
}
