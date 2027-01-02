import AppKit
@_spi(FrameHealth) import ExactAppModules

final class SessionView: NSView {
  func take(outermost: Bool = true, apply: () -> Void) {
    // Transaction from SessionView.take
    apply()
  }
}

@main
struct MacRollup {
  @MainActor static func main() {
    _ = NSApplication.shared
    let window = NSWindow()
    let other = NSWindow()
    let view = SessionView()
    precondition(ExactFrameHealth.readAndReset(in: window).commits == 0)
    precondition(ExactFrameHealth.readAndReset(in: other).commits == 0)
    view.take { window.contentView = view }
    precondition(ExactFrameHealth.readAndReset(in: window).commits == 1, "attached during apply")
    view.take { view.take(outermost: false) {} }
    precondition(ExactFrameHealth.readAndReset(in: other).commits == 0)
    let report = ExactFrameHealth.readAndReset(in: window)
    precondition(report.commits == 1, "nested revision")
    let budget = 1 / Double(report.refreshHz)
    for duration in [budget, 2 * budget] {
      ExactFrameHealth.record(in: window, started: 0, finished: duration)
    }
    let late = ExactFrameHealth.readAndReset(in: window)
    precondition(late.commits == 2 && late.late1 == 1 && late.late2plus == 1)
    precondition(late.maxBudgetRatio == 2)
    view.take {}
    ExactFrameHealth.stop(in: window)
    view.take {}
    precondition(ExactFrameHealth.readAndReset(in: window).commits == 0)
  }
}
