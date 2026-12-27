import XCTest

final class Observe: XCTestCase {
  private let app = XCUIApplication(bundleIdentifier: "BUNDLE_ID")
  private let home = XCUIApplication(bundleIdentifier: "com.apple.springboard")

  override func setUp() { continueAfterFailure = false }

  /// A press while the app still opens is lost, so press until the page answers.
  @MainActor private func press(_ button: String, line: UInt = #line) {
    let sent = app.staticTexts["Sent \(button)"]
    for _ in 0..<5 where !sent.exists {
      app.buttons[button].tap()
      _ = sent.waitForExistence(timeout: 5)
    }
    XCTAssertTrue(sent.exists, app.debugDescription, line: line)
  }

  @MainActor private func answer(_ button: String, line: UInt = #line) {
    let label = NSPredicate(format: "label BEGINSWITH %@", button)
    let choice = home.alerts.buttons.matching(label).firstMatch
    XCTAssertTrue(choice.waitForExistence(timeout: 30), home.debugDescription, line: line)
    choice.tap()
  }

  /// Reads the icon on the Home Screen and returns to the app. Its value is "3 new items", or
  /// empty without a number.
  @MainActor private func icon(_ number: String, line: UInt = #line) {
    XCUIDevice.shared.press(.home)
    XCUIDevice.shared.press(.home)
    let icon = home.icons["Badge"]
    XCTAssertTrue(icon.waitForExistence(timeout: 20), home.debugDescription, line: line)
    for _ in 0..<5 where !icon.isHittable { home.swipeLeft() }
    let shown = NSPredicate { _, _ in
      let value = icon.value as? String ?? ""
      return number.isEmpty ? value.isEmpty : value.hasPrefix(number + " ")
    }
    let wait = XCTNSPredicateExpectation(predicate: shown, object: nil)
    let found = XCTWaiter.wait(for: [wait], timeout: 20)
    XCTAssertEqual(found, .completed, icon.debugDescription, line: line)
    app.activate()
  }

  @MainActor private func shows(_ text: String, line: UInt = #line) {
    let label = NSPredicate(format: "label BEGINSWITH %@", text)
    let found = app.staticTexts.matching(label).firstMatch.waitForExistence(timeout: 30)
    XCTAssertTrue(found, app.debugDescription, line: line)
  }

  @MainActor private func remindsOverTheApp(line: UInt = #line) {
    let banner = home.descendants(matching: .any)["NotificationShortLookView"]
    XCTAssertTrue(banner.waitForExistence(timeout: 20), home.debugDescription, line: line)
  }

  @MainActor func granted() {
    app.launch()
    press("Both")
    answer("Allow")
    icon("5")
    press("Twelve")
    shows("Shown 12")
    icon("12")
    press("Three")
    app.terminate()
    icon("3")
    press("Clear")
    icon("")
  }

  /// A reminder asked first, so the system answers for the number without a second question.
  @MainActor func afterReminder() {
    app.launch()
    press("Remind")
    answer("Allow")
    remindsOverTheApp()
    press("Three")
    icon("3")
    XCTAssertFalse(home.alerts.firstMatch.exists)
  }

  @MainActor func beforeReminder() {
    app.launch()
    press("Three")
    answer("Allow")
    icon("3")
    press("Remind")
    remindsOverTheApp()
    XCTAssertFalse(home.alerts.firstMatch.exists)
  }

  @MainActor func refused() {
    app.launch()
    press("Clear")
    XCTAssertFalse(home.alerts.firstMatch.waitForExistence(timeout: 3))
    press("Twelve")
    answer("Don")
    shows("PermissionDenied")
    press("Three")
    icon("")
    press("Push")
    shows("Phone PermissionDenied")
  }
}
