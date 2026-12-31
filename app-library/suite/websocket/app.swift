// Swift gap program for `websocket` (LLP 1279 step 5b).
import ExactApp

final class App {
  func wsOp(_ op: String) -> String { "unsupported" }
}

let exactApp = exactExport(App.self, "wsOp")
