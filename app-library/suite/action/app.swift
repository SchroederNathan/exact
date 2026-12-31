import ExactApp

final class ActionApp {
  func saveItem(_ item: String) throws -> String {
    if item == "bad" {
      throw ExactError.code("E_REFUSED", "bad item")
    }
    return "saved:\(item)"
  }
}

let exactApp = exactExport(ActionApp.self, "saveItem")
