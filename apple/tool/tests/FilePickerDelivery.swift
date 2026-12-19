import UIKit

private let importRoot = URL(fileURLWithPath: CommandLine.arguments[1], isDirectory: true)

struct NativeTarget {
  var target = (node: UInt32(4), generation: UInt32(2), revision: UInt64(1))
  let authority = NSObject()
}

enum SceneFlag { static let disabled: UInt32 = 1 }
enum SceneNativeEvent { case controlinput, controlchange }
enum SceneTable { case formcontrol }
struct ExactSceneFormControl { var flags: UInt32 = 0 }

final class Snapshot {
  var header = (session: UInt64(9), revision: UInt64(1))
  var generation = UInt32(2)
  var input = NativeTarget()
  func inert(_ id: UInt32) -> Bool { false }
  func acceptsTarget(_ id: UInt32, generation: UInt32) -> Bool {
    id == 4 && self.generation == generation
  }
  func node(_ id: UInt32) -> (generation: UInt32, flags: UInt32)? { (generation, 0) }
  func name(_ id: UInt32) -> String { "Pick" }
  func text(_ id: UInt32) -> String { ".txt" }
  func row<T>(_ id: UInt32, _ table: SceneTable) -> T? { nil }
  func nativeTarget(_ id: UInt32) -> NativeTarget? { input }
}

final class SessionView: UIView {
  var views: [UInt32: UIView] = [:]
  var snapshot: Snapshot? = Snapshot()
  var events: [SceneNativeEvent] = []
  var runs = 0
  var payload: String?
  var acceptCount = 2
  var authority: NSObject?

  func postNativeInput(_ input: NativeTarget, _ kind: SceneNativeEvent, value: String) -> Bool {
    precondition(input.target.revision == snapshot?.header.revision, "stale import revision")
    precondition(input.authority === authority && input.target.node == 4)
    precondition(input.target.generation == snapshot?.generation)
    precondition(events.isEmpty || value == payload)
    payload = value
    events.append(kind)
    return events.count <= acceptCount
  }

  func runPosted(shown: Bool) {
    precondition(shown && events == [.controlinput, .controlchange])
    runs += 1
  }
}

final class PickerOwner: UIViewController {
  var picker: UIDocumentPickerViewController?
  override func present(
    _ presented: UIViewController, animated: Bool, completion: (() -> Void)? = nil
  ) {
    picker = presented as? UIDocumentPickerViewController
  }
}

@main
final class PickerApp: UIResponder, UIApplicationDelegate {
  override init() {
    super.init()
    DispatchQueue.global().asyncAfter(deadline: .now() + 60) { exit(3) }
  }
}

final class PickerScene: UIResponder, UIWindowSceneDelegate {
  var window: UIWindow?

  func scene(
    _ scene: UIScene, willConnectTo session: UISceneSession,
    options: UIScene.ConnectionOptions
  ) {
    let window = UIWindow(windowScene: scene as! UIWindowScene)
    self.window = window
    let owner = PickerOwner()
    window.rootViewController = owner
    window.alpha = 0
    window.isHidden = false
    window.layoutIfNeeded()
    Task {
      do {
        try await checkImport(owner)
        print("PICKER_IMPORT_PASSED")
        exit(0)
      } catch {
        print("Import failed", error)
        exit(2)
      }
    }
  }

  private func checkImport(_ owner: PickerOwner) async throws {
    let host = SessionView()
    let snapshot = host.snapshot!
    let button = SceneFilePicker()
    button.tag = 4
    host.views[4] = button
    owner.view.addSubview(host)
    host.addSubview(button)
    let manager = FileManager.default
    let root = importRoot
    let source = root.appendingPathComponent("fixture.txt")
    let bytes = Data("document".utf8)
    try bytes.write(to: source)
    let directory = root.appendingPathComponent("picked")

    enum Outcome: CaseIterable { case delivered, replaced, refused, inputOnly }
    for outcome in Outcome.allCases {
      host.events.removeAll()
      host.runs = 0
      host.payload = nil
      switch outcome {
      case .refused: host.acceptCount = 0
      case .inputOnly: host.acceptCount = 1
      default: host.acceptCount = 2
      }
      snapshot.input = NativeTarget()
      snapshot.input.target.generation = snapshot.generation
      snapshot.input.target.revision = snapshot.header.revision
      host.authority = snapshot.input.authority
      button.apply(host, 4)
      button.sendActions(for: .touchUpInside)
      let picker = owner.picker!
      owner.picker = nil
      button.documentPicker(picker, didPickDocumentsAt: [source])
      precondition(button.importing)
      // Advance the presentation before the detached copy can deliver on the main actor.
      snapshot.header.revision += 3
      snapshot.input = NativeTarget()
      if outcome == .replaced { snapshot.generation += 1 }
      let deadline = Date().addingTimeInterval(10)
      while button.importing && Date() < deadline {
        try await Task.sleep(nanoseconds: 10_000_000)
      }
      precondition(!button.importing)
      precondition(host.runs == (outcome == .replaced ? 0 : host.acceptCount))
      if outcome == .replaced {
        precondition(host.events.isEmpty)
      } else {
        precondition(host.events == [.controlinput, .controlchange])
        let parts = host.payload!.components(separatedBy: "\0")
        precondition(parts.count == 4 && parts[0].hasPrefix("app:/tmp/picked/"))
        precondition(parts[1] == "fixture.txt" && parts[3] == String(bytes.count))
        if host.acceptCount > 0 {
          let file = root.appendingPathComponent(String(parts[0].dropFirst("app:/tmp/".count)))
          let saved = try Data(contentsOf: file)
          precondition(saved == bytes)
          try manager.removeItem(at: file.deletingLastPathComponent())
        }
      }
      while try !manager.contentsOfDirectory(atPath: directory.path).isEmpty {
        precondition(Date() < deadline, "undelivered copy was kept")
        try await Task.sleep(nanoseconds: 10_000_000)
      }
    }
  }
}

extension SceneFilePicker {
  fileprivate var importing: Bool { request?.active == true }
}
