import UIKit

final class BoundsRecorder {
  var calls: [(group: UInt32, width: Float, height: Float)] = []
  var returnStatus: Int32 = 1
  var backs = 0
  var acceptsBack = true
}

func exact_session_set_modal_bounds(
  _ raw: UnsafeMutableRawPointer?, _ group: UInt32, _ width: Float, _ height: Float
) -> Int32 {
  guard let raw else { return -1 }
  let rec = Unmanaged<BoundsRecorder>.fromOpaque(raw).takeUnretainedValue()
  rec.calls.append((group, width, height))
  return rec.returnStatus
}
func exact_session_dismiss_modal(_ raw: UnsafeMutableRawPointer?, _ visit: UInt64, _ count: UInt32)
  -> Bool
{
  guard let raw else { return false }
  return Unmanaged<BoundsRecorder>.fromOpaque(raw).takeUnretainedValue().acceptsBack
}
func exact_session_back(_ raw: UnsafeMutableRawPointer?) -> Bool {
  guard let raw else { return false }
  let recorder = Unmanaged<BoundsRecorder>.fromOpaque(raw).takeUnretainedValue()
  recorder.backs += 1
  return recorder.acceptsBack
}
