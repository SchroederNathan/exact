import AppKit

// AppKit announces marked edits through the selection. A cancellation
// can remove the range without sending a text change.
@MainActor final class MacComposition: NSObject {
  private weak var field: (any MacTextDraft)?
  private weak var editor: NSTextView?
  private var generation: UInt32 = 0
  /// The surroundings of the marked range, and whether the app heard the start.
  private var marked: (prefix: Int, suffix: Int, heard: Bool)?
  private var start = MacCompositionStart()
  var active: Bool { marked != nil }

  func focus(_ field: any MacTextDraft, _ editor: NSTextView?) {
    guard let editor, let generation = field.host?.compositionGeneration(field) else { return }
    if self.editor === editor && self.generation == generation { return }
    stop()
    self.field = field
    self.editor = editor
    self.generation = generation
    NotificationCenter.default.addObserver(
      self, selector: #selector(changed), name: NSTextView.didChangeSelectionNotification,
      object: editor)
    changed()
  }

  func stop() {
    NotificationCenter.default.removeObserver(self)
    editor = nil
    marked = nil
  }

  @objc private func changed() {
    guard let editor else { return }
    let range = editor.markedRange()
    if range.length > 0 && range.location != NSNotFound {
      // Only the first range has stable surroundings. During unmarking AppKit
      // can report the old range against text that already lost the candidate.
      guard marked == nil else { return }
      let length = editor.string.utf16.count
      let tail = length - NSMaxRange(range)
      guard tail >= 0 else { return }
      marked = (range.location, tail, false)
      let heard = start.begin(field, editor, range.location, tail, generation)
      marked?.heard = heard
    } else if marked == nil {
      start.keep(field, editor)
    } else {
      // unmarkText first removes the candidate, then inserts the confirmed text.
      DispatchQueue.main.async { [weak self, weak editor] in
        guard let self, let editor, editor === self.editor, editor.markedRange().length == 0 else {
          return
        }
        self.take()?()
      }
    }
  }

  /// The app disables the editor, or makes it read-only. It hears the end if it heard the start.
  func interrupt() {
    let heard = marked?.heard == true
    if let complete = take(), heard { DispatchQueue.main.async(execute: complete) }
  }

  func take() -> (() -> Void)? {
    guard let marked, let field, let editor else { return nil }
    self.marked = nil
    // Inline images occupy one editor position but expand in the draft.
    let data = String(editor.string.utf16.dropFirst(marked.prefix).dropLast(marked.suffix)) ?? ""
    let text = field.draftText
    start.keep(field, editor)
    return { [generation] in
      field.host?.deliverComposition(field, generation, text, data, heard: marked.heard)
      if let pending = field.pendingValue { field.applyControlledValue(pending) }
    }
  }
}

extension SessionView {
  func compositionGeneration(_ field: any MacTextDraft, heard: Bool = false) -> UInt32? {
    let id = field.nodeId
    guard mounts(field), let scene = snapshot, let node = scene.node(id),
      let hints: ExactSceneFieldHints = scene.row(id, .fieldhints), hints.editor_events & 10 != 0,
      heard || acceptsMacEditor(node, scene)
    else { return nil }
    return node.generation
  }

  func postComposition(
    _ field: any MacTextDraft, _ generation: UInt32, _ kind: SceneNativeEvent, _ value: String,
    _ data: String, heard: Bool = false
  ) -> Bool {
    flushPendingFocusOut()
    guard compositionGeneration(field, heard: heard) == generation, let session, let snapshot else {
      return false
    }
    let target = ExactSceneTarget(
      revision: snapshot.header.revision, node: field.nodeId, generation: generation)
    let request = UInt64(data.utf8.count) << 1 | (field is NSSecureTextField ? 1 : 0)
    return postAppNativeEventWithRequest(
      session, target, kind.rawValue, request, data + value, snapshot)
  }

  func deliverComposition(
    _ field: any MacTextDraft, _ generation: UInt32, _ value: String, _ data: String, heard: Bool
  ) {
    if postComposition(field, generation, .compositionend, value, data, heard: heard) {
      if macCoreOffMain, field.pendingValue != nil {
        pendingCompletions.fields[field.nodeId] = generation
        field.pendingValue = nil
      }
      take()
    }
  }
}

// A completion may publish another field or no scene at all. Reconcile the
// original mount with its latest binding once the worker covers the edit.
struct MacPendingCompletions {
  var fields = [UInt32: UInt32]()

  @MainActor func retry(_ host: SessionView) {
    guard let scene = host.snapshot else { return }
    for (id, generation) in fields {
      if let node = scene.node(id), node.generation == generation {
        if !macFieldSettled(host, node) { continue }
        let view = appSearchField(host, id) ?? host.views[id]
        let field = ((view as? NSScrollView)?.documentView ?? view) as? MacTextDraft
        if macFieldHasValue(node.flags) { field?.applyControlledValue(scene.text(id)) }
      }
      host.pendingCompletions.fields[id] = nil
    }
  }
}
