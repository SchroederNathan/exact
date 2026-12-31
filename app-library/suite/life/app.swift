// Swift gap program for `life` (LLP 1279 step 5).
import ExactApp

final class LifeApp {
  func lifeStatus() -> String { "unsupported" }
  func probeBgTask() -> String { "unsupported" }
}

let exactApp = exactExport(LifeApp.self, "lifeStatus", "probeBgTask")
