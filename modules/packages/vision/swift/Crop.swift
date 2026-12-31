import ExactModules
import Foundation
import ImageIO

extension ExactVisionModule {
  func cropImage(context call: CallContext, args: ExactVision_CropImageArgs) async throws -> String
  {
    try await copy("crop.png", call) { url in
      try await scan(args.image, call) { picture in
        let crop = try picture.part(args.crop)
        guard
          let destination = CGImageDestinationCreateWithURL(
            url as CFURL, "public.png" as CFString, 1, nil)
        else {
          throw CocoaError(.fileWriteUnknown)
        }
        CGImageDestinationAddImage(destination, crop, nil)
        guard CGImageDestinationFinalize(destination) else { throw CocoaError(.fileWriteUnknown) }
      }
    }.path
  }
}
