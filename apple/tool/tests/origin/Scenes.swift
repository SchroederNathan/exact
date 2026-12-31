import UIKit

@MainActor func observeLocalScenes(_ startup: OriginStartup, _ event: String) {
  guard event == "mounted", CommandLine.arguments.contains("--local-scenes"),
    let first = startup as? LocalScene, first.identity == 1,
    first.window?.windowScene?.delegate === first
  else { return }
  Task { @MainActor in
    let check = LocalNotes()
    do {
      try await check.run(first)
      check.write(UIApplication.shared.supportsMultipleScenes ? "restored" : "in place")
    } catch {
      check.write((error as? LocalNotes.Failure)?.reason ?? String(describing: error))
    }
  }
}

// Lend the two UIKit objects their connection-time getters.
@objcMembers private final class ReturningScene: NSObject {
  var stateRestorationActivity: NSUserActivity?
  var userActivities = Set<NSUserActivity>()
  @objc(URLContexts) var urlContexts = Set<UIOpenURLContext>()
  var shortcutItem: UIApplicationShortcutItem?
}

@MainActor private struct LocalNotes {
  struct Failure: Error { let reason: String }

  func write(_ result: String) {
    let file = URL.documentsDirectory.appendingPathComponent("scenes.json")
    try! JSONEncoder().encode(["result": result]).write(to: file, options: .atomic)
  }

  func wait(_ reason: String, _ ready: () -> Bool) async throws {
    let deadline = ContinuousClock.now + .seconds(15)
    while !ready() {
      guard ContinuousClock.now < deadline else { throw Failure(reason: reason) }
      try await Task.sleep(for: .milliseconds(50))
    }
  }

  func ids(_ scene: LocalScene) -> [String] {
    scene.mounted?.testIdentifiers.names.values.map(\.value) ?? []
  }

  func press(_ scene: LocalScene, _ name: String) throws {
    guard let page = scene.mounted, let snapshot = page.snapshot,
      let id = page.testIdentifiers.names.first(where: { $0.value.value == name })?.key,
      let node = snapshot.node(id)
    else { throw Failure(reason: "Missing \(name) in \(ids(scene))") }
    page.dispatchPress(id, generation: node.generation, snapshot: snapshot)
  }

  func tap(_ scene: LocalScene, _ name: String) async throws {
    try press(scene, name)
    await withCheckedContinuation { continuation in
      DispatchQueue.main.async { continuation.resume() }
    }
    try await wait("present " + name) { scene.mounted?.acknowledgement == nil }
  }

  func rows(_ scene: LocalScene) -> [String] {
    ids(scene).filter { $0.hasPrefix("open-") }.sorted()
  }

  func run(_ first: LocalScene) async throws {
    try await wait("first read") { ids(first).contains("add") }
    let launch = stringBytes { exact_session_url(first.mounted!.session!, $0) }
    guard launch == "/note" else {
      throw Failure(reason: "launch " + launch)
    }
    if !UIApplication.shared.supportsMultipleScenes {
      try press(first, "new")
      try await wait("open in place") {
        stringBytes { exact_session_url(first.mounted!.session!, $0) } == "/"
      }
      return
    }
    let acceptsNew = first.window!.windowScene!.activationConditions
      .canActivateForTargetContentIdentifierPredicate.evaluate(with: "exact.window.open new")
    if acceptsNew { throw Failure(reason: "existing scene accepts a new window request") }
    try press(first, "new")
    func other() -> LocalScene? {
      UIApplication.shared.connectedScenes.compactMap { $0.delegate as? LocalScene }
        .first { $0 !== first }
    }
    try await wait("second scene") { other().map { ids($0).contains("add") } == true }
    let second = other()!
    guard ids(second).contains("selected--open") else {
      throw Failure(reason: "new scene inherited a selection")
    }
    for (scene, draft) in [(first, "a"), (second, "b")] {
      try await tap(scene, draft)
      try press(scene, "add")
    }
    let both = [first, second]
    try await wait("two adds") { both.allSatisfy { rows($0) == ["open-A", "open-B"] } }
    for (scene, name) in [(first, "A"), (second, "B")] {
      try await tap(scene, "open-" + name)
      try await tap(scene, name.lowercased() + name.lowercased())
    }
    try press(first, "save")
    try press(second, "save")
    let saved = ["open-AA", "open-BB"]
    try await wait("two saves") { both.allSatisfy { rows($0) == saved } }
    try await tap(second, "collapse")
    guard let windowScene = second.window?.windowScene,
      let record = second.stateRestorationActivity(for: windowScene),
      let selection = ids(second).first(where: { $0.hasSuffix("-closed") }),
      let otherSelection = ids(first).first(where: { $0.hasSuffix("-open") }),
      otherSelection != "selected--open",
      otherSelection != selection.replacingOccurrences(of: "-closed", with: "-open")
    else { throw Failure(reason: "missing independent selection") }
    second.sceneDidDisconnect(windowScene)
    let fresh = LocalScene()
    let returningScene = ReturningScene()
    returningScene.stateRestorationActivity = record
    fresh.scene(
      windowScene, willConnectTo: unsafeBitCast(returningScene, to: UISceneSession.self),
      options: unsafeBitCast(returningScene, to: UIScene.ConnectionOptions.self))
    guard let window = fresh.window else { throw Failure(reason: "no returning window") }
    defer { window.windowScene = nil }
    try await wait("restored selection, route and rows") {
      guard let raw = fresh.mounted?.session else { return false }
      return ids(fresh).contains(selection) && ids(first).contains(otherSelection)
        && rows(fresh) == saved
        && stringBytes { exact_session_url(raw, $0) } == "/note"
    }
    try await tap(first, "done")
    try await tap(first, "a")
    try press(first, "add")
    first.sceneDidDisconnect(first.window!.windowScene!)
    let expected = ["open-A"] + saved
    try await wait("departing edit") { rows(fresh) == expected }
    fresh.sceneDidDisconnect(windowScene)

    // Disconnect before the main queue can deliver the opening writer's wake.
    func reopen() -> LocalScene {
      let scene = LocalScene()
      scene.window = window
      window.rootViewController = scene
      window.layoutIfNeeded()
      scene.view.layoutIfNeeded()
      return scene
    }
    let leaving = reopen()
    guard leaving.hasPositiveLayout, leaving.mounted == nil else {
      throw Failure(reason: "missed the opening attempt")
    }
    leaving.sceneDidDisconnect(windowScene)
    let returning = reopen()
    defer { returning.sceneDidDisconnect(windowScene) }
    try await wait("reopened store") { rows(returning) == expected }

    // A late history gesture and dismissal cannot move a newly opened window.
    let raw = returning.mounted!.session!
    guard exact_session_set_split_width(raw, 1, 360) >= 0,
      exact_session_set_modal_bounds(raw, 1, -1, 200) == -1,
      exact_session_set_modal_bounds(raw, 0, 0, 0) == 0,
      exact_session_traverse(raw, ExactSceneAcknowledgement(), 1, 42, 41),
      exact_session_dismiss_modal(raw, 42, 1), exact_session_run(raw),
      stringBytes({ exact_session_url(raw, $0) }) == "/"
    else { throw Failure(reason: "stale navigation after reopen") }
  }
}
