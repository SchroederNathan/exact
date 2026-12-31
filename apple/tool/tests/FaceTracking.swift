import Foundation
import simd

struct CallContext { var requestId = 1 }
struct LocalFaceTracking_StartFaceTrackingArgs {}
struct LocalFaceTracking_StopFaceTrackingArgs {}
@MainActor class ExactModule {
  var context = Permission()
  let renderer = Renderer()
  func destroy() {}
}
@MainActor final class Renderer {
  var resets = 0
  var sample: SIMD64<Float>?
  func reset() {
    resets += 1
    sample = nil
  }
  func update(_ values: SIMD64<Float>, at time: Double) {
    sample = values
  }
}
@MainActor struct Permission {
  enum Grant { case camera }
  var allowed = true
  var beforeReply: ((CallContext) async throws -> Void)?
  func request(_ grant: Grant, for call: CallContext) async throws -> Bool {
    try await beforeReply?(call)
    return allowed
  }
}

enum ModuleCallError: Error {
  case cancelled(requestId: UInt64)
}

extension FaceTrackingModule {
  func checkCancellation(running isRunning: (FaceTrackingModule) -> Bool) async throws {
    for (cancelFirst, retire) in [(false, false), (true, false), (true, true)] {
      var first: Task<Bool, Error>!
      var second: Task<Bool, Error>!
      var requests = 0
      context.beforeReply = { call in
        requests += 1
        precondition(call.requestId == requests)
        if retire && requests == 2 { return }
        precondition(requests == 1)
        await withCheckedContinuation { ready in
          second = Task { @MainActor in
            ready.resume()
            return try await self.startFaceTracking(context: .init(requestId: 2), args: .init())
          }
        }
        if retire { throw ModuleCallError.cancelled(requestId: 1) }
        precondition(self.waiters.count == 2)
        (cancelFirst ? first : second)!.cancel()
        if cancelFirst {
          // Keep the prompt open until the cancelled caller leaves.
          let deadline = ContinuousClock.now + .seconds(5)
          while self.waiters.count == 2 {
            precondition(ContinuousClock.now < deadline)
            await Task.yield()
          }
          precondition(self.waiters.count == 1)
        }
      }
      first = Task { try await startFaceTracking(context: .init(), args: .init()) }
      let firstResult = await first.result
      let secondResult = await second!.result
      do {
        _ = try (cancelFirst ? firstResult : secondResult).get()
        preconditionFailure("Cancelled waiter succeeded")
      } catch is CancellationError {}
      let running = try (cancelFirst ? secondResult : firstResult).get()
      precondition(running && isRunning(self) && requests == (retire ? 2 : 1))
      try await stopFaceTracking(context: .init(), args: .init())
    }
    context.beforeReply = nil
  }
}

final class ARFaceTrackingConfiguration {
  struct Format { let framesPerSecond: Int }
  static let isSupported = true
  static let supportedVideoFormats = [Format(framesPerSecond: 30), Format(framesPerSecond: 60)]
  var videoFormat = supportedVideoFormats[0]
}
protocol ARSessionDelegate: AnyObject {
  func session(_ session: ARSession, didUpdate frame: ARFrame)
}
@MainActor final class ARSession {
  weak var delegate: ARSessionDelegate?
  var delegateQueue: DispatchQueue?
  var running = false
  func run(_ configuration: ARFaceTrackingConfiguration) {
    precondition(configuration.videoFormat.framesPerSecond == 60)
    precondition(delegateQueue === DispatchQueue.main)
    running = true
  }
  func pause() { running = false }
}

struct ARFrame {
  let anchors: [Any]
  let timestamp: Double
}
struct ARFaceAnchor {
  enum BlendShapeLocation: CaseIterable {
    case browDownLeft, browDownRight, browInnerUp, browOuterUpLeft
    case browOuterUpRight, cheekPuff, cheekSquintLeft, cheekSquintRight
    case eyeBlinkLeft, eyeBlinkRight, eyeLookDownLeft, eyeLookDownRight
    case eyeLookInLeft, eyeLookInRight, eyeLookOutLeft, eyeLookOutRight
    case eyeLookUpLeft, eyeLookUpRight, eyeSquintLeft, eyeSquintRight
    case eyeWideLeft, eyeWideRight, jawForward, jawLeft
    case jawOpen, jawRight, mouthClose, mouthDimpleLeft
    case mouthDimpleRight, mouthFrownLeft, mouthFrownRight, mouthFunnel
    case mouthLeft, mouthLowerDownLeft, mouthLowerDownRight, mouthPressLeft
    case mouthPressRight, mouthPucker, mouthRight, mouthRollLower
    case mouthRollUpper, mouthShrugLower, mouthShrugUpper, mouthSmileLeft
    case mouthSmileRight, mouthStretchLeft, mouthStretchRight, mouthUpperUpLeft
    case mouthUpperUpRight, noseSneerLeft, noseSneerRight, tongueOut
  }
  var isTracked = true
  var blendShapes: [BlendShapeLocation: NSNumber] = [:]
  let transform = rotation(0)
  var leftEyeTransform = rotation(1)
  let rightEyeTransform = rotation(2)
  static func rotation(_ axis: Int) -> simd_float4x4 {
    var direction = SIMD3<Float>.zero
    direction[axis] = 1
    return simd_float4x4(simd_quatf(angle: .pi / 2, axis: direction))
  }
}

