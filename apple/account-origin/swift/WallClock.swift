extension AccountOriginStartup {
  func sceneDidBecomeActive(_ scene: UIScene) {
    refreshWallClock(self, clockChanged: false)
  }
}

@MainActor
func stopObservingWallClock(_ screen: AccountOriginStartup) {
  for name in wallClockNotifications {
    NotificationCenter.default.removeObserver(screen, name: name, object: nil)
  }
}
