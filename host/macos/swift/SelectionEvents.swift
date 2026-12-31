import AppKit

@MainActor protocol MacSelectionSource {
  func sourceForSelection(_ selection: inout NSRange) -> String
}

@MainActor final class MacSelections {
  var revision: UInt64 = 0

  func post(
    _ host: SessionView, _ scene: Snapshot, _ node: ExactSceneNode, _ event: SceneNativeEvent,
    _ record: String
  ) {
    guard !host.retired, host.snapshot === scene, let session = host.session else { return }
    let target = ExactSceneTarget(
      revision: scene.header.revision, node: node.node, generation: node.generation)
    revision += 1
    if postAppNativeEventWithRequest(session, target, event.rawValue, revision, record, scene)
      || !macCoreOffMain
    {
      host.take()
    }
  }
}

@MainActor final class MacSelectionWatch: NSObject {
  private weak var host: SessionView?
  private(set) weak var owner: NSView?
  private(set) weak var editor: NSTextView?
  private var id: UInt32 = 0
  private var generation: UInt32 = 0
  private var paragraph: Bool { macSelectsDocuments && owner is SceneTextView }
  private var scheduled = false
  private var changed = false
  private var last: NSRange?
  private var reportedEdit = false
  var saved: NSRange?
  var direction = "none"

  func reset() {
    changed = false
    last = nil
    reportedEdit = false
    saved = nil
    direction = "none"
  }

  func bind(
    _ host: SessionView, _ id: UInt32, _ view: NSView, _ editor: NSTextView?
  ) {
    guard let node = host.snapshot?.node(id) else { return }
    let sameOwner = owner === view && self.id == id && generation == node.generation
    if sameOwner && self.editor === editor { return }
    if !sameOwner { reset() }
    self.host = host
    self.id = id
    self.owner = view
    self.editor = editor
    generation = node.generation
    let center = NotificationCenter.default
    center.removeObserver(self)
    guard let editor else { return }
    center.addObserver(
      self, selector: #selector(selectionChanged), name: NSTextView.didChangeSelectionNotification,
      object: editor)
  }

  private var current: Bool {
    guard let host, let owner, !host.retired,
      host.snapshot?.node(id)?.generation == generation,
      (appSearchField(host, id) ?? host.views[id]) === owner
    else { return false }
    if let line = owner as? NSTextField { return line.currentEditor() === editor }
    return editor?.isDescendant(of: owner) == true
  }

  // The engine delivers both handlers from this edit. Keep any later caret move.
  func reported(_ range: NSRange) {
    reportedEdit = true
    changed = false
    direction = selectionMode(range, "none")
    last = range
    saved = range
  }

  // An input method can replace the character before the caret without moving it.
  // The same range then belongs to a new source string.
  func edited() {
    if !reportedEdit { last = nil }
    reportedEdit = false
    selectionChanged()
  }

  @objc func selectionChanged() {
    macTextChanged(self)
    guard current, let editor else { return }
    guard !editor.hasMarkedText() else {
      changed = false
      return
    }
    let range = editor.selectedRange()
    let directed = direction == "forward" || direction == "backward"
    selected(range, direction: saved == range && directed ? direction : "none")
  }

  private func selectionMode(_ range: NSRange, _ direction: String) -> String {
    guard range.length == 0, let area = editor, area is MacSelectionSource, direction == "none"
    else { return direction }
    return area.selectionAffinity == .upstream ? "upstream" : "downstream"
  }

  func selected(_ range: NSRange, direction: String) {
    macTextChanged(self)
    let mode = selectionMode(range, direction)
    changed = changed || range != last || mode != self.direction
    self.direction = mode
    saved = range
    refresh()
  }

  func refresh() {
    guard !scheduled, changed else { return }
    scheduled = true
    DispatchQueue.main.async { [weak self] in self?.send() }
  }

  private func send() {
    scheduled = false
    guard changed, current, let host, let scene = host.snapshot,
      let owner, let node = scene.node(id), host.acceptsMacEditor(node, scene)
    else { return }
    // The end of the composition reports the selection.
    guard editor?.hasMarkedText() != true else {
      changed = false
      return
    }
    let secure = owner is NSSecureTextField
    let value = editor?.string ?? (owner as? NSTextField)?.stringValue ?? ""
    let range = editor?.selectedRange() ?? saved ?? NSRange()
    guard range.location != NSNotFound, NSMaxRange(range) <= value.utf16.count else { return }
    var offsets = range
    let source = (editor as? MacSelectionSource)?.sourceForSelection(&offsets) ?? value
    // The worker can have published the controlled echo before AppKit takes it.
    if macCoreOffMain, node.flags & SceneFlag.fieldInput != 0, !macEditsSettled(host),
      !source.utf8.elementsEqual(scene.text(id).utf8), host.sessionError().isEmpty
    {
      scheduled = true
      DispatchQueue.main.asyncAfter(deadline: .now() + .milliseconds(2)) { [weak self] in
        self?.send()
      }
      return
    }
    changed = false
    last = range
    var selected = source
    if paragraph {
      let original = scene.text(id)
      let style: ExactSceneTextStyle? = scene.row(id, .textstyle)
      let white = style.map(snapshotTextStyleExtra)?.whitespace ?? 0
      if let own = paragraphSourceRange(
        range, original, value, white,
        labelAt: { index in editor?.textStorage.flatMap { paragraphLabel($0, index) } })
      {
        offsets = own
        selected = (original as NSString).substring(with: own)
      } else if original.isEmpty {
        // A paragraph made of child runs has no single source string.
        offsets = atomOffsets(owner, range)
        selected = atomWords(owner, range, (value as NSString).substring(with: range))
      } else {
        return
      }
    }
    var record =
      "\(offsets.location) \(NSMaxRange(offsets)) \(direction) change" + macTextName(self)
    if paragraph, let editor, range.length > 0 {
      for rect in macTextSegments(editor, range, host) {
        record += " \(rect.minX) \(rect.minY) \(rect.width) \(rect.height)"
      }
    }
    record += "\n"
    if !secure { record += selected }
    host.editorData.selections.post(host, scene, node, .selectionchange, record)
  }
}

// A field-only host has no paragraph reader.
@inline(__always) private func paragraphSourceRange<T>(
  _: NSRange, _: T, _: String, _: UInt32, labelAt: (Int) -> String?
) -> NSRange? { nil }

// An app with inline atoms links the concrete overloads.
@inline(__always) private func atomOffsets<T>(_: T, _ range: NSRange) -> NSRange { range }
@inline(__always) private func atomWords<T>(_: T, _: NSRange, _ text: String) -> String { text }
@inline(__always) private func paragraphLabel<T>(_: T, _: Int) -> String? { nil }
