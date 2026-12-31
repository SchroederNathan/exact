import XCTest

final class Observe: XCTestCase {
  @MainActor func testBoundVisibility() throws {
    continueAfterFailure = false
    let app = XCUIApplication(bundleIdentifier: "BUNDLE_ID")
    app.launch()
    defer { app.terminate() }
    let tip = app.staticTexts["Tooltip"]
    XCTAssertTrue(tip.waitForExistence(timeout: 5), app.debugDescription)
    let front = app.buttons["Settings"]
    let stays = app.buttons["Stays"]
    let count = app.staticTexts["Count 0"]
    XCTAssertTrue(front.waitForExistence(timeout: 10), app.debugDescription)
    let frame = front.frame
    let neighbour = count.frame
    func panelIsRed() throws -> Bool {
      let image = XCUIScreen.main.screenshot().image
      let scale = image.scale
      let pixel = CGRect(x: (frame.minX + 8) * scale, y: frame.midY * scale, width: 1, height: 1)
      let dot = try XCTUnwrap(image.cgImage?.cropping(to: pixel))
      let context = try XCTUnwrap(
        CGContext(
          data: nil, width: 1, height: 1, bitsPerComponent: 8, bytesPerRow: 4,
          space: CGColorSpaceCreateDeviceRGB(),
          bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue))
      context.draw(dot, in: CGRect(x: 0, y: 0, width: 1, height: 1))
      return withExtendedLifetime(context) {
        let rgb = context.data!.assumingMemoryBound(to: UInt8.self)
        return rgb[0] > 200 && rgb[1] < 80 && rgb[2] < 80
      }
    }
    XCTAssertTrue(try panelIsRed())
    let point = app.coordinate(withNormalizedOffset: .zero)
      .withOffset(CGVector(dx: frame.midX, dy: frame.midY))
    point.tap()
    XCTAssertTrue(front.waitForNonExistence(timeout: 5), app.debugDescription)
    XCTAssertEqual(count.frame, neighbour)
    XCTAssertFalse(try panelIsRed())
    XCTAssertTrue(stays.isHittable)
    point.tap()
    XCTAssertTrue(app.staticTexts["Count 1"].waitForExistence(timeout: 5), app.debugDescription)
    XCTAssertFalse(front.exists)
    stays.tap()
    XCTAssertTrue(front.waitForExistence(timeout: 5))
    XCTAssertEqual(front.frame, frame)
    XCTAssertTrue(try panelIsRed())
    XCTAssertTrue(tip.waitForNonExistence(timeout: 10))
    print("BoundVisibility Settings \(frame), neighbour \(neighbour)")
  }
}
