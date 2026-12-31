// Swift gap program for `refresh` (LLP 1279 step 5c).
import ExactApp

final class RefreshApp {
  func readCounter() -> String { "unsupported" }
  func bumpOne() -> String { "unsupported" }
  func bumpAll() -> String { "unsupported" }
}

let exactApp = exactExport(RefreshApp.self, "readCounter", "bumpOne", "bumpAll")
