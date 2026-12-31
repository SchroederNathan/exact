import ExactModules
import Foundation
import ImageIO
import UniformTypeIdentifiers

nonisolated enum ClipboardPicture {
  static let invalid = ModuleCallError.custom(
    code: "INVALID_IMAGE", message: "Choose a readable picture")
  static let tooLarge = ModuleCallError.custom(
    code: "PAYLOAD_TOO_LARGE", message: "Choose a picture within 64 MiB and 64 million pixels")
  static let limit = 64 << 20

  static func bytes(_ file: FileHandle) throws -> Data {
    defer { try? file.close() }
    var info = stat()
    guard fstat(file.fileDescriptor, &info) == 0, info.st_mode & mode_t(S_IFMT) == mode_t(S_IFREG)
    else { throw CocoaError(.fileReadCorruptFile) }
    guard info.st_size <= limit else { throw tooLarge }
    let size = Int(info.st_size)
    let data = try file.read(upToCount: size + 1) ?? Data()
    guard data.count == size else { throw CocoaError(.fileReadCorruptFile) }
    return data
  }

  static func png(_ data: Data) throws -> (data: Data, width: Int, height: Int) {
    guard data.count <= limit else { throw tooLarge }
    guard let source = CGImageSourceCreateWithData(data as CFData, nil),
      let properties = CGImageSourceCopyPropertiesAtIndex(source, 0, nil) as? [CFString: Any],
      let width = properties[kCGImagePropertyPixelWidth] as? Int, width > 0,
      let height = properties[kCGImagePropertyPixelHeight] as? Int, height > 0
    else { throw invalid }
    guard width <= 64_000_000 / height else { throw tooLarge }
    // Image I/O can produce a thumbnail even when the PNG's pixels cannot be decoded.
    // Check the original pixels once and keep the animation.
    if CGImageSourceGetType(source) == UTType.png.identifier as CFString,
      (properties[kCGImagePropertyOrientation] as? Int ?? 1) == 1
    {
      let options = [kCGImageSourceShouldCache: false] as CFDictionary
      guard let image = CGImageSourceCreateImageAtIndex(source, 0, options),
        image.dataProvider?.data != nil,
        CGImageSourceGetStatusAtIndex(source, 0) == .statusComplete
      else { throw invalid }
      return try sanitized(data, image)
    }
    let options: [CFString: Any] = [
      kCGImageSourceCreateThumbnailFromImageAlways: true,
      kCGImageSourceCreateThumbnailWithTransform: true,
      kCGImageSourceThumbnailMaxPixelSize: max(width, height),
      kCGImageSourceShouldCacheImmediately: true,
    ]
    guard let image = CGImageSourceCreateThumbnailAtIndex(source, 0, options as CFDictionary),
      CGImageSourceGetStatusAtIndex(source, 0) == .statusComplete
    else { throw invalid }
    let output = NSMutableData()
    guard
      let destination = CGImageDestinationCreateWithData(
        output, UTType.png.identifier as CFString, 1, nil)
    else { throw invalid }
    CGImageDestinationAddImage(destination, image, nil)
    guard CGImageDestinationFinalize(destination) else { throw invalid }
    guard output.length <= limit else { throw tooLarge }
    return try sanitized(output as Data, image)
  }

  private static func sanitized(_ bytes: Data, _ image: CGImage) throws -> (Data, Int, Int) {
    do {
      return (try exactClipboardPNG(Array(bytes)), image.width, image.height)
    } catch {
      throw invalid
    }
  }
}
