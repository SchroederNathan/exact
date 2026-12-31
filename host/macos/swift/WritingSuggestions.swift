import AppKit

/// Inline predictions and Writing Tools, which finish or rewrite a person's sentence.
struct MacWritingSuggestions: Equatable {
  let predictionsOff: Bool
  let toolsOff: Bool

  init(_ disabled: UInt32) {
    predictionsOff = disabled & 8 != 0
    toolsOff = disabled & 32 != 0
  }

  /// The fields of a window share an editor. AppKit resets only its Writing Tools for the next
  /// field, so each setting is compared by itself.
  @MainActor func apply(to editor: NSTextView, replacing old: Self?) {
    guard #available(macOS 14.0, *) else { return }
    if old?.predictionsOff != predictionsOff, (editor.inlinePredictionType == .no) != predictionsOff
    {
      editor.inlinePredictionType = predictionsOff ? .no : .default
    }
    if #available(macOS 15.0, *), old?.toolsOff != toolsOff,
      (editor.writingToolsBehavior == .none) != toolsOff
    {
      editor.writingToolsBehavior = toolsOff ? .none : .default
    }
  }
}
