import AppKit

/// Observe the saved toolbar. The page toolbar mirrors its mode in both directions.
class MacToolbarDisplay: NSToolbar {
  private var observation: NSKeyValueObservation?
  private var target: (id: UInt32, generation: UInt32)?
  private var reported: DisplayMode?
  private var pending: (mode: DisplayMode, refreshed: Bool)?
  // Control changes from form controls reserve the low word for the scene kind.
  private var request: UInt64 = 1 << 32

  @MainActor func reportChanges(_ id: UInt32, _ scene: Snapshot) {
    guard let generation = scene.node(id)?.generation,
      target?.id != id || target?.generation != generation
    else { return }
    target = (id, generation)
    pending = nil
    reported = nil
    observation = observe(\.displayMode, options: [.new]) { bar, _ in
      DispatchQueue.main.async { [weak bar] in bar?.reportMode() }
    }
  }

  // Retry after presentation if restoration or a cover prevented the last report.
  @MainActor func reportPendingMode() {
    if pending != nil {
      pending?.refreshed = true
      return
    }
    guard target != nil, reported != displayMode else { return }
    DispatchQueue.main.async { [weak self] in self?.reportMode() }
  }

  @MainActor func finishReport(_ ticket: UInt64, _ accepted: Bool) {
    guard ticket == request, let sent = pending else { return }
    pending = nil
    if accepted { reported = sent.mode }
    // A refusal alone must not keep posting against the same scene.
    if sent.refreshed || sent.mode != displayMode { reportPendingMode() }
  }

  @MainActor private func reportMode() {
    guard pending == nil, reported != displayMode, let target,
      let owner = delegate as? MacToolbarHost,
      owner.savedToolbar === self, let host = owner.host, macModalDialog(host) == nil,
      let session = host.session, let snapshot = host.snapshot,
      let row = snapshot.node(target.id), row.generation == target.generation,
      row.flags & (SceneFlag.disabled | SceneFlag.authoredInert) == 0,
      macHeaderCovered(snapshot, target.id),
      let parent = UInt32(exactly: snapshot.parent(target.id)), !snapshot.inert(parent)
    else { return }
    let value =
      switch displayMode {
      case .iconAndLabel: "both"
      case .labelOnly: "labels"
      default: "icons"
      }
    let input = ExactSceneTarget(
      revision: snapshot.header.revision, node: target.id, generation: target.generation)
    let kind = SceneNativeEvent.controlchange.rawValue
    if macCoreOffMain {
      request += 1
      guard postAppNativeEventWithRequest(session, input, kind, request, value, snapshot) else {
        return
      }
      pending = (displayMode, false)
    } else {
      guard postAppNativeEvent(session, input, kind, value, snapshot) else { return }
      reported = displayMode
    }
    host.take()
  }
}
