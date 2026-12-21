@MainActor
final class Snapshot {
  var nodes: [UInt32: ExactSceneNode] = [:]
  var covered: [UInt32: ExactSceneCovered] = [:]
  var coveredEntries: Set<UInt32> = []
  var parents: [UInt32: Int64] = [:]
  var paints: [UInt32: ExactScenePaint] = [:]
  var effects: [UInt32: ExactSceneEffect] = [:]
  var transforms: [UInt32: ExactSceneTransform] = [:]
  var gestures: [UInt32: ExactSceneGesture] = [:]
  var pressFeedback: [UInt32: ExactScenePressFeedback] = [:]
  var keyframeAnims: [UInt32: ExactSceneKeyframeAnim] = [:]
  var keyframeWires: [UInt32: [UInt8]] = [:]

  var raw: UnsafeRawPointer {
    UnsafeRawPointer(Unmanaged.passUnretained(self).toOpaque())
  }

  func node(_ id: UInt32) -> ExactSceneNode? { nodes[id] }
  func parent(_ id: UInt32) -> Int64 { parents[id] ?? -1 }
  func inert(_ id: UInt32) -> Bool {
    var at = Int64(id)
    while let current = UInt32(exactly: at) {
      if coveredEntries.contains(current) || covered[current]?.whole == 1 ||
        (nodes[current]?.flags ?? 0) & SceneFlag.authoredInert != 0 { return true }
      at = parent(current)
    }
    return false
  }

  func row<T>(_ id: UInt32, _ table: SceneTable) -> T? {
    switch table {
    case .covered: return covered[id] as? T
    case .paint: return paints[id] as? T
    case .effect: return effects[id] as? T
    case .transform: return transforms[id] as? T
    case .gesture: return gestures[id] as? T
    case .pressfeedback: return pressFeedback[id] as? T
    case .keyframeanim: return keyframeAnims[id] as? T
    }
  }
}

@MainActor
func exact_snapshot_side_text(
  _ raw: UnsafeRawPointer?, _ table: UInt32, _ node: UInt64, _ count: UnsafeMutablePointer<Int>?
) -> UnsafePointer<UInt8>? {
  guard let raw, table == SceneTable.keyframeanim.rawValue else {
    count?.pointee = 0
    return nil
  }
  let snap = Unmanaged<Snapshot>.fromOpaque(raw).takeUnretainedValue()
  guard let bytes = snap.keyframeWires[UInt32(node)], !bytes.isEmpty else {
    count?.pointee = 0
    return nil
  }
  count?.pointee = bytes.count
  return bytes.withUnsafeBufferPointer { $0.baseAddress }
}
