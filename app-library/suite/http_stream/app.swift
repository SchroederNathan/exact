// Swift gap program for `http_stream` (LLP 1279 step 5b).
import ExactApp

final class App {
  func streamOp(_ op: String) -> String { "unsupported" }
}

let exactApp = exactExport(App.self, "streamOp")
