import ExactAppModules
import ExactModules
import Foundation
import WidgetKit

final class ShelfModule: ExactModule {
  /// Saves the last book for the widgets, and draws the one that shows it again.
  func open(context: CallContext, args: LocalShelf_OpenArgs) async throws -> Bool {
    guard
      let folder = FileManager.default.containerURL(
        forSecurityApplicationGroupIdentifier: "group.org.example.shelf")
    else { return false }
    let book = ["id": args.id, "title": args.title]
    let data = try JSONEncoder().encode(book)
    try data.write(to: folder.appendingPathComponent("last.json"), options: .atomic)
    WidgetCenter.shared.reloadTimelines(ofKind: "last-book")
    return true
  }
}
