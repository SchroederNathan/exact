import Foundation

@MainActor struct ParagraphLinks: Equatable {
  var isEmpty: Bool { true }

  init(_: Snapshot, _: UInt32, matching _: String? = nil) {}

  @inline(__always) func applying(_: NSAttributedString.Key, to source: NSAttributedString)
    -> NSAttributedString
  {
    source
  }
}
