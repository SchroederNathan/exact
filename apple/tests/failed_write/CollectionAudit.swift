import UIKit

// Hold the retry until the loopback server sees the launch request.
@MainActor func prepareOrigin(_ startup: OriginStartup, _ host: SessionView) -> Bool {
  let dir = FileManager.default.urls(for: .documentDirectory, in: .userDomainMask)[0]
  let retry = dir.appendingPathComponent("retry")
  if CommandLine.arguments.contains("--refuse-first"),
    !FileManager.default.fileExists(atPath: retry.path)
  {
    let attached = host.transport != nil
    @MainActor func checkRetry() {
      if FileManager.default.fileExists(atPath: retry.path) {
        startup.begin()
      } else {
        DispatchQueue.main.asyncAfter(deadline: .now() + 0.05) { checkRetry() }
      }
    }
    DispatchQueue.main.async {
      let state = "attached=\(attached) disposed=\(host.session == nil)"
      try! state.write(to: dir.appendingPathComponent("refused"), atomically: true, encoding: .utf8)
      checkRetry()
    }
    return false
  }
  if startup.isFirstScene {
    try! String(DispatchTime.now().uptimeNanoseconds).write(
      to: dir.appendingPathComponent("opening"), atomically: true, encoding: .utf8)
  }
  return true
}

@MainActor func observeLocalScenes(_ startup: OriginStartup, _ event: String) {
  if event == "connected", CommandLine.arguments.contains("--repeat-start"),
    OriginScenes.current() == nil
  {
    OriginScenes.shared().startAttempt()
  }
  guard event == "mounted", let view = startup.mounted else { return }
  let primary = view.transport?.persistKept == true
  let dir = FileManager.default.urls(for: .documentDirectory, in: .userDomainMask)[0]
  let output = dir.appendingPathComponent(
    "\(ProcessInfo.processInfo.processIdentifier)-\(view.identity)")
  let press = dir.appendingPathComponent("press")
  var previous = ""
  var picture: String?
  @MainActor func sample() {
    guard view.session != nil else { return }
    var texts = view.views.values.compactMap { ($0 as? UILabel)?.text }
    if primary { texts.append("primary") }
    if UIDevice.current.userInterfaceIdiom == .pad { texts.append("iPad") }
    for case let image as SceneImageView in view.views.values {
      if let pixels = image.displayedImage?.cgImage {
        picture = image.symbolSource
        texts.append("pixels \(pixels.width)")
        let frame = image.convert(image.bounds, to: view)
        for case let label as UILabel in view.views.values
        where label.text == "One" || label.text == "Failed: error" {
          let below = label.convert(label.bounds, to: view)
          texts.append(
            "image \(frame.width)x\(frame.height) text \(below.minY - frame.minY)+\(below.height)")
        }
      }
    }
    if let picture, view.imageLoader.pictures.expired(picture) { texts.append("released") }
    let text = texts.sorted().joined(separator: " ")
    if text != previous {
      try! text.write(to: output, atomically: true, encoding: .utf8)
      previous = text
    }
    if primary, let name = try? String(contentsOf: press, encoding: .utf8),
      let button = view.views.values.compactMap({ $0 as? UIButton }).first(where: {
        $0.currentTitle == name || $0.configuration?.title == name
      })
    {
      try! FileManager.default.removeItem(at: press)
      button.sendActions(for: .touchUpInside)
    }
    DispatchQueue.main.asyncAfter(deadline: .now() + 0.05) { sample() }
  }
  sample()
}
