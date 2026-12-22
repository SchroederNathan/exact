import XCTest

final class Observe: XCTestCase {
  @MainActor func testFullscreenKeys() {
    let app = XCUIApplication(bundleIdentifier: "org.exact.shortcuts")
    app.launch()
    let count = app.staticTexts.matching(NSPredicate(format: "label BEGINSWITH 'Count '"))
      .firstMatch
    app.buttons["Study"].tap()
    app.typeKey(XCUIKeyboardKey.rightArrow, modifierFlags: [])
    XCTAssertEqual(count.label, "Count 1 Home 0")
    app.typeKey(XCUIKeyboardKey.rightArrow, modifierFlags: [])
    XCTAssertEqual(count.label, "Count 2 Home 0")
    app.buttons["Help"].tap()
    app.typeKey(XCUIKeyboardKey.rightArrow, modifierFlags: [])
    app.alerts.buttons["Done"].tap()
    XCTAssertEqual(count.label, "Count 2 Home 0")
    app.buttons["Edit"].tap()
    let answer = app.textFields["Answer"]
    answer.tap()
    answer.typeKey(XCUIKeyboardKey.rightArrow, modifierFlags: [])
    XCTAssertEqual(count.label, "Count 2 Home 0")
    app.buttons["Close"].tap()
    app.typeKey(XCUIKeyboardKey.rightArrow, modifierFlags: [])
    app.buttons["Study"].tap()
    XCTAssertEqual(count.label, "Count 2 Home 1")
    app.buttons["Close"].tap()
  }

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
