import Foundation

@main
struct FrameRollup {
  static func main() throws {
    var counter = FrameRollupCounter(started: 10)
    counter.commit(elapsed: 1, overrun: 1, hz: 60, update: 0, replacing: true)
    counter.commit(elapsed: 0.01, overrun: 0, hz: 60)
    counter.commit(elapsed: 0.02, overrun: 0.005, hz: 60)
    counter.commit(elapsed: 0.05, overrun: 0.025, hz: 60)
    counter.commit(elapsed: 0.05, overrun: 0.04, hz: 120, update: 11)
    counter.commit(elapsed: 0.006, overrun: -0.002, hz: 120, update: 11, replacing: true)
    counter.commit(elapsed: 1, overrun: 1, hz: 60, update: 12, replacing: true)
    counter.commit(elapsed: 1, overrun: 1, hz: 60, replacing: true)
    counter.observerSeconds += 0.000123
    let report = counter.readAndReset(at: 11.5, idleHz: 60)
    let payload = try JSONDecoder().decode(
      [String: Double].self, from: JSONEncoder().encode(report))
    precondition(payload.count == 8)
    precondition(payload["commits"] == 4 && payload["late1"] == 2 && payload["late2plus"] == 1)
    precondition(abs(payload["overrunMsTotal"]! - 30) < 0.000001)
    precondition(abs(payload["maxBudgetRatio"]! - 3) < 0.000001)
    precondition(payload["exposureMs"] == 1500)
    precondition(abs(payload["observerUs"]! - 123) < 0.000001)
    precondition(payload["refreshHz"] == 120)

    // A second commit across the cut cannot alter the snapshot or become a new update.
    counter.commit(elapsed: 0.05, overrun: 0.04, hz: 120, update: 11, replacing: true)
    let idle = counter.readAndReset(at: 12, idleHz: 60)
    precondition(idle.commits == 0 && idle.late1 == 0 && idle.late2plus == 0)
    precondition(idle.maxBudgetRatio == 0 && idle.overrunMsTotal == 0 && idle.observerUs == 0)
    precondition(idle.exposureMs == 500 && idle.refreshHz == 60)

    counter.commit(elapsed: 1.0 / 30, overrun: 1.0 / 60, hz: 60)
    counter.commit(elapsed: 1.0 / 40, overrun: 1.0 / 60, hz: 120)
    let changed = counter.readAndReset(at: 13, idleHz: 60)
    precondition(changed.commits == 2 && changed.late1 == 2 && changed.late2plus == 2)
    precondition(changed.maxBudgetRatio == 3 && changed.refreshHz == 120)
  }
}
