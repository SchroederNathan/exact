@main struct Test {
  final class Lens {
    let front: Bool
    init(_ front: Bool) { self.front = front }
  }

  static func main() {
    let feed = CameraPreview<Lens>()
    precondition(feed.select(false))
    let first = feed.open(Lens.init)!
    precondition(feed.state.rawValue == "starting" && feed.shutter() == nil)
    precondition(feed.select(true))
    feed.close()
    let front = feed.open(Lens.init)!
    precondition(!feed.ready(first) && front.front && feed.ready(front))
    precondition(feed.state.rawValue == "live" && !feed.retake())
    precondition(feed.select(false))
    feed.close()
    let back = feed.open(Lens.init)!
    precondition(!back.front && feed.ready(back))
    precondition(feed.shutter() === back && feed.shutter() == nil)
    precondition(!feed.select(true) && !feed.retake())
    precondition(feed.hold(back))
    feed.close()
    precondition(!feed.select(false) && feed.open(Lens.init) == nil)
    feed.hidden = true
    feed.close()
    feed.hidden = false
    precondition(feed.state.rawValue == "review" && feed.open(Lens.init) == nil)
    precondition(feed.retake() && !feed.retake())
    let next = feed.open(Lens.init)!
    precondition(!next.front && feed.ready(next) && feed.shutter() === next)
    feed.hidden = true
    feed.close()
    precondition(feed.select(true) && feed.open(Lens.init) == nil)
    feed.hidden = false
    let last = feed.open(Lens.init)!
    precondition(last.front && !feed.hold(next))
    feed.destroy()
    precondition(!feed.ready(last) && feed.open(Lens.init) == nil)
  }
}
