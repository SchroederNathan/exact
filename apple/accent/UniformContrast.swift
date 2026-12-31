import UIKit

/// Has the uniform renderer show the colours that the scene has two forms of as UIKit has them for a
/// person who asks for more contrast (LLP 1172.023.007 D21).
@MainActor func readContrast(_ pages: UniformPages) {
  guard let host = pages.host else { return }
  let raised = host.traitCollection.accessibilityContrast == .high
  let contrast = raised ? "raised" : ""
  guard pages.coloured != contrast else { return }
  pages.coloured = contrast
  exact_uniform_contrast(
    pages.view, Unmanaged.passUnretained(host).toOpaque(), raised ? raisedPair : nil)
}

private typealias Raise =
  @convention(c) (UnsafeMutableRawPointer?, UnsafeMutablePointer<UInt32>?) -> Void

@MainActor private let raisedPair: Raise = { host, pair in
  MainActor.assumeIsolated {
    guard let host, let pair else { return }
    let view = Unmanaged<SessionView>.fromOpaque(host).takeUnretainedValue()
    (pair[0], pair[1]) = systemPair(view, pair[0], pair[1])
  }
}
