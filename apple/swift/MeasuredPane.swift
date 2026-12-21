import UIKit

// Arranged panes have a fixed root. Search panes acquire theirs when results arrive.
@MainActor
class MeasuredPane: UIViewController {
  typealias Lookup = @MainActor (SessionView, UInt32) -> UIView?
  private let lookup: Lookup
  private let fixedRoot: Bool
  weak var host: SessionView?
  var node: UInt32
  var generation: UInt32
  private var pending = false

  init(_ host: SessionView, _ lookup: @escaping Lookup, root: ExactSceneNode? = nil) {
    self.host = host
    self.lookup = lookup
    fixedRoot = root != nil
    node = root?.node ?? 0
    generation = root?.generation ?? 0
    super.init(nibName: nil, bundle: nil)
  }

  required init?(coder: NSCoder) { nil }

  override func loadView() {
    view = UIView()
    view.clipsToBounds = true
    view.backgroundColor = .systemBackground
    view.isHidden = !fixedRoot
  }

  override func viewDidLayoutSubviews() {
    super.viewDidLayoutSubviews()
    report()
  }

  override func viewSafeAreaInsetsDidChange() {
    super.viewSafeAreaInsetsDidChange()
    report()
  }

  override func viewLayoutMarginsDidChange() {
    super.viewLayoutMarginsDidChange()
    report()
  }

  override func viewDidAppear(_ animated: Bool) {
    super.viewDidAppear(animated)
    if fixedRoot { report() }
  }

  // UIKit can change bounds and insets in the same layout pass.
  func report() {
    guard !pending, fixedRoot || node != 0, viewIfLoaded?.window != nil else { return }
    pending = true
    DispatchQueue.main.async { [weak self] in
      guard let self else { return }
      self.pending = false
      guard let host = self.host, let session = host.session,
        self.view.window != nil, host.snapshot?.node(self.node)?.generation == self.generation,
        self.lookup(host, self.node) === self.view
      else { return }
      host.reportContentOwner(
        self.view, rect: self.view.safeAreaLayoutGuide.layoutFrame,
        node: self.node, generation: self.generation, session: session)
    }
  }

  func releaseOwner() {
    let id = ExactContentOwnerId(node: node, generation: generation)
    DispatchQueue.main.async { [weak host, lookup] in
      guard let host, let session = host.session,
        host.snapshot?.node(id.node)?.generation == id.generation,
        lookup(host, id.node) == nil
      else { return }
      if exact_session_update_owner(session, id, nil) > 0 { host.take() }
    }
  }
}
