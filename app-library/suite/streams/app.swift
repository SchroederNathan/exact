// Swift gap program for `streams` (LLP 1279 step 5c).
import ExactApp
import ExactTypes

final class StreamsApp {
  func prices() -> Price { Price(amount: 0.0, currency: "NONE") }
  func countTo(_ id: String) -> Double { 0.0 }
  func silent() -> Double { 0.0 }
  func ticks() -> Double { 0.0 }
  func tableStream() -> Table<Row> {
    var rows = TableBuilder<Row>(capacity: 0)
    return rows.finish()
  }
  func bytesStream() -> String { "unsupported" }
}

let exactApp = exactExport(StreamsApp.self, "prices", "ticks", "tableStream", "bytesStream", "countTo", "silent")
