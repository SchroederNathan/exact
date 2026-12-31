@preconcurrency import AVFoundation
import AppKit

typealias ExactNativeView = NSView
struct CallContext {}
struct ExactNativeEvents {}
struct LocalCamera_RequestCameraArgs {}
enum Permission { case camera }

@MainActor class ExactModule {
  struct Context {
    func request(_ permission: Permission, for call: CallContext) async throws -> Bool { true }
  }
  let context = Context()
  class var views: [String: ExactNativeFactory] { [:] }
}

struct ExactNativeFactory {
  let make: @MainActor (ExactModule, ExactNativeEvents) -> LocalCamera_CameraPreview
}

@MainActor class LocalCamera_CameraPreview: NSObject {
  struct Props { let front: Bool }
  enum Command { case shutter, retake }
  static let tag = "camera-preview"
  static func factory(
    _ make: @escaping @MainActor (ExactModule, ExactNativeEvents) -> LocalCamera_CameraPreview
  ) -> ExactNativeFactory { ExactNativeFactory(make: make) }

  var phases: [String] = []
  init(events: ExactNativeEvents) {}
  var view: ExactNativeView { fatalError() }
  func update(_ props: Props) {}
  func perform(_ command: Command) throws {}
  func destroy() {}
  func emitPhase(_ value: String) throws { phases.append(value) }
  func emitUnavailable(_ reason: String) throws { fatalError(reason) }
}

enum AVCaptureDevice {
  static func authorizationStatus(for type: AVMediaType) -> AVAuthorizationStatus { .authorized }
}

extension AVCaptureConnection {
  func align(_ angle: CGFloat) {}
}

@MainActor final class Capture {
  static let started = Notification.Name("camera started")
  static let stopped = Notification.Name("camera stopped")
  let session = AVCaptureSession()
  private var on = false

  init(front: Bool, queue: DispatchQueue) {}

  func start(_ ready: @escaping @MainActor (Bool) -> Void) {
    on = true
    NotificationCenter.default.post(name: Self.started, object: self)
    ready(true)
  }

  func stop() {
    if on { NotificationCenter.default.post(name: Self.stopped, object: self) }
    on = false
  }

  func shoot(angle: CGFloat, completion: @escaping @MainActor (Data?) -> Void) {
    let picture = NSImage(size: NSSize(width: 1, height: 1), flipped: false) { _ in true }
    completion(picture.tiffRepresentation)
  }
}

/// Counts the cameras that run.
@MainActor final class Cameras: NSObject {
  private(set) var running = 0

  override init() {
    super.init()
    let center = NotificationCenter.default
    center.addObserver(self, selector: #selector(started), name: Capture.started, object: nil)
    center.addObserver(self, selector: #selector(stopped), name: Capture.stopped, object: nil)
  }

  @objc private func started() { running += 1 }
  @objc private func stopped() { running -= 1 }
}

@main struct Test {
  @MainActor static func main() async throws {
    let cameras = Cameras()
    let factory = CameraModule.views["camera-preview"]!
    let feed = factory.make(CameraModule(), ExactNativeEvents())
    let tab = NSView(frame: NSRect(x: 0, y: 0, width: 200, height: 100))
    let page = NSView(frame: tab.bounds)
    tab.addSubview(page)
    page.addSubview(feed.view)
    feed.view.frame = page.bounds

    // The camera opens in a task that the main actor runs before this one.
    func update(front: Bool) async {
      feed.update(.init(front: front))
      await withCheckedContinuation { done in DispatchQueue.main.async { done.resume() } }
    }
    tab.isHidden = true
    await update(front: false)
    precondition(cameras.running == 0, "the camera opened in a hidden tab")
    tab.isHidden = false
    precondition(cameras.running == 1)
    precondition(feed.view.subviews[0].frame == page.bounds)
    for cover in [page, tab] {
      cover.isHidden = true
      precondition(cameras.running == 0, "the camera ran on a hidden page")
      await update(front: cover === page)
      precondition(cameras.running == 0, "a new lens opened on a hidden page")
      cover.isHidden = false
      precondition(cameras.running == 1 && feed.phases.last == "live")
    }

    try feed.perform(.shutter)
    precondition(cameras.running == 0 && feed.phases.last == "review")
    tab.isHidden = true
    tab.isHidden = false
    precondition(cameras.running == 0 && !feed.view.subviews[0].isHidden, "the picture is gone")
    try feed.perform(.retake)
    precondition(cameras.running == 1)
    feed.destroy()
    tab.isHidden = true
    tab.isHidden = false
    precondition(cameras.running == 0, "a removed view opened the camera")
  }
}
