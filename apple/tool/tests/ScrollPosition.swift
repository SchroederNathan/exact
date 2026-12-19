enum SceneTable { case scrollposition }
struct Revision {
  let scroll_positions: [ExactSceneScrollPosition]
  var nodes = [Node]()
}

func checkPositionChanges() {
  let snapshot = Snapshot()
  let both = ExactSceneScrollPosition(node: 1, axes: 3, left: 0, top: 90)
  func change(_ next: ExactSceneScrollPosition?) -> [UInt32] {
    let revision = Revision(scroll_positions: next.map { [$0] } ?? [])
    let pending = ScrollPositionWrites(revision, snapshot)
    snapshot.position = next
    return pending.writes.map(\.axes)
  }
  precondition(change(both) == [3])
  precondition(change(both).isEmpty)
  var top = both
  top.axes = 2
  precondition(change(top).isEmpty)
  precondition(change(both) == [1])
  precondition(change(nil).isEmpty)
  precondition(change(both) == [3])
  let replacement = Node(node: 1, kind: SceneKind.scroll.rawValue, generation: 2)
  let pending = ScrollPositionWrites(Revision(scroll_positions: [], nodes: [replacement]), snapshot)
  precondition(pending.writes.map(\.axes) == [3])
}

final class SessionView {
  var views: [UInt32: UIView] = [:]
}

@main
struct ScrollPositionProbe {
  @MainActor static func main() {
    checkPositionChanges()
    let scroll = UIScrollView(frame: CGRect(x: 0, y: 0, width: 100, height: 100))
    scroll.contentSize = CGSize(width: 500, height: 500)
    scroll.contentInset = UIEdgeInsets(top: 10, left: 5, bottom: 20, right: 15)
    let host = SessionView()
    host.views[1] = scroll
    let snapshot = Snapshot()
    func publish(_ left: Float, _ top: Float, axes: UInt32 = 3, replacing: Bool = false) {
      let row = ExactSceneScrollPosition(node: 1, axes: axes, left: left, top: top)
      let writes = ScrollPositionWrites(
        Revision(scroll_positions: [row]), snapshot, replacing: replacing ? [1] : [])
      snapshot.position = row
      writes.apply(to: host)
    }

    publish(30, 50)
    precondition(scroll.contentOffset == CGPoint(x: 25, y: 40))

    // A swipe moves UIKit without changing the authored offsets. Count republishes those offsets.
    let swiped = CGPoint(x: 120, y: 160)
    scroll.setContentOffset(swiped, animated: false)
    publish(30, 50)
    precondition(scroll.contentOffset == swiped)
    publish(0, 50)
    precondition(scroll.contentOffset == CGPoint(x: -5, y: 160))
    scroll.setContentOffset(swiped, animated: false)
    publish(0, 600)
    precondition(scroll.contentOffset == CGPoint(x: 120, y: 420))
    publish(0, 600, replacing: true)
    precondition(scroll.contentOffset == CGPoint(x: -5, y: 420))
    // Rotation changes the port and adjusted insets. Republished values still belong to UIKit.
    scroll.bounds.size = CGSize(width: 180, height: 80)
    scroll.contentInset = UIEdgeInsets(top: 22, left: 10, bottom: 14, right: 8)
    scroll.setContentOffset(swiped, animated: false)
    publish(0, 600)
    precondition(scroll.contentOffset == swiped)
    publish(0, 600, axes: 1)
    precondition(scroll.contentOffset == swiped)
    // The top request was removed. Reintroducing the same number is a fresh write.
    publish(0, 600)
    precondition(scroll.contentOffset == CGPoint(x: 120, y: 434))
    publish(0, 0, axes: 2)
    precondition(scroll.contentOffset == CGPoint(x: 120, y: -22))
    publish(800, 0)
    precondition(scroll.contentOffset == CGPoint(x: 328, y: -22))
    print("scroll positions passed")
  }
}
