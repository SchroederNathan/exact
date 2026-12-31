// Swift gap program for `secrets` (LLP 1279 step 5).
import ExactApp

final class SecretsApp {
  func secretOp(_ op: String) -> String { "unsupported" }
}

let exactApp = exactExport(SecretsApp.self, "secretOp")
