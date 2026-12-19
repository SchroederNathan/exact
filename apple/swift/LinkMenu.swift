import UIKit

@MainActor
final class LinkMenu: UIContextMenuInteraction {
  // Two different links can produce identical visible actions. The menu
  // opened last owns those actions even when neither aim changed a row.
  private static let token = NSObject()
  private final class Requests {
    var opening: NSObject?
    private var last: UInt64 = 0

    func next() -> UInt64? {
      guard last != .max else { return nil }
      last += 1
      return last
    }
  }

  let id: UInt32
  let generation: UInt32

  init(_ host: SessionView, _ node: ExactSceneNode) {
    id = node.node
    generation = node.generation
    super.init(delegate: host)
  }

  // UIKit can defer the provider past a new opening or a recycled link.
  // Capture its identity at configuration, then use the same check before
  // posting the context action, reading the menu and selecting an action.
  typealias Provider = (@escaping ([UIMenuElement]) -> Void) -> Void

  func provider(_ host: SessionView) -> Provider? {
    guard let scene = host.snapshot, let menu = source(host) else { return nil }
    let before = scene.header
    let destination = scene.hrefValue(id)
    let key = Unmanaged.passUnretained(Self.token).toOpaque()
    let requests = objc_getAssociatedObject(host, key) as? Requests ?? Requests()
    let opening = NSObject()
    requests.opening = opening
    objc_setAssociatedObject(host, key, requests, .OBJC_ASSOCIATION_RETAIN_NONATOMIC)
    let valid: @MainActor (Snapshot) -> Bool = { [weak host, weak self] live in
      guard requests.opening === opening, let host, let self, let root = self.source(host)
      else { return false }
      return before.session == live.header.session && before.generation == live.header.generation
        && live.hrefValue(self.id) == destination && root.node == menu.node
        && root.generation == menu.generation
    }
    return { [weak host, weak self] complete in
      guard let host, let self, let current = host.snapshot, host.acknowledgement == nil,
        valid(current), let target = current.nativeTarget(self.id),
        let request = requests.next(), host.postNativeInput(target, .contextmenu, request: request)
      else { return complete([]) }
      // A repeated aim may succeed without changing any row.
      host.runPosted(shown: true, menu: request) { [weak host] delivered in
        guard delivered, let host, let applied = host.snapshot, valid(applied)
        else { return complete([]) }
        complete(menuElements(host, applied, menu, valid: valid))
      }
    }
  }

  func source(_ host: SessionView) -> ExactSceneNode? {
    guard let control = view as? UIControl, control.window != nil, control.isEnabled,
      host.views[id] === control, let snapshot = host.snapshot,
      snapshot.acceptsTarget(id, generation: generation),
      let binding: ExactSceneContextMenu = snapshot.row(id, .contextmenu)
    else { return nil }
    return snapshot.node(binding.target)
  }
}

@MainActor
func bindLinkMenu(_ host: SessionView, _ view: UIView, _ node: ExactSceneNode?) {
  guard view is UIControl else { return }
  let binding: ExactSceneContextMenu? = node.flatMap { host.snapshot?.row($0.node, .contextmenu) }
  if let current = view.interactions.first(where: { $0 is LinkMenu }) as? LinkMenu {
    if binding != nil, current.id == node?.node, current.generation == node?.generation,
      current.delegate === host
    {
      return
    }
    view.removeInteraction(current)
  }
  if binding != nil, let node { view.addInteraction(LinkMenu(host, node)) }
}

extension SessionView: UIContextMenuInteractionDelegate {
  func contextMenuInteraction(
    _ interaction: UIContextMenuInteraction, configurationForMenuAtLocation location: CGPoint
  ) -> UIContextMenuConfiguration? {
    guard let provider = (interaction as? LinkMenu)?.provider(self) else { return nil }
    return UIContextMenuConfiguration(identifier: nil, previewProvider: nil) { _ in
      let deferred = UIDeferredMenuElement.uncached { complete in provider(complete) }
      return UIMenu(children: [deferred])
    }
  }
}
