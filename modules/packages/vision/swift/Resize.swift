import ExactModules
import Foundation
import ImageIO

extension ExactVisionModule {
  func resizeImage(context call: CallContext, args: ExactVision_ResizeImageArgs) async throws
    -> ResizedImage
  {
    func require(_ holds: Bool, _ field: String, _ detail: String) throws {
      if !holds { throw ModuleCallError.invalidArgument(field: field, detail: detail) }
    }
    let most = args.maxSide ?? 2048
    let quality = args.quality ?? 0.9
    try require((1...4096).contains(most), "maxSide", "Choose from 1 to 4096 pixels.")
    try require((0...1).contains(quality), "quality", "Choose from 0 to 1.")
    try require((args.maxBytes ?? 1) > 0, "maxBytes", "Choose at least 1 byte.")
    let copy = try await self.copy("resized.jpg", call) { url in
      try await scan(args.image, call, side: args.crop == nil ? Int(most) : 4096) { whole in
        let picture = try args.crop.map { Picture(image: try whole.part($0)) } ?? whole
        var side = min(Double(most), max(picture.width, picture.height))
        var quality = quality
        for _ in 0..<6 {
          try Task.checkCancellation()
          let (jpeg, width, height) = try picture.jpeg(side: side, quality: quality)
          guard let limit = args.maxBytes, jpeg.count > limit else {
            try jpeg.write(to: url)
            return (size: jpeg.count, width: width, height: height)
          }
          if quality > 0.75 {
            quality = 0.75
          } else {
            side = max(1, side * 0.95 * (Double(limit) / Double(jpeg.count)).squareRoot())
          }
        }
        throw ModuleCallError.custom(
          code: "OperationError", message: "No copy of this picture fits in maxBytes.")
      }
    }
    return ResizedImage(
      path: copy.path, size: Int64(copy.made.size), width: Int64(copy.made.width),
      height: Int64(copy.made.height))
  }
}

extension Picture {
  /// Draws the picture on white in sRGB, so the file has no alpha, metadata or wide-color profile.
  fileprivate func jpeg(side: Double, quality: Double) throws -> (Data, width: Int, height: Int) {
    let scale = min(1, side / max(width, height))
    let size = (Int(max(1, (width * scale).rounded())), Int(max(1, (height * scale).rounded())))
    let area = CGRect(x: 0, y: 0, width: size.0, height: size.1)
    let jpeg = NSMutableData()
    guard let space = CGColorSpace(name: CGColorSpace.sRGB),
      let page = CGContext(
        data: nil, width: size.0, height: size.1, bitsPerComponent: 8, bytesPerRow: 0,
        space: space, bitmapInfo: CGImageAlphaInfo.noneSkipLast.rawValue),
      let file = CGImageDestinationCreateWithData(jpeg, "public.jpeg" as CFString, 1, nil)
    else { throw CocoaError(.fileWriteUnknown) }
    page.setFillColor(red: 1, green: 1, blue: 1, alpha: 1)
    page.fill(area)
    page.interpolationQuality = .high
    page.draw(image, in: area)
    guard let copy = page.makeImage() else { throw CocoaError(.fileWriteUnknown) }
    CGImageDestinationAddImage(
      file, copy, [kCGImageDestinationLossyCompressionQuality: quality] as CFDictionary)
    guard CGImageDestinationFinalize(file) else { throw CocoaError(.fileWriteUnknown) }
    return (jpeg as Data, size.0, size.1)
  }
}
