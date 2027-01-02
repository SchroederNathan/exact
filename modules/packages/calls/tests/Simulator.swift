import AVFAudio
import ExactAppModules
import UIKit

@MainActor public func simulateCall(
  _ module: ExactModule, connect: (@MainActor (UIWindow) -> Void)? = nil
) {
  precondition(UIApplication.shared.connectedScenes.isEmpty, "scene before push")
  let receiver = (module as! ExactCallsModule).receiver!
  let id = UUID(uuidString: "04d6934d-e146-488f-b671-5bb609bfdf29")!
  let kit = receiver.provider
  let history = Bundle.main.url(forResource: "origin", withExtension: "plan") != nil
  let defaults = UserDefaults.standard
  defaults.removeObject(forKey: "decline")
  if history {
    defaults.removeObject(forKey: "fresh")
    // A process started by simctl spawn can use a cache outside the app container.
    let cache = try! FileManager.default.url(
      for: .cachesDirectory, in: .userDomainMask, appropriateFor: nil, create: true)
    let saved = Data(base64Encoded: CommandLine.arguments[2])!
    try! saved.write(to: cache.appendingPathComponent("exact-kept.bin"))
    defaults.set(0, forKey: "starts")
    let support = try! FileManager.default.url(
      for: .applicationSupportDirectory, in: .userDomainMask, appropriateFor: nil, create: true)
    let path = support.appendingPathComponent("Origin")
    // A file where the database directory should be forces the real writer to refuse.
    try! Data().write(to: path, options: .withoutOverwriting)
    let blocked = UUID()
    receiver.registry.send(["id": blocked.uuidString, "displayName": "Office", "video": false]) {}
    precondition(kit.reports.first?.0 == blocked && kit.ended.isEmpty)
    kit.reports[0].2(nil)
    let deadline = Date().addingTimeInterval(10)
    while kit.ended.isEmpty && Date() < deadline {
      RunLoop.main.run(mode: .tracking, before: deadline)
    }
    precondition(kit.ended == [blocked])
    try! FileManager.default.removeItem(at: path)
    kit.reports.removeAll()
  }
  receiver.registry.send(["id": id.uuidString, "displayName": "Front desk", "video": false]) {}
  kit.reports[0].2(nil)
  receiver.provider(kit, perform: CXAnswerCallAction(id))
  receiver.provider(kit, didActivate: AVAudioSession.sharedInstance())
  let other = UUID(uuidString: "04d6934d-e146-488f-b671-5bb609bfdf30")!
  receiver.registry.send(["id": other.uuidString, "displayName": "Office", "video": false]) {}
  kit.reports[1].2(nil)
  receiver.provider(kit, perform: CXEndCallAction(other))
  // Deliver the call actions in one turn. Waiting between them lets UIKit
  // connect the foreground scene while the server acknowledges the first call.
  let deadline = Date().addingTimeInterval(10)
  while (!defaults.bool(forKey: "decline") || (history && !defaults.bool(forKey: "fresh")))
    && Date() < deadline
  {
    RunLoop.main.run(mode: .tracking, before: deadline)
  }
  precondition(!history || defaults.bool(forKey: "fresh"), "no HTTP answer before adoption")
  receiver.provider(kit, didDeactivate: AVAudioSession.sharedInstance())
  Task { @MainActor in
    // A process started by simctl spawn has no scene request from SpringBoard.
    let adopted = connect.map { mount in
      let window = UIWindow(frame: UIScreen.main.bounds)
      mount(window)
      window.isHidden = false
      window.layoutIfNeeded()
      return window
    }
    while true {
      let scenes = UIApplication.shared.connectedScenes.compactMap { $0 as? UIWindowScene }
      if let window = adopted ?? scenes.first?.keyWindow, let root = window.rootViewController {
        root.view.layoutIfNeeded()
        if history {
          @MainActor func labels(_ view: UIView) -> [String] {
            if let text = (view as? UILabel)?.text { return [text] }
            return view.subviews.flatMap(labels)
          }
          let rows = labels(root.view).sorted()
          NSLog("First window layout %@", rows)
          precondition(rows == ["Fresh", "Saved", "answer", "decline", "incoming", "incoming"])
          precondition(defaults.integer(forKey: "starts") == 2, "database reopened at adoption")
        }
        receiver.provider(kit, perform: CXEndCallAction(id))
        return
      }
      try? await Task.sleep(for: .milliseconds(50))
    }
  }
}
