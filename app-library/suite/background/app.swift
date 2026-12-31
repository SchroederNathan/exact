// Swift gap program for `background` (LLP 1279 step 5).
import ExactApp

final class BackgroundApp {
  func scheduleWork() -> String { "unsupported" }
  func readWork() -> String { "unsupported" }
  func cancelWork() -> String { "unsupported" }
  func bgTick() -> String { "unsupported" }
}

let exactApp = exactExport(BackgroundApp.self, "scheduleWork", "readWork", "cancelWork", "bgTick")
