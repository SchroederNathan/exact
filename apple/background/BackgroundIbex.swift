import ExactBackgroundAdapter
import Foundation

/// Runs a bundled JS background handler on a fresh Ibex carrier, logging errors and
/// decoding canonical `exact_plan::Value` replies fail-closed to `.retry`.
func exactRunBundledCarrier(
  _ handlerName: String,
  args: Data = Data([6, 0, 0, 0, 0]),
  plan: Data,
  ibc: Data,
  invoke: (
    UnsafeMutableRawPointer, UnsafePointer<UInt8>?, Int, UnsafePointer<UInt8>?, Int,
    UnsafeMutablePointer<UnsafePointer<UInt8>?>, UnsafeMutablePointer<Int>
  ) -> Bool,
  stillAuthorized: () -> Bool = { true },
  prepareHTTP: ((UnsafeMutableRawPointer) -> AnyObject?)? = nil
) -> ExactBackgroundHandlerOutcome {
  let handle = plan.withUnsafeBytes { p in
    ibc.withUnsafeBytes { b in
      exact_ibex_carrier_create(
        p.bindMemory(to: UInt8.self).baseAddress, p.count,
        b.bindMemory(to: UInt8.self).baseAddress, b.count
      )
    }
  }
  guard let handle else { return .retry }
  defer { exact_ibex_carrier_free(handle) }
  let transport = prepareHTTP?(handle)
  guard prepareHTTP == nil || transport != nil, stillAuthorized() else { return .retry }
  defer { withExtendedLifetime(transport) {} }
  var outPtr: UnsafePointer<UInt8>?
  var outLen = 0
  var nameCopy = handlerName
  let ok = nameCopy.withUTF8 { src in
    args.withUnsafeBytes { argBuf in
      invoke(
        handle,
        src.baseAddress,
        src.count,
        argBuf.bindMemory(to: UInt8.self).baseAddress,
        argBuf.count,
        &outPtr,
        &outLen
      )
    }
  }
  guard ok, stillAuthorized() else {
    var errLen = 0
    if let errPtr = exact_ibex_carrier_error(handle, &errLen), errLen > 0 {
      let msg = String(decoding: UnsafeBufferPointer(start: errPtr, count: errLen), as: UTF8.self)
      NSLog("Exact background handler %@ failed: %@", handlerName, msg)
    }
    return .retry
  }
  let reply = (outPtr != nil && outLen > 0) ? Data(bytes: outPtr!, count: outLen) : Data()
  return exactDecodeBackgroundReply(reply)
}
