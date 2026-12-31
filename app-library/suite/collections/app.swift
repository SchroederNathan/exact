import ExactApp
import ExactTypes
import Foundation

final class CollectionsApp {
  func normalize(_ draft: String) throws -> String {
    let clean = draft.trimmingCharacters(in: .whitespacesAndNewlines)
    if clean == "bad" {
      throw ExactError.code("E_REFUSED", "bad note")
    }
    return "note:\(clean)"
  }

  func summarize(_ chosen: String) -> String {
    chosen.isEmpty ? "none" : "picked:\(chosen)"
  }

  func tagNote(_ note: Note) -> Note {
    Note(id: note.id, title: "\(note.title)-ok")
  }
}

let exactApp = exactExport(CollectionsApp.self, "normalize", "summarize", "tagNote")
