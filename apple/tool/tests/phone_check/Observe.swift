import XCTest

final class Observe: XCTestCase {
  let app = XCUIApplication(bundleIdentifier: "dev.exact.appcode")
  let springboard = XCUIApplication(bundleIdentifier: "com.apple.springboard")
  let syncDir = URL(fileURLWithPath: "SYNC_DIR_PATH")

  private func writeFlag(_ name: String, _ text: String = "1") {
    try? text.write(to: syncDir.appendingPathComponent(name), atomically: true, encoding: .utf8)
  }

  private func waitForFile(_ name: String, timeout: TimeInterval) -> Bool {
    let url = syncDir.appendingPathComponent(name)
    let end = Date().addingTimeInterval(timeout)
    while Date() < end {
      if FileManager.default.fileExists(atPath: url.path) { return true }
      Thread.sleep(forTimeInterval: 0.1)
    }
    return false
  }

  private func waitStatus(_ expected: String, timeout: TimeInterval = 20) -> String {
    let status = app.staticTexts["status"]
    let detail = app.staticTexts["detail"]
    let problem = app.staticTexts["problem"]
    let end = Date().addingTimeInterval(timeout)
    while Date() < end {
      if status.exists && status.label == expected {
        return detail.exists ? detail.label : ""
      }
      if problem.exists && !problem.label.isEmpty {
        XCTFail("Probe failed with problem=\(problem.label) (status=\(status.label))")
      }
      Thread.sleep(forTimeInterval: 0.1)
    }
    let curStatus = status.exists ? status.label : "<missing>"
    let curDetail = detail.exists ? detail.label : "<missing>"
    let curProblem = problem.exists ? problem.label : ""
    XCTFail(
      "Timed out waiting for status '\(expected)'; got status='\(curStatus)' detail='\(curDetail)' problem='\(curProblem)'\n\(app.debugDescription)"
    )
    return ""
  }

  private func tapButton(_ id: String) {
    let btn = app.buttons[id]
    if !btn.exists || !btn.isHittable {
      app.swipeUp()
    }
    XCTAssertTrue(
      btn.waitForExistence(timeout: 10), "Missing button \(id)\n\(app.debugDescription)")
    btn.tap()
  }

