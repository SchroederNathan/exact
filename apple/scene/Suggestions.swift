import Foundation

struct SuggestionToken: Equatable {
  let owner: UInt32
  let generation: UInt32
  let key: [UInt8]
  let offered: Bool
  let disabled: Bool
}

@inline(__always) private func suggestionTokens<T>(_: T, _: UInt32) -> [[UInt8]: SuggestionToken] {
  [:]
}

struct FieldSuggestion: Equatable {
  let node: UInt32
  let generation: UInt32
  let label: String
  let subtitle: String
  let value: String
  let token: SuggestionToken?
  let disabled: Bool
}

extension Snapshot {
  func suggestionList(for field: UInt32) -> UInt32? {
    let name = suggestion(self, field)
    guard !name.isEmpty else { return nil }
    // A repeated component can have several copies of the same literal id.
    var branch = field
    while let parent = UInt32(exactly: parent(branch)) {
      let siblings = children(parent).filter { $0 != branch }
      if let list = subtree(siblings).first(where: {
        node($0)?.kind == SceneKind.box.rawValue && suggestion(self, $0) == name
      }) {
        return list
      }
      branch = parent
    }
    return nil
  }

  func choices(
    for field: UInt32, draft: String, tokensBound: Bool = true, includingDisabled: Bool = false
  )
    -> [FieldSuggestion]
  {
    guard let list = suggestionList(for: field) else { return [] }
    let tokens = tokensBound ? suggestionTokens(self, field) : [:]
    return children(list).compactMap { id in
      guard let row = node(id) else { return nil }
      let value = option(id).value
      let token = tokens.isEmpty ? nil : tokens[Array(value.utf8)]
      let disabled =
        row.flags & (SceneFlag.disabled | SceneFlag.authoredInert) != 0 || token?.disabled == true
      guard !value.isEmpty, token?.offered != false, includingDisabled || !disabled else {
        return nil
      }
      let label = text(id)
      let subtitle = suggestion(self, id)
      guard
        token != nil
          || value != draft
            && (draft.isEmpty
              || [label, subtitle, value].contains(where: {
                $0.localizedCaseInsensitiveContains(draft)
              }))
      else { return nil }
      return FieldSuggestion(
        node: id, generation: row.generation, label: label.isEmpty ? value : label,
        subtitle: subtitle, value: value, token: token, disabled: disabled)
    }
  }
}
