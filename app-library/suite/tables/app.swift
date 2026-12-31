import ExactApp
import ExactTypes

final class TablesApp {
  func makeItems(_ count: Double, _ tag: String) throws -> Table<Item> {
    let n = Int(count)
    var builder = TableBuilder<Item>(capacity: n)
    for i in 0..<n {
      try builder.push(Item(id: Double(i), active: i % 2 == 0, label: "\(tag)-\(i)"))
    }
    var editor = builder.finish().edit()
    if n > 0 {
      try editor.set(0, Item(id: 0.0, active: true, label: "\(tag)-0"))
    }
    return editor.finish()
  }

  func echoItems(_ items: Table<Item>) -> Table<Item> {
    items
  }

  func sumItems(_ items: Table<Item>) -> String {
    if items.isEmpty { return "empty" }
    var sum = 0.0
    for row in items {
      sum += row.id
    }
    let first = items[0].label
    let last = items[items.count - 1].label
    return "\(items.count):\(Int64(sum)):\(first):\(last)"
  }
}

let exactApp = exactExport(TablesApp.self, "makeItems", "echoItems", "sumItems")
