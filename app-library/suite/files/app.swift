// Swift gap program for `files` (LLP 1279 step 5).
import ExactApp

final class FilesApp {
  func fileOp(_ op: String) -> String { "unsupported" }
}

let exactApp = exactExport(FilesApp.self, "fileOp")
