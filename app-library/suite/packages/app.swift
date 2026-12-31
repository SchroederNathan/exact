// Swift gap program for `packages` (LLP 1279 step 5c).
import ExactApp

final class PackagesApp {
  func probePackages() -> String { "unsupported" }
  func probeRefusal() -> String { "unsupported" }
}

let exactApp = exactExport(PackagesApp.self, "probePackages", "probeRefusal")
