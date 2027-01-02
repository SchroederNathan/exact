import Foundation

/// Measurements for one window since the previous read. `late1` includes `late2plus`.
public struct ExactFrameRollup: Encodable, Sendable {
  public let commits: Int
  public let late1: Int
  public let late2plus: Int
  public let overrunMsTotal: Double
  public let maxBudgetRatio: Double
  public let exposureMs: Double
  public let observerUs: Double
  public let refreshHz: Int
}

struct FrameRollupCounter {
  private struct Verdict {
    let overrun: Double
    let hz: Int
    let ratio: Double
    let update: Double?

    var late: Bool { overrun > 0 }
    var veryLate: Bool { overrun >= 1 / Double(hz) }
  }

  // Keep the latest verdict separate so replacing it can lower even the maximum.
  private var pending: Verdict?
  private var commits = 0
  private var late1 = 0
  private var late2plus = 0
  private var overrun = 0.0
  private var maxRatio = 0.0
  private let started: Double
  var observerSeconds = 0.0

  init(started: Double) { self.started = started }

  mutating func commit(
    elapsed: Double, overrun: Double, hz: Int, update: Double? = nil, replacing: Bool = false
  ) {
    if replacing {
      guard let update, pending?.update == update else { return }
    } else {
      settle()
      commits += 1
    }
    pending = Verdict(overrun: overrun, hz: hz, ratio: max(0, elapsed) * Double(hz), update: update)
  }

  private mutating func settle() {
    guard let pending else { return }
    if pending.late { late1 += 1 }
    if pending.veryLate { late2plus += 1 }
    overrun += max(0, pending.overrun)
    maxRatio = max(maxRatio, pending.ratio)
  }

  mutating func readAndReset(at now: Double, idleHz: Int) -> ExactFrameRollup {
    settle()
    let report = ExactFrameRollup(
      commits: commits, late1: late1, late2plus: late2plus, overrunMsTotal: overrun * 1_000,
      maxBudgetRatio: maxRatio, exposureMs: (now - started) * 1_000,
      observerUs: observerSeconds * 1_000_000, refreshHz: pending?.hz ?? idleHz)
    self = FrameRollupCounter(started: now)
    return report
  }
}
