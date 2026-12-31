import XCTest

final class Observe: XCTestCase {
  @MainActor private func focusNote(in app: XCUIApplication) -> XCUIElement {
    let editor = app.textViews["Note"]
    XCTAssertTrue(editor.waitForExistence(timeout: 10), app.debugDescription)
    // On relaunch the simulator can drop the first chord.
    app.typeKey("j", modifierFlags: .command)
    // Tap the first word. On iPhone, editor.tap() can leave the note unfocused.
    editor.coordinate(withNormalizedOffset: CGVector(dx: 0.05, dy: 0.08)).tap()
    return editor
  }

  @MainActor func testFind() {
    continueAfterFailure = false
    let app = XCUIApplication(bundleIdentifier: "BUNDLE_ID")
    app.launch()
    defer { app.terminate() }
    let editor = focusNote(in: app)
    let note = "needle\n" + String(repeating: "row\n", count: 40) + "needle"
    func expect(_ value: String, searches: Int = 0, line: UInt = #line) {
      let count = app.staticTexts["Searches \(searches), length \(value.count)"]
      XCTAssertTrue(
        count.exists || count.waitForExistence(timeout: 5), app.debugDescription, line: line)
      XCTAssertEqual(editor.value as? String, value, line: line)
    }
    app.typeKey(.upArrow, modifierFlags: .command)
    app.typeKey("7", modifierFlags: [])
    let edited = "7" + note
    expect(edited)
    app.typeKey(.upArrow, modifierFlags: .command)
    app.textViews["Other"].tap()
    app.buttons["Find note"].tap()
    let query = app.searchFields.firstMatch
    XCTAssertTrue(query.waitForExistence(timeout: 5), app.debugDescription)
    app.typeText("needle")
    func match(_ position: Int, line: UInt = #line) {
      let label = app.staticTexts["\(position) of 2"]
      XCTAssertTrue(
        label.exists || label.waitForExistence(timeout: 5), app.debugDescription, line: line)
    }
    match(1)
    app.typeKey("g", modifierFlags: .command)
    match(2)
    app.typeKey("g", modifierFlags: [.command, .shift])
    match(1)
    app.typeKey("g", modifierFlags: .command)
    match(2)
    expect(edited)
    let scroll = editor.otherElements.matching(
      NSPredicate(format: "label BEGINSWITH 'Vertical scroll bar'")
    ).firstMatch
    XCTAssertEqual(scroll.value as? String, "100%")
    app.buttons["find.doneButton"].tap()
    XCTAssertTrue(query.waitForNonExistence(timeout: 5))
    app.typeText("q")
    expect(edited.dropLast(6) + "q")
    app.typeKey("z", modifierFlags: .command)
    expect(edited)
    app.typeKey("z", modifierFlags: .command)
    expect(note)
    app.typeKey("f", modifierFlags: .command)
    XCTAssertTrue(query.waitForExistence(timeout: 5))
    XCTAssertEqual(query.value as? String, "needle")
    app.buttons["find.doneButton"].tap()
    XCTAssertTrue(query.waitForNonExistence(timeout: 5))
    app.textFields["Collection"].tap()
    app.typeKey("f", modifierFlags: .command)
    expect(note, searches: 1)
  }

  // typeKey(.escape) does not deliver a hardware press to the Find navigator.
  @MainActor private func escape() throws {
    let device = XCUIDevice.shared
    let cls: AnyClass = try XCTUnwrap(NSClassFromString("XCDeviceEvent"))
    let create = NSSelectorFromString("deviceEventWithPage:usage:duration:")
    let send = NSSelectorFromString("performDeviceEvent:error:")
    typealias Make = @convention(c) (AnyClass, Selector, UInt32, UInt32, Double) -> AnyObject
    typealias Send =
      @convention(c) (XCUIDevice, Selector, AnyObject, UnsafeMutablePointer<NSError?>) -> Bool
    let make = try XCTUnwrap(class_getClassMethod(cls, create))
    let perform = try XCTUnwrap(class_getInstanceMethod(XCUIDevice.self, send))
    let event = unsafeBitCast(method_getImplementation(make), to: Make.self)(
      cls, create, 7, UInt32(UIKeyboardHIDUsage.keyboardEscape.rawValue), 0.09)
    var error: NSError?
    let sent = unsafeBitCast(method_getImplementation(perform), to: Send.self)(
      device, send, event, &error)
    XCTAssertTrue(sent, error?.localizedDescription ?? "Could not send Escape")
  }

  @MainActor func testFindComposition() throws {
    continueAfterFailure = false
    let app = XCUIApplication(bundleIdentifier: "BUNDLE_ID")
    app.launchArguments = ["--find-suite"]
    app.launch()
    defer { app.terminate() }
    let editor = focusNote(in: app)
    app.typeKey("f", modifierFlags: .command)
    let query = app.searchFields.firstMatch
    XCTAssertTrue(query.waitForExistence(timeout: 5), app.debugDescription)
    XCTAssertEqual(query.value as? String, "needleかな")
    try escape()
    XCTAssertTrue(query.exists)
    XCTAssertEqual(query.value as? String, "needle")
    try escape()
    XCTAssertTrue(query.waitForNonExistence(timeout: 5))
    app.typeText("q")
    XCTAssertTrue((editor.value as? String)?.contains("q") == true)
  }

  @MainActor func testFindOnRoute() {
    continueAfterFailure = false
    let app = XCUIApplication(bundleIdentifier: "BUNDLE_ID")
    app.launchArguments = ["--find-suite"]
    app.launch()
    defer { app.terminate() }
    XCTAssertTrue(app.buttons["List"].waitForExistence(timeout: 10))
    app.typeKey("j", modifierFlags: .command)
    app.buttons["List"].tap()
    XCTAssertTrue(app.staticTexts["Filtered 0"].waitForExistence(timeout: 5))
    let filter = app.textFields["Filter field"]
    filter.tap()
    XCTAssertEqual(filter.value as? String, "かな")
    XCTAssertTrue(app.textFields["Find enabled"].exists)
    app.typeKey("f", modifierFlags: .command)
    XCTAssertTrue(app.staticTexts["Filtered 1"].waitForExistence(timeout: 5))
    app.typeText("q")
    XCTAssertEqual(filter.value as? String, "かなq")
    XCTAssertTrue(app.textFields["Find disabled"].exists, app.debugDescription)
    app.buttons["Back"].tap()
  }
}
