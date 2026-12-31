/// An empty toolbar normally reserves the window buttons' position. A fullscreen page
/// that draws its own controls needs only the title bar.
@MainActor func reservedMacToolbar(
  _ window: NSWindow, current: NSToolbar?, fallback: NSToolbar
) -> NSToolbar? {
  guard let host = (window as? ExactWindow)?.sessionView, let scene = host.snapshot
  else { return current }
  let pages = host.routeRoots.toolbarRoutes
  let hidden = scene.entries.contains { entry in
    entry.presentation == ScenePresentation.fullscreen.rawValue && pages.contains(entry.node)
      && (scene.row(entry.node, .chrome) as ExactSceneChrome?)?.mode == 1
  }
  return hidden ? nil : current ?? fallback
}

// AppKit can restore the toolbar from before the window entered its own full-screen Space.
@MainActor private func restoreWindowToolbar(_ window: ExactWindow) {
  guard let host = window.sessionView, let scene = host.snapshot,
    let toolbar = host.toolbarHostStorage as? MacToolbarHost
  else { return }
  let roots = host.routeRoots
  installMacToolbar(
    host, scene, window, toolbar, toolbar, roots.toolbarRoutes, roots.showBack, roots.backRoute)
}
