import ExactAppModules
import ExactModules
import SwiftUI

// Stand in for the device's language assets. There is no interactive initializer.
struct LanguageAvailability {
  enum Status { case installed, supported, unsupported }

  func status(from: Locale.Language, to: Locale.Language) async -> Status {
    precondition(from == .init(identifier: "ja"))
    if to == .init(identifier: "en") { return .installed }
    if to == .init(identifier: "fr") || to == .init(identifier: "es") { return .supported }
    return .unsupported
  }
}

struct TranslationSession {
  let installedSource: Locale.Language
  let target: Locale.Language
  struct Response { let targetText: String }

  func translate(_ text: String) async throws -> Response {
    precondition(installedSource == .init(identifier: "ja") && target == .init(identifier: "en"))
    if text == "お茶を飲む" { return Response(targetText: "Drink tea") }
    throw MissingDownload()
  }

  struct MissingDownload: Error {}

  func prepareTranslation() async throws {
    if target == .init(identifier: "es") { return }
    // The first reader waits for the prompt until its view goes away.
    for await _ in AsyncStream<Void>(Void.self, { _ in }) {}
    try Task.checkCancellation()
  }
}

extension View {
  func translationTask(
    source: Locale.Language, target: Locale.Language,
    action: @escaping @Sendable (TranslationSession) async -> Void
  ) -> some View {
    self.task { await action(TranslationSession(installedSource: source, target: target)) }
  }
}

// Background test runners cannot take focus from another app.
final class ForegroundApp: NSApplication {
  override var isActive: Bool { true }
}

@main struct Offline {
  @MainActor static func panels() async throws {
    let window = NSWindow(
      contentRect: NSRect(x: 100, y: 100, width: 540, height: 320),
      styleMask: [.titled], backing: .buffered, defer: false)
    window.isReleasedWhenClosed = false
    window.makeKeyAndOrderFront(nil)
    let root = window.contentView!
    let host = ExactSDKHost(anchor: root)
    defer {
      host.close()
      window.close()
    }
    let module = ExactTranslationModule(context: ExactModuleContext())
    func show(_ id: UInt64, _ label: NSTextField?, pressed: Bool = true) async throws -> Bool {
      let call = CallContext(
        sessionId: 1, generation: 1, owner: 1, requestId: id,
        origin: pressed ? .userGesture : .app, userActivation: pressed, foreground: true)
      host.begin(call, element: { pressed ? label : nil }) { true }
      host.bind(module.context, call, grants: [])
      defer { host.retire(id) }
      return try await module.presentTranslation(
        context: call,
        args: .init(text: label?.stringValue ?? "Bonjour", element: label == nil ? nil : "sentence")
      )
    }
    // A reply can arrive while the system is still dismissing the panel.
    let call = CallContext(
      sessionId: 1, generation: 1, owner: 1, requestId: 8,
      origin: .userGesture, userActivation: true, foreground: true)
    host.begin(call) { true }
    host.bind(module.context, call, grants: [])
    var waited = false
    let shown: Bool = try await module.context.present(
      call,
      waitForDismissal: {
        do {
          _ = try await show(9, NSTextField(labelWithString: "Bonjour"))
          fatalError("The window was released during dismissal")
        } catch ModuleCallError.busy {
          waited = true
        } catch {
          fatalError("Unexpected error during dismissal: \(error)")
        }
      },
      start: { _, reply in
        reply.send(true)
        return {}
      })
    precondition(shown && waited, "A successful presentation skipped dismissal")
    host.retire(8)
    let first = NSTextField(labelWithString: "Bonjour le monde")
    let second = NSTextField(labelWithString: "Buenos días")
    let stale = try await show(1, first)
    precondition(!stale)
    first.frame.origin.x = -first.frame.width - 10
    root.addSubview(first)
    let clipped = try await show(5, first)
    precondition(!clipped)
    first.frame.origin.x = 10
    first.isHidden = true
    let hidden = try await show(6, first)
    precondition(!hidden)
    first.isHidden = false
    for (id, label) in [(2, first), (3, second), (7, nil)] {
      if let label {
        label.frame.origin = CGPoint(x: id * 100, y: id * 50)
        root.addSubview(label)
      }
      let before = root.subviews
      let existing = Set(NSApp.windows)
      let pending = Task { try await show(UInt64(id), label) }
      let deadline = ContinuousClock.now + .seconds(10)
      var dismissed = false
      while ContinuousClock.now < deadline {
        if let panel = NSApp.windows.first(where: { $0.isVisible && !existing.contains($0) }) {
          precondition(root.subviews.last?.frame == (label?.frame ?? root.bounds))
          do {
            _ = try await show(4, label)
            fatalError("Two presentations in one window")
          } catch ModuleCallError.busy {}
          dismissed = true
          if label == nil {
            host.retire(UInt64(id))
          } else {
            panel.cancelOperation(nil)
          }
          while panel.isVisible && ContinuousClock.now < deadline {
            try await Task.sleep(for: .milliseconds(30))
          }
          precondition(!panel.isVisible)
          break
        }
        try await Task.sleep(for: .milliseconds(30))
      }
      precondition(dismissed)
      while root.subviews != before && ContinuousClock.now < deadline {
        try await Task.sleep(for: .milliseconds(30))
      }
      precondition(root.subviews == before)
      do {
        let shown = try await pending.value
        precondition(label != nil && shown)
      } catch ModuleCallError.cancelled(let ticket) {
        precondition(label == nil && ticket == UInt64(id))
      }
    }
    do {
      _ = try await show(8, first, pressed: false)
      fatalError("Presentation without a press")
    } catch let error as ModuleCallError {
      precondition(error == .presentationRefused)
    }
  }

