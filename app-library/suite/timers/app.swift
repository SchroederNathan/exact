// Swift gap program for `timers` (LLP 1279 step 5).
import ExactApp

final class TimersApp {
  func waitFor(_ ms: Double) -> String { "unsupported" }
  func raceTimeout() -> String { "unsupported" }
  func checkClock() -> String { "unsupported" }
}

let exactApp = exactExport(TimersApp.self, "waitFor", "raceTimeout", "checkClock")
