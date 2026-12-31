import ExactApp
import ExactTypes

final class KeepTableApp {
  var held: Table<Item>? = nil

  func makeItems(_ count: Double, _ tag: String) throws -> Table<Item> {
    let n = Int(count)
    var builder = TableBuilder<Item>(capacity: n)
    for i in 0..<n {
      try builder.push(Item(id: Double(i), active: i % 2 == 0, label: "\(tag)-\(i)"))
    }
    return builder.finish()
  }

  func rememberItems(_ items: Table<Item>) -> String {
    let len = items.count
    held = items
    return "kept:\(len)"
  }

  func readKept(_ tick: Double) -> String {
    guard let table = held, !table.isEmpty else { return "empty" }
    var sum = 0.0
    for row in table {
      sum += row.id
    }
    let first = table[0].label
    let last = table[table.count - 1].label
    return "\(table.count):\(Int64(sum)):\(first):\(last)"
  }
}

let exactApp = exactExport(KeepTableApp.self, "makeItems", "rememberItems", "readKept")
