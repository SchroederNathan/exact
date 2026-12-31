import XCTest

final class Observe: XCTestCase {
  func testWheelSheet() throws {
    continueAfterFailure = false
    let app = XCUIApplication(bundleIdentifier: "BUNDLE")
    app.launch()
    defer { app.terminate() }
    app.buttons["Choose"].tap()
    let wheel = app.pickerWheels.firstMatch
    XCTAssertTrue(app.staticTexts["Chosen: 5"].waitForExistence(timeout: 5), app.debugDescription)

    func turn(from offset: CGFloat, by distance: CGFloat) throws {
      let before = try XCTUnwrap(Int(wheel.value as? String ?? ""))
      let center = wheel.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.5))
      let start = center.withOffset(CGVector(dx: 0, dy: offset))
      start.press(
        forDuration: 0.1, thenDragTo: start.withOffset(CGVector(dx: 0, dy: distance)),
        withVelocity: .slow, thenHoldForDuration: 0.2)
      let after = try XCTUnwrap(Int(wheel.value as? String ?? ""))
      XCTAssertNotEqual(after, before, app.debugDescription)
      XCTAssertTrue(app.staticTexts["Chosen: \(after)"].waitForExistence(timeout: 5))
    }

    try turn(from: 0, by: -80)
    try turn(from: -34, by: 80)
    try turn(from: 34, by: -80)
  }
}
