import ExactApp

final class ResourceApp {
  func greet(_ key: String) throws -> String {
    if key == "bad" {
      throw ExactError.code("E_REFUSED", "bad key")
    }
    return "hello:\(key)"
  }
}

let exactApp = exactExport(ResourceApp.self, "greet")
