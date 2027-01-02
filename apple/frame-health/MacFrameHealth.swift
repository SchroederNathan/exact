import AppKit
@_spi(FrameHealth) import ExactAppModules

@MainActor func beginMacFrameHealth(_ host: SessionView, outermost: Bool) -> (NSWindow?, Double)? {
  outermost ? (host.window, CACurrentMediaTime()) : nil
}

@MainActor func commitMacFrameHealth(_ host: SessionView, _ start: (NSWindow?, Double)?) {
  CATransaction.commit()
  guard let start else { return }
  let finished = CACurrentMediaTime()
  if let window = start.0 ?? host.window {
    ExactFrameHealth.record(in: window, started: start.1, finished: finished)
  }
}
