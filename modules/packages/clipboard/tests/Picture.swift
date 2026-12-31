import AppKit
import ExactAppModules
import ExactModules
import ImageIO

private final class Withheld: NSObject, NSPasteboardItemDataProvider {
  func pasteboard(
    _ pasteboard: NSPasteboard?, item: NSPasteboardItem,
    provideDataForType type: NSPasteboard.PasteboardType
  ) {}
}

@main
struct Picture {
  @MainActor static func main() async throws {
    if CommandLine.arguments.count == 3 {
      let board = NSPasteboard(name: .init(CommandLine.arguments[1]))
      let badge = CommandLine.arguments[2] == "badge.png"
      guard let data = board.data(forType: .png),
        let source = CGImageSourceCreateWithData(data as CFData, nil),
        CGImageSourceGetType(source) == "public.png" as CFString,
        let info = CGImageSourceCopyPropertiesAtIndex(source, 0, nil) as? [CFString: Any],
        info[kCGImagePropertyGPSDictionary] == nil,
        data.range(of: Data("private note".utf8)) == nil,
        data.range(of: Data("taken at home".utf8)) == nil,
        let bitmap = NSBitmapImageRep(data: data),
        bitmap.pixelsWide == (badge ? 2 : 16), bitmap.pixelsHigh == (badge ? 1 : 32),
        let red = bitmap.colorAt(x: 0, y: 0),
        red.redComponent > 0.9, red.greenComponent < 0.1, red.blueComponent < 0.1
      else { throw ClipboardPicture.invalid }
      return
    }
    let board = NSPasteboard.withUniqueName()
    defer { board.releaseGlobally() }
    let bundle = URL(fileURLWithPath: #filePath).deletingLastPathComponent()
      .appendingPathComponent("image")
    let home = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
    let tmp = home.appendingPathComponent("tmp")
    try FileManager.default.createDirectory(at: tmp, withIntermediateDirectories: true)
    defer { try? FileManager.default.removeItem(at: home) }
    let files = ExactAppFiles(home: home.path, mac: nil)
    func read(_ name: String) throws -> Data {
      try ClipboardPicture.read(name, files: files, bundle: bundle)
    }
    try await checkWrites(board, png: ClipboardPicture.png(read("assets/badge.png")).data)
    let host = ExactSDKHost()
    let module = ExactClipboardModule(context: ExactModuleContext())
    let call = CallContext(
      sessionId: 1, generation: 1, owner: 1, requestId: 1,
      origin: .userGesture, userActivation: true, foreground: true)
    host.begin(call) { true }
    host.bind(module.context, call, grants: ["clipboard.read"])
    let folder = tmp.appendingPathComponent("picked")
    func paste(_ call: CallContext) async throws -> ClipboardImage {
      try await module.pastePicture(
        call, active: true, board: board.name.rawValue, directory: folder)
    }
    do {
      _ = try await paste(
        CallContext(
          sessionId: 1, generation: 1, owner: 1, requestId: 2,
          origin: .app, userActivation: false, foreground: true))
      fatalError("Pasted without a press")
    } catch ModuleCallError.declaredRefusal {}
    board.clearContents()
    precondition(board.setString("no picture", forType: .string))
    let empty = try await paste(call)
    precondition(
      empty.path == nil && empty.type == nil && empty.width == nil && empty.height == nil)
    for name in ["badge.png", "photo.jpg", "turned.png"] {
      let data = try read("./assets/" + name)
      try data.write(to: tmp.appendingPathComponent(name))
      let png = try ClipboardPicture.png(read("app:/tmp/" + name)).data
      board.clearContents()
      precondition(
        board.setData(data, forType: name.hasSuffix("jpg") ? .init("public.jpeg") : .png))
      let pasted = try await paste(call)
      let badge = name == "badge.png"
      precondition(
        pasted.type == "image/png" && pasted.width == (badge ? 2 : 16)
          && pasted.height == (badge ? 1 : 32))
      let saved = try read(pasted.path!)
      precondition(saved == png)
      try putPicture(saved, on: board, invalid: ClipboardPicture.invalid)
      let reader = Process()
      reader.executableURL = URL(fileURLWithPath: CommandLine.arguments[0])
      reader.arguments = [board.name.rawValue, name]
      try reader.run()
      reader.waitUntilExit()
      precondition(reader.terminationStatus == 0, name)
    }
    let badge = try read("assets/badge.png")
    try await checkPNG(board, badge)
    let photo = try read("assets/photo.jpg")
    func offer(_ types: [(String, Data)]) {
      board.clearContents()
      let item = NSPasteboardItem()
      for (type, data) in types { precondition(item.setData(data, forType: .init(type))) }
      precondition(board.writeObjects([item]))
    }
    let png = ("public.png", badge)
    let jpeg = ("public.jpeg", photo)
    for (first, second, width) in [
      (("public.svg-image", Data("<svg/>".utf8)), png, 2.0),
      (jpeg, png, 2), (("public.png", Data()), jpeg, 16),
      (("public.png", Data([1])), jpeg, 16),
    ] {
      offer([first, second])
      let picture = try await paste(call)
      precondition(picture.width == width)
    }
    for name in ["note.txt", "photo.jpg"] {
      let url = tmp.appendingPathComponent(name).resolvingSymlinksInPath()
      try photo.write(to: url)
      offer([("public.file-url", Data(url.absoluteString.utf8)), png])
      let picture = try await paste(call)
      precondition(picture.width == (name == "note.txt" ? nil : 16))
    }
    let provider = Withheld()
    let item = NSPasteboardItem()
    precondition(item.setDataProvider(provider, forTypes: [.png]))
    board.clearContents()
    precondition(board.writeObjects([item]))
    do {
      _ = try await paste(call)
      fatalError("Accepted a withheld picture")
    } catch ModuleCallError.permissionDenied {}
    offer([png])
    let blocked = tmp.appendingPathComponent("blocked")
    try Data().write(to: blocked)
    do {
      _ = try await module.pastePicture(
        call, active: true, board: board.name.rawValue, directory: blocked)
      fatalError("Saved under a regular file")
    } catch ModuleCallError.custom(code: "SAVE_FAILED", message: _) {}

    let cancelled = tmp.appendingPathComponent("cancelled")
    module.context.isLive = { !FileManager.default.fileExists(atPath: cancelled.path) }
    do {
      _ = try await module.pastePicture(
        call, active: true, board: board.name.rawValue, directory: cancelled)
      fatalError("Returned a path after cancellation")
    } catch ModuleCallError.cancelled {}
    module.context.isLive = nil
    let leftovers = try FileManager.default.contentsOfDirectory(atPath: cancelled.path)
    precondition(leftovers.isEmpty)

    let result = try await module.pastePicture(call, active: true, board: board.name.rawValue)
    let path = result.path!
    let app = ExactAppFiles(
      home: NSHomeDirectory(), mac: (ExactAppFiles.macImageID(), NSTemporaryDirectory()))
    let file = try app.open(path).file
    let image = try NSBitmapImageRep(data: file.readToEnd()!)
    try file.close()
    precondition(image?.pixelsWide == 2 && image?.pixelsHigh == 1)
    board.clearContents()
    try await module.writeImage(
      context: call, args: .init(source: path), to: board,
      active: { true }, load: ClipboardPicture.load)
    let clean = try ClipboardPicture.png(badge).data
    precondition(board.data(forType: .png) == clean)
    host.close()
    let remaining = try FileManager.default.contentsOfDirectory(atPath: folder.path)
    precondition(remaining.isEmpty)
    try FileManager.default.createSymbolicLink(
      at: tmp.appendingPathComponent("link"),
      withDestinationURL: bundle.appendingPathComponent("assets/badge.png"))
    for name in [
      "app:/tmp/link", "app:/tmp/../tmp/badge.png", "assets/../assets/badge.png",
      "file:///tmp/picture", "/etc/hosts", "https://example.org/a.jpg",
    ] {
      do {
        _ = try read(name)
        fatalError(name)
      } catch ModuleCallError.custom(code: "UNREADABLE_SOURCE", message: _) {}
    }
    let large = tmp.appendingPathComponent("large")
    try Data().write(to: large)
    let handle = try FileHandle(forWritingTo: large)
    try handle.truncate(atOffset: (64 << 20) + 1)
    try handle.close()
    do {
      _ = try read("app:/tmp/large")
      fatalError("Oversized file accepted")
    } catch ModuleCallError.custom(code: "PAYLOAD_TOO_LARGE", message: _) {}

    do {
      _ = try ClipboardPicture.png(Data(count: (64 << 20) + 1))
      fatalError("Oversized paste accepted")
    } catch ModuleCallError.custom(code: "PAYLOAD_TOO_LARGE", message: _) {}
    // Give the JPEG frame 8000 rows and 8001 columns.
    var wide = try read("assets/photo.jpg")
    let frame = wide.range(of: Data([0xff, 0xc0]))!.lowerBound
    wide.replaceSubrange((frame + 5)..<(frame + 9), with: [31, 64, 31, 65])
    do {
      _ = try ClipboardPicture.png(wide)
      fatalError("Oversized image accepted")
    } catch ModuleCallError.custom(code: "PAYLOAD_TOO_LARGE", message: _) {}
    // The PNG has valid chunk checksums but its pixels cannot be decompressed.
    let damaged = try Data(contentsOf: bundle.appendingPathComponent("damaged.png"))
    for data in [Data([0]), damaged] {
      do {
        _ = try ClipboardPicture.png(data)
        fatalError("Damaged picture accepted")
      } catch ModuleCallError.custom(code: "INVALID_IMAGE", message: _) {}
    }
  }

  @MainActor static func checkPNG(_ board: NSPasteboard, _ badge: Data) async throws {
    let writer = ExactClipboardModule(context: ExactModuleContext())
    let call = CallContext(
      sessionId: 1, generation: 1, owner: 1, requestId: 1, origin: .app,
      userActivation: false, foreground: true)
    func copy(_ data: Data) async throws {
      try await writer.writePng(context: call, args: .init(png: Array(data)), to: board) { true }
    }
    let note = Data("private note".utf8)
    precondition(badge.range(of: note) != nil)
    try await copy(badge)
    guard let data = board.data(forType: .png), data.range(of: note) == nil,
      let bitmap = NSBitmapImageRep(data: data), bitmap.pixelsWide == 2, bitmap.pixelsHigh == 1,
      let red = bitmap.colorAt(x: 0, y: 0), let green = bitmap.colorAt(x: 1, y: 0),
      red.redComponent > 0.9, red.greenComponent < 0.1, red.blueComponent < 0.1,
      green.greenComponent > 0.9, green.redComponent < 0.1, green.blueComponent < 0.1
    else { fatalError("Expected the two pixels without the private note") }

    let change = board.changeCount
    do {
      try await writer.writePng(context: call, args: .init(png: Array(badge)), to: board) { false }
      fatalError("Copied from an inactive app")
    } catch ModuleCallError.declaredRefusal {}
    precondition(board.changeCount == change)
    // The checksums are valid but color type 1 is undefined.
    let unreadable = Data(
      base64Encoded:
        "iVBORw0KGgoAAAANSUhEUgAAAAIAAAABCAEAAABp9UczAAAAD0lEQVR4nGP4z8DA8J8BAAf/Af8Bf4mnAAAAAElFTkSuQmCC"
    )!
    for damaged in [Data(badge.dropFirst()), unreadable] {
      do {
        try await copy(damaged)
        fatalError("Copied a damaged PNG")
      } catch ModuleCallError.custom(let code, _) {
        precondition(code == "INVALID_PNG")
      }
      precondition(board.changeCount == change && board.data(forType: .png) == data)
    }
  }

  @MainActor static func checkWrites(_ board: NSPasteboard, png: Data) async throws {
    let context = ExactModuleContext()
    let writer = ExactClipboardModule(context: context)
    func call(_ foreground: Bool) -> CallContext {
      CallContext(
        sessionId: 1, generation: 2, owner: 1, requestId: 1, origin: .userGesture,
        userActivation: true, foreground: foreground)
    }
    let item = ClipboardItem(text: "old", type: "x-exact/card", data: "private")
    try writer.write([item], for: call(true), to: board, active: true)
    let args = ExactClipboard_WriteImageArgs(source: "assets/badge.png")
    enum Case: CaseIterable { case background, inactive, expired, cancelled, newer, success }
    for test in Case.allCases {
      var active = true
      context.isLive = { true }
      let task = Task { @MainActor in
        try await writer.writeImage(
          context: call(test != .background), args: args, to: board,
          active: { active }
        ) { source in
          precondition(source == args.source)
          switch test {
          case .inactive: active = false
          case .expired: context.isLive = { false }
          case .cancelled: withUnsafeCurrentTask { $0?.cancel() }
          case .newer:
            board.clearContents()
            precondition(board.setString("new", forType: .string))
          default: break
          }
          return png
        }
      }
      do {
        try await task.value
        precondition(test == .success, "unexpected write: \(test)")
        precondition(writer.copy == nil && board.data(forType: .png) == png)
        return
      } catch is CancellationError {
        precondition(test == .cancelled)
      } catch ModuleCallError.declaredRefusal {
        precondition(test != .cancelled && test != .success)
      }
      precondition(board.string(forType: .string) == (test == .newer ? "new" : "old"))
      precondition(writer.copy?.items == [item])
    }
  }
}
