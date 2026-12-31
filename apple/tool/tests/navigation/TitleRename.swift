import XCTest

final class Observe: XCTestCase {
  func testTitleRename() {
    continueAfterFailure = false
    let app = XCUIApplication(bundleIdentifier: "PRODUCT_IDENTIFIER")
    app.launch()
    defer { app.terminate() }

    func tap(_ name: String) {
      let element = app.descendants(matching: .any).matching(
        NSPredicate(format: "label == %@", name)
      ).firstMatch
      XCTAssertTrue(element.waitForExistence(timeout: 10), name)
      element.tap()
    }
    func menu(_ title: String, editable: Bool) {
      let bar = app.navigationBars[title]
      XCTAssertTrue(bar.waitForExistence(timeout: 10))
      XCTAssertFalse(bar.buttons["Export"].exists)
      bar.buttons.matching(NSPredicate(format: "label BEGINSWITH %@", title)).firstMatch.tap()
      XCTAssertTrue(app.buttons["Export"].waitForExistence(timeout: 10))
      XCTAssertEqual(app.buttons["Rename"].exists, editable)
    }
    menu("Decks", editable: false)
    tap("Export")
    XCTAssertTrue(app.staticTexts["All decks"].waitForExistence(timeout: 10))
    tap("First deck")
    let editor = app.navigationBars["Alpine"]
    XCTAssertTrue(editor.waitForExistence(timeout: 10))
    if !editor.buttons["Details"].exists { editor.buttons["More"].tap() }
    tap("Details")
    XCTAssertTrue(app.staticTexts["Details"].waitForExistence(timeout: 10))
    menu("Alpine", editable: true)
    tap("Duplicate")
    XCTAssertTrue(app.staticTexts["Copy a"].waitForExistence(timeout: 10))
    menu("Alpine", editable: true)
    tap("Rename")
    let field = app.textFields.firstMatch
    XCTAssertTrue(field.waitForExistence(timeout: 10))
    field.typeText("Summit\n")
    XCTAssertTrue(app.staticTexts["Writes 1"].waitForExistence(timeout: 10))
    menu("Alpine", editable: false)
    tap("Export")
    XCTAssertTrue(app.staticTexts["Export a"].waitForExistence(timeout: 10))
    tap("Other deck")
    tap("Finish save")
    let coastal = app.navigationBars["Coastal"]
    XCTAssertTrue(coastal.waitForExistence(timeout: 10))
    coastal.buttons.firstMatch.tap()
    XCTAssertTrue(app.navigationBars["Summit"].waitForExistence(timeout: 10))
    XCTAssertTrue(app.staticTexts["Writes 1"].exists)
  }
}