@main struct Test {
  @MainActor static func main() async throws {
    let module = FaceTrackingModule()
    func start() async throws -> Bool {
      try await module.startFaceTracking(context: CallContext(), args: .init())
    }
    func overlappingStarts(allowed: Bool) async throws {
      module.context.allowed = allowed
      var second: Task<Bool, Error>?
      module.context.beforeReply = { _ in
        precondition(second == nil, "Duplicate permission request")
        await withCheckedContinuation { ready in
          second = Task { @MainActor in
            ready.resume()
            return try await start()
          }
        }
      }
      let firstResult = try await start()
      let secondResult = try await second!.value
      precondition(firstResult == allowed && secondResult == allowed, "Start results disagree")
      precondition((module.capture != nil) == allowed)
      module.context.beforeReply = nil
    }
    try await overlappingStarts(allowed: false)
    module.context.allowed = true
    module.context.beforeReply = { _ in
      try await module.stopFaceTracking(context: CallContext(), args: .init())
    }
    let retired = try await start()
    precondition(!retired && module.capture == nil)
    module.context.beforeReply = { _ in
      withUnsafeCurrentTask { $0?.cancel() }
    }
    do {
      _ = try await Task { @MainActor in try await start() }.value
      fatalError("Cancelled permission started capture")
    } catch is CancellationError {
      precondition(module.capture == nil)
    }
    try await FaceTrackingModule().checkCancellation { $0.capture?.running == true }
    try await overlappingStarts(allowed: true)
    let first = module.capture!
    let repeated = try await start()
    precondition(repeated && first.running && module.capture === first)
    let delegate = first.delegate as! FaceReader
    var anchor = ARFaceAnchor()
    for (i, key) in ARFaceAnchor.BlendShapeLocation.allCases.enumerated() {
      anchor.blendShapes[key] = NSNumber(value: Float(i + 1) / 64)
    }
    func update(_ timestamp: Double) {
      delegate.session(first, didUpdate: ARFrame(anchors: [anchor], timestamp: timestamp))
    }
    for i in 1...60 {
      update(Double(i) / 60)
      precondition(module.latest?.time == Double(i) / 60)
    }
    let values = module.latest!.values
    precondition(MemoryLayout.size(ofValue: values) == 256)
    for i in 0..<52 { precondition(values[i] == Float(i + 1) / 64) }
    for axis in 0..<3 {
      for i in 0..<4 {
        let expected: Float = i == axis || i == 3 ? sqrt(0.5) : 0
        precondition(abs(values[52 + axis * 4 + i] - expected) < 0.00001)
      }
    }
    anchor.blendShapes = [.jawOpen: 2, .tongueOut: -1]
    update(2)
    precondition(
      module.latest!.values[24] == 1 && module.latest!.values[51] == 0
        && module.latest!.values[0] == 0)
    anchor.leftEyeTransform.columns.0.x = .nan
    update(2.5)
    precondition((56..<60).map { module.latest!.values[$0] } == [0, 0, 0, 1])
    anchor.leftEyeTransform = ARFaceAnchor.rotation(1)
    anchor.isTracked = false
    update(3)
    update(3.25)
    precondition(module.latest == nil && module.renderer.resets == 1)
    anchor.isTracked = true
    update(3.5)
    precondition(module.renderer.sample == module.latest!.values)
    try await module.stopFaceTracking(context: CallContext(), args: .init())
    precondition(!first.running && first.delegate == nil)
    precondition(module.renderer.resets == 2 && module.renderer.sample == nil)
    _ = try await start()
    let second = module.capture!
    update(4)
    precondition(module.latest == nil && second.running)
    delegate.sessionWasInterrupted(first)
    precondition(second.running)
    delegate.sessionWasInterrupted(second)
    precondition(!second.running && second.delegate == nil)
    precondition(module.renderer.resets == 3 && module.renderer.sample == nil)
    _ = try await start()
    let third = module.capture!
    delegate.session(third, didFailWithError: CancellationError())
    precondition(!third.running && module.capture == nil)
    precondition(module.renderer.resets == 4 && module.renderer.sample == nil)
    _ = try await start()
    let last = module.capture!
    module.destroy()
    precondition(!last.running && last.delegate == nil)
    precondition(module.renderer.resets == 5 && module.renderer.sample == nil)
    let reopened = try await start()
    precondition(!reopened)
  }
}