  @MainActor static func windows() async throws {
    func reader(_ id: UInt64) -> (NSWindow, ExactSDKHost, Task<String, Error>) {
      let window = NSWindow(
        contentRect: NSRect(x: 0, y: 0, width: 480, height: 320),
        styleMask: [.titled], backing: .buffered, defer: false)
      window.isReleasedWhenClosed = false
      window.makeKeyAndOrderFront(nil)
      let host = ExactSDKHost(anchor: window.contentView!)
      let module = ExactTranslationModule(context: ExactModuleContext())
      let call = CallContext(
        sessionId: id, generation: 1, owner: 1, requestId: 1,
        origin: .userGesture, userActivation: true, foreground: true)
      host.begin(call) { true }
      host.bind(module.context, call, grants: [])
      let task = Task {
        try await module.prepareTranslation(
          context: call, args: .init(source: "ja", target: id == 1 ? "fr" : "es"))
      }
      return (window, host, task)
    }
    let deadline = ContinuousClock.now + .seconds(10)
    let (a, first, pending) = reader(1)
    while a.attachedSheet == nil && ContinuousClock.now < deadline {
      try await Task.sleep(for: .milliseconds(50))
    }
    precondition(a.attachedSheet != nil)
    let (b, second, fresh) = reader(2)
    precondition(b.attachedSheet == nil)
    first.close()
    while a.attachedSheet != nil && ContinuousClock.now < deadline {
      try await Task.sleep(for: .milliseconds(50))
    }
    precondition(a.attachedSheet == nil)
    a.close()
    do {
      _ = try await pending.value
      fatalError("Closed reader got a result")
    } catch ModuleCallError.cancelled {}
    let result = try await fresh.value
    precondition(result == "supported")
    second.close()
    b.close()
  }

  @MainActor static func main() {
    let app = ForegroundApp.shared
    Task {
      do { try await check() } catch { fatalError(String(describing: error)) }
      exit(0)
    }
    app.run()
  }

  @MainActor static func check() async throws {
    let module = ExactTranslationModule(context: ExactModuleContext())
    let call = CallContext(
      sessionId: 1, generation: 1, owner: 1, requestId: 1, origin: .app,
      userActivation: false, foreground: true)
    if #available(macOS 14.4, *) { try await panels() }
    let setup = ExactTranslation_PrepareTranslationArgs(source: "ja", target: "fr")
    let tea = ExactTranslation_TranslateArgs(source: "ja", target: "en", text: "お茶を飲む", id: "tea")
    guard #available(macOS 26, *) else {
      let status = try await module.translationStatus(
        context: call, args: .init(source: "ja", target: "en"))
      let prepared = try await module.prepareTranslation(context: call, args: setup)
      precondition(status == "unsupported" && prepared == "unsupported")
      do {
        _ = try await module.translate(context: call, args: tea)
        fatalError("Inline translation needs an installed-only session")
      } catch ModuleCallError.declaredRefusal {}
      return
    }
    try await windows()
    let host = ExactSDKHost()
    defer { host.close() }
    for (active, foreground) in [(false, true), (true, false)] {
      let request = CallContext(
        sessionId: 1, generation: 1, owner: 1, requestId: 2, origin: .app,
        userActivation: active, foreground: foreground)
      host.begin(request) { true }
      host.bind(module.context, request, grants: [])
      defer { host.retire(request.requestId) }
      do {
        _ = try await module.prepareTranslation(context: request, args: setup)
        fatalError("Setup requires a foreground press")
      } catch ModuleCallError.declaredRefusal {}
    }
    for (target, expected) in [("en", "installed"), ("fr", "supported"), ("ja", "unsupported")] {
      let status = try await module.translationStatus(
        context: call, args: .init(source: "ja", target: target))
      precondition(status == expected)
    }
    let result = try await module.translate(context: call, args: tea)
    precondition(result == TranslatedText(id: "tea", text: "Drink tea"))
    do {
      _ = try await module.translate(
        context: call, args: .init(source: "ja", target: "en", text: "本を読む", id: "book"))
      fatalError("The second translation needs a download")
    } catch is TranslationSession.MissingDownload {}
  }
}
