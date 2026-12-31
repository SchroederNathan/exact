extension Observe {
  func testRowGrip() throws {
    let app = XCUIApplication(bundleIdentifier: "PRODUCT_IDENTIFIER")
    app.launch()
    defer { app.terminate() }
    let moved = app.staticTexts["moved"]
    let grips = app.descendants(matching: .any)
    let reference = grips["grip-r6"]
    XCTAssertTrue(reference.waitForExistence(timeout: 10), app.debugDescription)
    func drag(_ row: String, after hold: Double) throws {
      let frame = grips["grip-" + row].frame
      let start = CGPoint(x: frame.midX, y: frame.midY)
      let end = CGPoint(x: start.x, y: start.y - 108)
      try touches([[(start, 0), (start, hold), (end, hold + 0.16), (end, hold + 0.35)]])
    }
    try drag("r4", after: 0.7)
    let drop = "1 moved r4 to 2"
    XCTAssertTrue(moved.wait(for: \.label, toEqual: drop, timeout: 5), moved.label)
    let top = reference.frame.minY
    try drag("r5", after: 0.01)
    let travel = top - reference.frame.minY
    print("UIKIT FIELD swipe scrolled \(travel) points, \(moved.label)")
    XCTAssertTrue(reference.isHittable)
    XCTAssertGreaterThan(travel, 54)
    XCTAssertEqual(moved.label, drop)
  }
}
