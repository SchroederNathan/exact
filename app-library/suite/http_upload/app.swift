// Swift gap program for `http_upload` (LLP 1279 step 5b).
import ExactApp

final class App {
  func uploadOp(_ op: String) -> String { "unsupported" }
}

let exactApp = exactExport(App.self, "uploadOp")
