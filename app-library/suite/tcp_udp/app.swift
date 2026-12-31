// Swift gap program for `tcp_udp` (LLP 1279 step 5b).
import ExactApp

final class App {
  func netOp(_ op: String) -> String { "unsupported" }
}

let exactApp = exactExport(App.self, "netOp")
