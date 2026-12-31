func suggestionTokens(_ scene: Snapshot, _ field: UInt32) -> [[UInt8]: SuggestionToken] {
  guard let hints: ExactSceneFieldHints = scene.row(field, .fieldhints), hints.search != 0,
    let parent = UInt32(exactly: scene.parent(field)),
    let owner = scene.children(parent).first(where: scene.hasSearchTokens),
    let node = scene.node(owner)
  else { return [:] }
  let hidden = scene.displayNone(owner)
  let enabled = scene.acceptsTarget(owner, generation: node.generation)
  var result = [[UInt8]: SuggestionToken]()
  for (id, filter) in zip(scene.children(owner), scene.searchFilters(owner)) {
    guard let option = scene.node(id) else { continue }
    let key = filter.key
    result[key] = SuggestionToken(
      owner: owner, generation: node.generation, key: key,
      offered: !hidden && !filter.selected,
      disabled: !enabled || option.flags & (SceneFlag.disabled | SceneFlag.authoredInert) != 0)
  }
  return result
}