  func testPhoneCheck() {
    continueAfterFailure = false
    var log: [String] = []
    app.launch()
    XCTAssertTrue(app.buttons["timers"].waitForExistence(timeout: 20), app.debugDescription)

    // 1. Timers & Random
    tapButton("timers")
    log.append("timers: TIMERS OK | \(waitStatus("TIMERS OK"))")
    writeFlag("results.txt", log.joined(separator: "\n") + "\n")

    // 2. App Life & Finish Task (+ real background/foreground cycle)
    tapButton("life")
    let life1 = waitStatus("LIFE OK")
    XCTAssertTrue(
      life1.contains("begin_background_task OK"), "Expected begin_background_task OK: \(life1)")
    XCUIDevice.shared.press(.home)
    XCTAssertTrue(springboard.wait(for: .runningForeground, timeout: 10))
    Thread.sleep(forTimeInterval: 0.5)
    app.activate()
    XCTAssertTrue(app.wait(for: .runningForeground, timeout: 10))
    tapButton("life")
    let life2 = waitStatus("LIFE OK")
    XCTAssertTrue(life2.contains("Background"), "Expected Background life event: \(life2)")
    XCTAssertTrue(life2.contains("Foreground"), "Expected Foreground life event: \(life2)")
    log.append("life: LIFE OK | \(life2)")
    writeFlag("results.txt", log.joined(separator: "\n") + "\n")

    // 3. Keychain 80 KiB secret
    tapButton("secret")
    let secretDetail = waitStatus("SECRET OK")
    XCTAssertTrue(secretDetail.contains("bytes=81920"), "Expected 80 KiB secret: \(secretDetail)")
    log.append("secret: SECRET OK | \(secretDetail)")
    writeFlag("results.txt", log.joined(separator: "\n") + "\n")

    // 4. Face ID unlock prompt (permission alert if first run + simulated match)
    writeFlag("want-face")
    tapButton("face")
    let allow = springboard.alerts.buttons["Allow"]
    if allow.waitForExistence(timeout: 3) {
      allow.tap()
    } else {
      let okBtn = springboard.alerts.buttons["OK"]
      if okBtn.waitForExistence(timeout: 1) {
        okBtn.tap()
      }
    }
    let faceDetail = waitStatus("FACE UNLOCK OK", timeout: 25)
    writeFlag("face-done")
    XCTAssertTrue(faceDetail.contains("verified-by-owner"), "Unexpected face detail: \(faceDetail)")
    log.append("face: FACE UNLOCK OK | \(faceDetail)")
    writeFlag("results.txt", log.joined(separator: "\n") + "\n")

    // 5. Secure Enclave / software fallback keys
    tapButton("enclave")
    let enclaveDetail = waitStatus("HARDWARE KEYS OK")
    XCTAssertTrue(
      enclaveDetail.contains("ecdh_match=true"), "Expected ECDH match: \(enclaveDetail)")
    log.append("enclave: HARDWARE KEYS OK | \(enclaveDetail)")
    writeFlag("results.txt", log.joined(separator: "\n") + "\n")

    // 6. Files, Assets, Blocking & Watch
    tapButton("files")
    let filesDetail = waitStatus("FILES OK")
    XCTAssertTrue(
      filesDetail.contains("asset=exact-phone-check-asset-v1"), "Unexpected asset: \(filesDetail)")
    XCTAssertTrue(
      filesDetail.contains("watch_event=true"), "Expected watch_event=true: \(filesDetail)")
    log.append("files: FILES OK | \(filesDetail)")
    writeFlag("results.txt", log.joined(separator: "\n") + "\n")

    // 8. Document Picker through real UIDocumentPickerViewController sheet
    tapButton("picker")
    let statusText = app.staticTexts["status"]
    let pickCell = app.cells["hello-pick, txt"].firstMatch
    let pickExact = app.staticTexts["hello-pick.txt"].firstMatch
    let pickShort = app.staticTexts["hello-pick"].firstMatch
    let appFolder = app.cells["Phone Check, Container"].firstMatch
    let appFolderAlt = app.cells["Phone Check, Folder"].firstMatch
    let openBtn = app.buttons["Open"].firstMatch
    let docDeadline = Date().addingTimeInterval(35)
    while Date() < docDeadline {
      if statusText.exists && statusText.label == "PICKER OK" {
        break
      }
      if openBtn.exists && openBtn.isHittable {
        openBtn.tap()
        Thread.sleep(forTimeInterval: 0.4)
      } else if pickCell.exists && pickCell.isHittable {
        pickCell.tap()
        Thread.sleep(forTimeInterval: 0.6)
      } else if pickExact.exists && pickExact.isHittable {
        pickExact.tap()
        Thread.sleep(forTimeInterval: 0.6)
      } else if pickShort.exists && pickShort.isHittable {
        pickShort.tap()
        Thread.sleep(forTimeInterval: 0.6)
      } else if appFolder.exists && appFolder.isHittable {
        appFolder.tap()
        Thread.sleep(forTimeInterval: 0.4)
      } else if appFolderAlt.exists && appFolderAlt.isHittable {
        appFolderAlt.tap()
        Thread.sleep(forTimeInterval: 0.4)
      } else {
        let browse = app.tabBars.buttons["Browse"].firstMatch
        if browse.exists && !browse.isSelected {
          browse.tap()
        } else {
          let onPhone = app.cells.containing(.staticText, identifier: "On My iPhone").firstMatch
          if onPhone.exists && onPhone.isHittable {
            onPhone.tap()
          }
        }
        Thread.sleep(forTimeInterval: 0.3)
      }
    }
    let pickerDetail = waitStatus("PICKER OK", timeout: 15)
    XCTAssertTrue(
      pickerDetail.contains("picked-from-ios-simulator"),
      "Unexpected picker content: \(pickerDetail)")
    log.append("picker: PICKER OK | \(pickerDetail)")
    writeFlag("results.txt", log.joined(separator: "\n") + "\n")

    // 7. Background Tasks: register -> LLDB _simulateLaunchForTaskWithIdentifier -> verify BG WOKE OK.
    // Invoke LLDB while the app is unsuspended (runningboardd suspends backgrounded Simulator
    // processes at the Mach task level, which blocks LLDB expression evaluation).
    tapButton("background")
    let bgReg = waitStatus("BG REGISTERED OK")
    log.append("background-register: BG REGISTERED OK | \(bgReg)")
    writeFlag("results.txt", log.joined(separator: "\n") + "\n")
    writeFlag("want-bg")
    XCTAssertTrue(waitForFile("bg-done", timeout: 45), "LLDB background wake did not complete")
    tapButton("background")
    let bgWoke = waitStatus("BG WOKE OK", timeout: 20)
    XCTAssertTrue(bgWoke.contains("refresh@"), "Expected refresh timestamp in bg wake: \(bgWoke)")
    log.append("background-wake: BG WOKE OK | \(bgWoke)")

    writeFlag("results.txt", log.joined(separator: "\n") + "\n")
  }
}
