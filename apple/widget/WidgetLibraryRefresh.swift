// Run a widget's refresh source in the app's linked compiled library (LLP 1279 step 4).
import Foundation

#if EXACT_WIDGET_LIBRARY_HTTP
  @inline(__always) func makeLibraryTransferHooks() -> ExactLibraryTransferHooks? { nil }
#endif

#if !EXACT_WIDGET_MIXED_REFRESH
  func refreshWidget(_ kind: String, at date: Date) -> String? {
    refreshLibraryWidget(kind, at: date)
  }
#endif

func refreshLibraryWidget(_ kind: String, at date: Date) -> String? {
  let bundle = Bundle.main
  guard let source = bundle.url(forResource: kind, withExtension: "refresh"),
    let plan = try? Data(contentsOf: source)
  else { return nil }
  var output: String?
  let now = date.timeIntervalSince1970 * 1000
  let ok = plan.withUnsafeBytes { plan in
    let base = plan.bindMemory(to: UInt8.self).baseAddress
    let write: @convention(c) (UnsafeMutableRawPointer?, UnsafePointer<UInt8>?, Int) -> Void = {
      context, bytes, length in
      guard let context else { return }
      let text =
        if let bytes, length > 0 {
          String(decoding: UnsafeBufferPointer(start: bytes, count: length), as: UTF8.self)
        } else {
          ""
        }
      context.assumingMemoryBound(to: String?.self).pointee = text
    }
    return withUnsafeMutablePointer(to: &output) { out in
      #if EXACT_WIDGET_LIBRARY_HTTP
        return exact_widget_library_refresh_http(
          base, plan.count, exact_app_libraries(), now,
          openLibraryHTTP, startLibraryHTTP, readNextLibraryHTTP, pushBodyLibraryHTTP,
          cancelLibraryHTTP, closeLibraryHTTP, out, write)
      #else
        return exact_widget_library_refresh(
          base, plan.count, exact_app_libraries(), now, out, write)
      #endif
    }
  }
  guard ok else {
    NSLog("Could not refresh widget %@. Check the timeline returned by compiled app code.", kind)
    return nil
  }
  return output
}
