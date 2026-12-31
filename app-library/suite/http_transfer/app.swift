// Swift gap program for `http_transfer` (LLP 1279 step 5b).
import ExactApp

final class App {
  func transferOp(_ op: String) -> String { "unsupported" }
}

let exactApp = exactExport(App.self, "transferOp")
