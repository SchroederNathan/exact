import XCTest

final class Observe: XCTestCase {
  @MainActor func testFocusedShortcuts() {
    let app = XCUIApplication(bundleIdentifier: "org.exact.shortcuts")
    app.launch()
    XCTAssertTrue(app.navigationBars.buttons["Share"].exists)
    app.textFields["Editor"].tap()
    let status = app.staticTexts.matching(NSPredicate(format: "label BEGINSWITH 'Share '"))
      .firstMatch
    func press(_ expected: String, _ message: String) {
      app.typeKey("s", modifierFlags: [.command, .shift])
      XCTAssertEqual(status.label, expected, message)
    }
    press("Share 1 Body 0 Field 1", "missing header key command")
    app.buttons["Use body"].tap()
    press("Share 0 Body 1 Field 2", "missing body key command")
    press("Share 0 Body 1 Field 3", "disabled command fired")
  }
}
