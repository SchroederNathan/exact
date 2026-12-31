import Foundation

/// Opens the compiled entry beside this program and waits for the text that names its last call.
@main struct FollowUps {
  static func main() async {
    do { print(try await shown()) } catch { print("refused: \(error)") }
  }

  /// The texts of the last frame after `event`. The session sends no frame before it hears of the last one.
  private static func show(_ event: WatchEvent, on driver: WatchDriver) async throws -> [String] {
    var titles = [String]()
    var frame = try await driver.send(event)
    while let shown = frame {
      titles = shown.items.map(\.title)
      frame = try await driver.send(.shown(shown.ack))
    }
    return titles
  }

  private static func shown() async throws -> String {
    let driver = WatchDriver(
      plan: Bundle.main.bundleURL.appendingPathComponent("watch.plan"), measure: measureText)
    #if WATCH_APP_CODE
      let (wakes, wake) = AsyncStream<Void>.makeStream()
      await driver.onWake { wake.yield() }
      // Only a call that never starts reaches this deadline.
      let deadline = Task {
        try await Task.sleep(for: .seconds(30))
        wake.finish()
      }
      defer { deadline.cancel() }
    #endif
    var titles = try await show(.size(WatchSize(width: 200, height: 240, font: 16)), on: driver)
    #if WATCH_APP_CODE
      for await _ in wakes {
        if titles == ["last 3"] { break }
        let next = try await show(.library, on: driver)
        if !next.isEmpty { titles = next }
        if titles == ["last 3"] { break }
      }
    #endif
    return titles.joined(separator: ",")
  }
}
