import XCTest

final class Observe: XCTestCase {
  @MainActor func testArrangement() {
    continueAfterFailure = false
    let app = XCUIApplication(bundleIdentifier: "BUNDLE_ID")
    XCUIDevice.shared.press(.home)
    app.launch()
    let buttons = app.buttons
    XCTAssertLessThan(buttons["Share"].frame.minX, buttons["Annotate"].frame.minX)
    let system = XCUIApplication(bundleIdentifier: "com.apple.springboard")
    let status = system.statusBars
    if !status.buttons["View"].exists { status.staticTexts["Customizable"].tap() }
    status.buttons["View"].tap()
    let edit = system.collectionViews.buttons
      .matching(NSPredicate(format: "label BEGINSWITH 'Customize Toolbar'")).firstMatch
    XCTAssertTrue(edit.isEnabled)
    edit.tap()

    // UIKit exposes the authored IDs on the draggable items in the editor.
    func at(_ key: String, _ x: CGFloat = 0.5) -> XCUICoordinate {
      buttons[key].coordinate(withNormalizedOffset: CGVector(dx: x, dy: 0.5))
    }
    at("annotate").press(
      forDuration: 0.6, thenDragTo: at("share", 0.08), withVelocity: .slow, thenHoldForDuration: 0.7
    )
    let tray = app.staticTexts["Drag to remove items"]
    at("print").press(
      forDuration: 0.6,
      thenDragTo: tray.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.5)),
      withVelocity: .slow, thenHoldForDuration: 0.7)
    buttons["Done"].tap()

    func verify(editable: Bool) {
      XCTAssertLessThan(buttons["Annotate"].frame.minX, buttons["Share"].frame.minX)
      XCTAssertFalse(buttons["Print"].exists)
      XCTAssertEqual(buttons["Annotate"].isEnabled, editable)
    }
    verify(editable: true)
    buttons["Open B"].tap()
    verify(editable: false)
    buttons["Select line 2"].tap()
    buttons["Share"].tap()
    XCTAssertTrue(app.staticTexts["Share B line 2"].exists)
    app.terminate()
    app.launch()
    verify(editable: true)
    buttons["Annotate"].tap()
    XCTAssertTrue(app.staticTexts["Annotate A line 1"].exists)
  }
}
