extension Observe {
  func testListModifiers() {
    let app = XCUIApplication(bundleIdentifier: "PRODUCT_IDENTIFIER")
    app.launch()
    defer { app.terminate() }
    let row = app.buttons["B"]
    XCTAssertTrue(row.waitForExistence(timeout: 10))
    for modifier in [XCUIElement.KeyModifierFlags.command, .shift] {
      XCUIElement.perform(withKeyModifiers: modifier) { row.click() }
      let keys = modifier == .shift ? "A,B" : "B"
      XCTAssertTrue(app.staticTexts["Selected [\(keys)]"].waitForExistence(timeout: 4))
      XCTAssertTrue(app.staticTexts["Opened [-]"].exists)
      app.buttons["Done"].tap()
      XCTAssertTrue(app.staticTexts["Selected [off]"].waitForExistence(timeout: 4))
    }
    let link = app.buttons["Draft"]
    XCUIElement.perform(withKeyModifiers: .command) { link.click() }
    XCTAssertTrue(link.isSelected)
    XCTAssertFalse(app.staticTexts["Link detail"].exists)
    XCTAssertTrue(app.staticTexts["Opened [-]"].exists)
    row.tap()
    XCTAssertTrue(app.staticTexts["Opened [B]"].waitForExistence(timeout: 4))
  }
}
