import ARKit
import ExactAppModules
import ExactModules
import Foundation
import simd

final class FaceTrackingModule: ExactModule {
  private let reader = FaceReader()
  private(set) var capture: ARSession?
  private(set) var latest: (time: Double, values: SIMD64<Float>)?
  private var generation = 0
  private var waiters: [Waiter] = []
  private var opening: Task<Void, Never>?
  private var closed = false

  func startFaceTracking(
    context call: CallContext, args: LocalFaceTracking_StartFaceTrackingArgs
  ) async throws -> Bool {
    guard !closed, ARFaceTrackingConfiguration.isSupported else { return false }
    if capture != nil { return true }
    return try await join(call)
  }

  private func beginCapture() async throws -> Bool {
    guard
      let format = ARFaceTrackingConfiguration.supportedVideoFormats
        .filter({ $0.framesPerSecond <= 60 }).max(by: { $0.framesPerSecond < $1.framesPerSecond })
    else { return false }
    let config = ARFaceTrackingConfiguration()
    config.videoFormat = format
    let session = ARSession()
    capture = session
    reader.owner = self
    session.delegateQueue = .main
    session.delegate = reader
    session.run(config)
    return true
  }

  func stopFaceTracking(context: CallContext, args: LocalFaceTracking_StopFaceTrackingArgs)
    async throws
  {
    stop()
  }

  override func destroy() {
    closed = true
    stop()
  }

  fileprivate func stop() {
    generation += 1
    finish(.success(false))
    guard let session = capture else { return }
    capture = nil
    session.delegate = nil
    session.pause()
    receive(nil, at: latest?.time ?? 0)
  }

  fileprivate func receive(_ values: SIMD64<Float>?, at time: Double) {
    latest = values.map { (time, $0) }
  }
}

@MainActor final class FaceReader: NSObject, @preconcurrency ARSessionDelegate {
  weak var owner: FaceTrackingModule?
  private static let locations: [ARFaceAnchor.BlendShapeLocation] = [
    .browDownLeft, .browDownRight, .browInnerUp, .browOuterUpLeft,
    .browOuterUpRight, .cheekPuff, .cheekSquintLeft, .cheekSquintRight,
    .eyeBlinkLeft, .eyeBlinkRight, .eyeLookDownLeft, .eyeLookDownRight,
    .eyeLookInLeft, .eyeLookInRight, .eyeLookOutLeft, .eyeLookOutRight,
    .eyeLookUpLeft, .eyeLookUpRight, .eyeSquintLeft, .eyeSquintRight,
    .eyeWideLeft, .eyeWideRight, .jawForward, .jawLeft,
    .jawOpen, .jawRight, .mouthClose, .mouthDimpleLeft,
    .mouthDimpleRight, .mouthFrownLeft, .mouthFrownRight, .mouthFunnel,
    .mouthLeft, .mouthLowerDownLeft, .mouthLowerDownRight, .mouthPressLeft,
    .mouthPressRight, .mouthPucker, .mouthRight, .mouthRollLower,
    .mouthRollUpper, .mouthShrugLower, .mouthShrugUpper, .mouthSmileLeft,
    .mouthSmileRight, .mouthStretchLeft, .mouthStretchRight, .mouthUpperUpLeft,
    .mouthUpperUpRight, .noseSneerLeft, .noseSneerRight, .tongueOut,
  ]

  func session(_ session: ARSession, didUpdate frame: ARFrame) {
    guard let owner, owner.capture === session else { return }
    for case let face as ARFaceAnchor in frame.anchors where face.isTracked {
      var values = SIMD64<Float>.zero
      let weights = face.blendShapes
      for (i, key) in Self.locations.enumerated() {
        let weight = weights[key]?.floatValue ?? 0
        values[i] = weight.isFinite ? min(1, max(0, weight)) : 0
      }
      func write(_ matrix: simd_float4x4, at offset: Int) {
        let rotation = simd_quatf(matrix).normalized.vector
        guard rotation.x.isFinite, rotation.y.isFinite, rotation.z.isFinite, rotation.w.isFinite
        else {
          values[offset + 3] = 1
          return
        }
        for i in 0..<4 { values[offset + i] = rotation[i] }
      }
      write(face.transform, at: 52)
      write(face.leftEyeTransform, at: 56)
      write(face.rightEyeTransform, at: 60)
      owner.receive(values, at: frame.timestamp)
      return
    }
    if owner.latest != nil { owner.receive(nil, at: frame.timestamp) }
  }

  func sessionWasInterrupted(_ session: ARSession) {
    if owner?.capture === session { owner?.stop() }
  }

  func session(_ session: ARSession, didFailWithError error: Error) {
    if owner?.capture === session { owner?.stop() }
  }
}
