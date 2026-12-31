import UIKit

extension TextInputView {
  @MainActor func queryStart(_ view: UIView) -> UITextPosition? {
    (view as? UISearchTextField)?.textualRange.start
  }
}

@MainActor func searchQueryRange(_ field: UISearchTextField, _ range: NSRange) -> NSRange {
  // UISearchBar counts token attachments in its delegate range. The inline editor
  // already reports offsets within the query.
  let offset = field.offset(from: field.beginningOfDocument, to: field.textualRange.start)
  return NSRange(max(0, range.location - offset)..<max(0, NSMaxRange(range) - offset))
}

@MainActor func gateSearchTokens(_ host: SessionView, _ id: UInt32, _ view: UIView) -> Bool {
  guard view is UIButton, host.snapshot?.hasSearchTokens(id) == true else { return false }
  inlineSearchTokens(host, id)
  return true
}

@MainActor func inlineSearchTokens(_ host: SessionView, _ id: UInt32) {
  guard let scene = host.snapshot, let parent = UInt32(exactly: scene.parent(id)) else { return }
  let siblings = scene.children(parent)
  let owner = siblings.first(where: scene.hasSearchTokens)
  if owner == id {
    host.views[id]?.accessibilityElementsHidden = true
    host.views[id]?.isAccessibilityElement = false
  }
  guard let field = siblings.lazy.compactMap({ host.views[$0] as? UISearchTextField }).first,
    !nativeSearchField(field)
  else { return }
  syncSearchTokens(host, field, scene, owner)
}

@MainActor func retireSearchTokens(_ input: UITextField) {
  guard let field = input as? UISearchTextField,
    objc_getAssociatedObject(field, SearchTokens.key) != nil
  else { return }
  objc_setAssociatedObject(field, SearchTokens.key, nil, .OBJC_ASSOCIATION_RETAIN_NONATOMIC)
  // UIKit may still own a candidate in the editor it just replaced.
  if field.markedTextRange == nil { field.tokens = [] }
  field.allowsDeletingTokens = true
}

func isTokenSelect(_ scene: Snapshot, _ id: UInt32) -> Bool {
  scene.hasSearchTokens(id)
}

@MainActor func syncSearchTokens(
  _ host: SessionView, _ field: UISearchTextField, _ scene: Snapshot, _ id: UInt32?
) {
  let previous = objc_getAssociatedObject(field, SearchTokens.key) as? SearchTokens
  guard let id, scene.hasSearchTokens(id), let node = scene.node(id) else {
    if previous != nil { retireSearchTokens(field) }
    return
  }
  let binding = (id, node.generation)
  let tokens: SearchTokens
  if let previous, previous.binding == binding, previous.host === host {
    tokens = previous
  } else {
    tokens = SearchTokens(host, field, binding)
    objc_setAssociatedObject(field, SearchTokens.key, tokens, .OBJC_ASSOCIATION_RETAIN_NONATOMIC)
  }
  tokens.apply()
}

@MainActor func searchTokensBound(_ field: UITextField) -> Bool {
  objc_getAssociatedObject(field, SearchTokens.key) != nil
}

@MainActor func addSearchToken(
  _ field: UITextField, _ id: UInt32, _ generation: UInt32, _ key: [UInt8]
) -> Bool {
  guard let tokens = objc_getAssociatedObject(field, SearchTokens.key) as? SearchTokens,
    tokens.binding == (id, generation)
  else { return false }
  return tokens.insert(key)
}

@MainActor private final class SearchTokens: NSObject {
  static let key = unsafeBitCast(SearchTokens.self, to: UnsafeRawPointer.self)
  weak var host: SessionView?
  weak var field: UISearchTextField?
  let binding: (UInt32, UInt32)
  private var shown = [SearchFilter]()
  private var composition: CFRunLoopObserver?
  private var pending = 0

  init(_ host: SessionView, _ field: UISearchTextField, _ binding: (UInt32, UInt32)) {
    self.host = host
    self.field = field
    self.binding = binding
    super.init()
    // Token-only deletion and Undo need not send a search bar edit.
    NotificationCenter.default.addObserver(
      self, selector: #selector(changed), name: UITextField.textDidChangeNotification, object: field
    )
  }

  deinit { composition.map(CFRunLoopObserverInvalidate) }

  private var scene: Snapshot? {
    guard let field, let host, host.views[UInt32(clamping: field.tag)] === field,
      let scene = host.snapshot, scene.node(binding.0)?.generation == binding.1,
      scene.hasSearchTokens(binding.0)
    else { return nil }
    return scene
  }

  private func keys(_ field: UISearchTextField) -> [[UInt8]] {
    field.tokens.compactMap { ($0.representedObject as? String).map { Array($0.utf8) } }
  }

  func apply() {
    guard let field, let scene else { return }
    field.allowsDeletingTokens = scene.acceptsTarget(binding.0, generation: binding.1)
    guard pending == 0 else { return }
    let next = scene.searchFilters(binding.0).filter(\.selected)
    if keys(field) == next.map(\.key),
      shown.elementsEqual(next, by: { $0.title.utf8.elementsEqual($1.title.utf8) })
    {
      return
    }
    // Even removing a single token commits UIKit's candidate. Apply the latest
    // selection when the input method releases the text, including a silent unmark.
    if field.markedTextRange != nil {
      guard composition == nil else { return }
      composition = CFRunLoopObserverCreateWithHandler(
        nil, CFRunLoopActivity.beforeWaiting.rawValue, true, 0
      ) { [weak self] observer, _ in
        guard self?.field?.markedTextRange == nil else { return }
        CFRunLoopObserverInvalidate(observer)
        self?.composition = nil
        self?.apply()
      }
      CFRunLoopAddObserver(CFRunLoopGetMain(), composition, .commonModes)
      return
    }
    shown = next
    field.tokens = next.map {
      let token = UISearchToken(icon: nil, text: $0.title)
      token.representedObject = $0.value
      return token
    }
  }

  func insert(_ key: [UInt8]) -> Bool {
    guard pending == 0, let scene, let host,
      scene.acceptsTarget(binding.0, generation: binding.1)
    else { return false }
    let options = scene.searchFilters(binding.0)
    guard options.contains(where: { $0.key == key && !$0.selected }) else { return false }
    return propose(options.filter { $0.selected || $0.key == key }, host)
  }

  @objc private func changed() {
    guard let field, let host, let scene else { return }
    let values = keys(field)
    guard values != shown.map(\.key) else { return }
    guard scene.acceptsTarget(binding.0, generation: binding.1) else { return apply() }
    let selected = Set(values)
    let options = scene.searchFilters(binding.0)
    let visible = options.filter { selected.contains($0.key) }
    guard visible.map(\.key) != shown.map(\.key) else { return apply() }
    var next = visible
    if composition != nil {
      // Apply just the user's change to the selection waiting for the mark to clear.
      let changed = selected.symmetricDifference(shown.map(\.key))
      next = options.filter { changed.contains($0.key) ? selected.contains($0.key) : $0.selected }
    }
    shown = visible
    propose(next, host)
  }

  @discardableResult
  private func propose(_ next: [SearchFilter], _ host: SessionView) -> Bool {
    pending += 1
    let finish = { [weak self] (_: Bool) in
      guard let self else { return }
      self.pending -= 1
      self.apply()
    }
    let wire = next.map { $0.value + "\0" }.joined()
    let sent = host.deliverSelectValue(binding.0, wire, completion: finish)
    if !sent { finish(false) }
    return sent
  }
}
