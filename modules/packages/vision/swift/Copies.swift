import CoreGraphics
@_spi(Picker) import ExactAppModules
import ExactModules
import Foundation

extension ExactVisionModule {
  /// Gives the session a new file that `make` writes. A failure leaves no file.
  func copy<Result>(
    _ name: String, _ call: CallContext, _ make: (URL) async throws -> Result
  ) async throws -> (path: String, made: Result) {
    var root = FileManager.default.temporaryDirectory
    #if os(macOS)
      root.appendPathComponent(Bundle.main.bundleIdentifier ?? UUID().uuidString)
    #endif
    let batch = root.appendingPathComponent("picked").appendingPathComponent(UUID().uuidString)
    let path = "app:/tmp/picked/\(batch.lastPathComponent)/\(name)"
    do {
      try FileManager.default.createDirectory(at: batch, withIntermediateDirectories: true)
      let url = batch.appendingPathComponent(name)
      let made = try await make(url)
      try context.registerPickedFiles(batch, paths: [(path, url.pathExtension)], for: call)
      return (path, made)
    } catch {
      try? FileManager.default.removeItem(at: batch)
      throw error
    }
  }
}

extension Picture {
  /// The pixels that the box touches.
  func part(_ box: VisionBox) throws -> CGImage {
    let right = box.x + box.width
    let bottom = box.y + box.height
    guard box.x >= 0, box.y >= 0, right > box.x, bottom > box.y, right <= width, bottom <= height
    else {
      throw ModuleCallError.invalidArgument(
        field: "crop", detail: "Choose a nonempty rectangle inside the upright picture.")
    }
    let rect = CGRect(x: box.x, y: box.y, width: box.width, height: box.height).integral
    guard let part = image.cropping(to: rect) else { throw CocoaError(.fileReadCorruptFile) }
    return part
  }
}
