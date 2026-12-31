import ExactApp
import ExactTypes

private let oneMiB = 1024 * 1024

final class LargeTableApp {
  func makeLarge(_ count: Double) throws -> Table<Chunk> {
    let n = Int(count)
    var builder = TableBuilder<Chunk>(capacity: n)
    for i in 0..<n {
      let ch = Character(UnicodeScalar(UInt8(0x41) + UInt8(i % 26)))
      let body = String(repeating: ch, count: oneMiB)
      try builder.push(Chunk(id: Double(i), body: body))
    }
    return builder.finish()
  }

  func measureLarge(_ chunks: Table<Chunk>) -> String {
    var idSum: Int64 = 0
    var totalBytes = 0
    for i in 0..<chunks.count {
      let row = chunks[i]
      idSum += Int64(row.id)
      let bytes = row.bodyUTF8
      totalBytes += bytes.count
      let want = UInt8(0x41) + UInt8(i % 26)
      if bytes.first != want || bytes.last != want {
        return "bad"
      }
    }
    return "\(idSum):\(totalBytes):ok"
  }
}

let exactApp = exactExport(LargeTableApp.self, "makeLarge", "measureLarge")
