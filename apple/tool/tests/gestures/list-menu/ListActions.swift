import UIKit

extension UIAccessibility {
  @MainActor static func post(notification: UIAccessibility.Notification, argument: NSObject) {
    if notification == .layoutChanged {
      NotificationCenter.default.post(name: .init("listFocus"), object: argument)
    }
    UIAccessibility.post(notification: notification, argument: argument as Any)
  }
}

@MainActor func checkListActions(
  _ test: AccessibilityChecks, _ host: SessionView, _ scene: Snapshot
) {
  func id(_ name: String) -> UInt32? { scene.all.first { host.testIdentifier($0) == name } }
  func element(_ key: String) -> NSObject? {
    guard let node = id("label-\(key)") else { return nil }
    _ = host.accessibleTree(nil)
    return host.views[node] ?? host.accessObjects[node]?.1
  }
  func tap(_ name: String) {
    (id(name).flatMap { host.views[$0] } as? UIControl)?.sendActions(for: .touchUpInside)
  }
  func invoke(_ key: String, _ name: String) {
    let actions = element(key)?.accessibilityCustomActions ?? []
    let names = actions.map(\.name)
    guard names == ["Archive", "Delete", "Save", "Details", "Pin"],
      let action = actions.first(where: { $0.name == name }),
      action.actionHandler?(action) == true
    else {
      test.failures.append("\(key) offers \(names), could not run \(name)")
      return
    }
  }
  func rejectHeldDelete() {
    guard let held = test.heldDelete, held.actionHandler?(held) == false else {
      test.failures.append("accepted a pending or stale Delete at step \(test.step)")
      return
    }
  }
  func answer(_ button: UInt32) {
    NotificationCenter.default.addObserver(
      test, selector: #selector(test.listFocus(_:)),
      name: .init("listFocus"), object: nil)
    if (try? host.dialogues.press(button)) != true {
      test.failures.append("could not answer the alert")
    }
  }
  guard host.window != nil, let saved = id("saved") else { return test.poll() }
  let choices = [("B", "cancel"), ("B", "accept"), ("D", "accept")]
  func file(_ name: String) {
    guard let action = element(name)?.accessibilityCustomActions?.first,
      action.name == "File \(name)", action.actionHandler?(action) == true
    else {
      test.failures.append("missing File \(name)")
      return
    }
  }
  func filed(_ name: String) -> Bool {
    guard let label = id("saved-\(name)") else { return false }
    return scene.text(label) == "\(name) saved A"
  }
  switch test.step {
  case 0:
    _ = element("D")
    let visits = host.revisionWork["list-action-row"]
    _ = element("B")
    if visits == nil || host.revisionWork["list-action-row"] != visits {
      test.failures.append("reading an unchanged tree revisited the rows")
    }
    tap("mark")
  case 1:
    guard scene.text(saved) == "Archived [*]" else { return test.poll() }
    if host.revisionWork["list-action-row"] != nil {
      test.failures.append("changing an unrelated label revisited the rows")
    }
    file("Right")
  case 2:
    guard filed("Right") else { return test.poll() }
    file("Left")
  case 3:
    guard filed("Left") else { return test.poll() }
    // Retire the capture before UIKit acknowledges it. The next row
    // action must still run, and the refused Save must never run.
    invoke("A", "Save")
    guard let actions = ListActionRows.held(host), actions.afterCapture != nil,
      let session = host.session, let h = host.snapshot?.header
    else {
      test.failures.append("missing pending action")
      return test.finish()
    }
    var ack = ExactSceneAcknowledgement(
      session: h.session, revision: h.revision, generation: h.generation)
    if !exact_session_refuse(session, &ack) { test.failures.append("could not retire capture") }
    let observe = CFRunLoopObserverCreateWithHandler(
      nil, CFRunLoopActivity.beforeWaiting.rawValue, false, CFIndex.max
    ) { _, _ in
      MainActor.assumeIsolated {
        if host.failure == nil || actions.waiting || actions.afterCapture != nil {
          test.failures.append("refused frame retained the row action")
        }
        host.failure = nil
      }
    }
    CFRunLoopAddObserver(CFRunLoopGetMain(), observe, .commonModes)
  case 4:
    if scene.text(saved) != "Archived [*]" { test.failures.append("ran a refused Save") }
    invoke("D", "Save")
  case 5:
    guard scene.text(saved) == "Archived [D]" else { return test.poll() }
    invoke("D", "Save")
  case 6:
    guard host.postedRuns == 0, let info = id("info") else { return test.poll() }
    // The press leaves the label unchanged and UIKit cannot present the alert.
    let controller = host.dialogues.controllers.removeValue(forKey: info)
    invoke("D", "Details")
    host.dialogues.controllers[info] = controller
  case 7:
    guard host.postedRuns == 0 else { return test.poll() }
    invoke("B", "Archive")
  case 8:
    guard scene.text(saved) == "Archived [A,B,C]" else { return test.poll() }
    invoke("B", "Pin")
  case 9:
    guard scene.text(saved) == "Archived [B]" else { return test.poll() }
    tap("clear")
    test.waitingFor = scene.header.revision
  case 10, 12, 14:
    let index = (test.step - 10) / 2
    guard test.records.count == index else { return test.poll() }
    if index == 0 {
      let cover = ListActionCover()
      cover.modalPresentationStyle = .overFullScreen
      host.dialogues.owner()?.present(cover, animated: false)
      cover.hold = true
    }
    let key = choices[index].0
    test.heldDelete = element(key)?.accessibilityCustomActions?.first { $0.name == "Delete" }
    invoke(key, "Delete")
    rejectHeldDelete()
  case 11, 13, 15:
    let index = (test.step - 11) / 2
    if let cover = host.dialogues.owner() as? ListActionCover, cover.hold {
      guard host.postedRuns == 0 else { return test.poll() }
      if !host.dialogues.presented.isEmpty { test.failures.append("presented during a transition") }
      rejectHeldDelete()
      cover.hold = false
      host.dialogues.retryPendingShows()
      return test.poll()
    }
    let (key, response) = choices[index]
    guard let dialog = id("confirm"),
      let alert = host.dialogues.controllers[dialog] as? UIAlertController,
      !alert.isBeingPresented, alert.view.window != nil, let button = id(response)
    else { return test.poll() }
    if host.dialogues.presented.count != 1 || alert.title != "Delete \(key)?"
      || alert.message != "Request \(index + 1)"
    {
      test.failures.append("unexpected alert \(alert.title ?? "") / \(alert.message ?? "")")
    }
    answer(button)
  case 16:
    guard test.records.count == 3 else { return test.poll() }
    rejectHeldDelete()
    invoke("C", "Details")
  case 17:
    guard let dialog = id("info"),
      let alert = host.dialogues.controllers[dialog] as? UIAlertController,
      !alert.isBeingPresented, alert.view.window != nil, let button = id("done")
    else { return test.poll() }
    answer(button)
  case 18:
    guard test.records.count == 4 else { return test.poll() }
    tap("conceal")
    test.waitingFor = scene.header.revision
  case 19:
    if element("C")?.accessibilityCustomActions?.isEmpty == false { test.failures.append("hidden") }
    tap("conceal")
    test.waitingFor = scene.header.revision
  case 20:
    if element("C")?.accessibilityCustomActions?.count != 5 { test.failures.append("unhidden") }
    // Deliver Lock with the capture, after VoiceOver read the enabled action.
    guard let lock = id("lock").flatMap(scene.nativeTarget), host.postNativeInput(lock, .activate)
    else {
      test.failures.append("could not queue Lock")
      return test.finish()
    }
    invoke("C", "Details")
    if ListActionRows.held(host)?.afterCapture == nil { test.failures.append("no capture frame") }
  default:
    if !host.dialogues.presented.isEmpty || host.dialogues.hasPendingShow {
      test.failures.append("opened disabled Details")
    }
    if element("C")?.accessibilityCustomActions?.isEmpty == false { test.failures.append("locked") }
    return test.finish()
  }
  if !test.failures.isEmpty { return test.finish() }
  test.step += 1
  test.poll()
}

extension AccessibilityChecks {
  @objc func listFocus(_ note: Notification) {
    NotificationCenter.default.removeObserver(self, name: note.name, object: nil)
    records.append(["focus": (note.object as? NSObject)?.accessibilityLabel ?? ""])
  }
}

// Hold the presenter until the command's revision has been acknowledged.
@MainActor private final class ListActionCover: UIViewController {
  var hold = false
  override var isBeingPresented: Bool { hold || super.isBeingPresented }
}
