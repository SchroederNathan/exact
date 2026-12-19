precondition(PickedFiles.types(" image/*, .PNG, text/plain ") == [.image, .png, .plainText])
precondition(PickedFiles.types("") == [.data])

let manager = FileManager.default
let root = manager.temporaryDirectory.appendingPathComponent(UUID().uuidString)
try manager.createDirectory(at: root, withIntermediateDirectories: true)
defer { try? manager.removeItem(at: root) }
let source = root.appendingPathComponent("a,橙\nfile.png")
let data = Data([1, 2, 3])
try data.write(to: source)
let selection = try PickedFiles.copy([source, source], under: root)
let fields = selection.payload.components(separatedBy: "\0")
precondition(fields.count == 8)
for i in 0..<2 {
  precondition(fields[4 * i] == "app:/tmp/picked/\(selection.directory.lastPathComponent)/\(i)")
  precondition(fields[4 * i + 1] == source.lastPathComponent)
  precondition(fields[4 * i + 2] == "image/png" && fields[4 * i + 3] == "3")
  let saved = try Data(contentsOf: selection.directory.appendingPathComponent(String(i)))
  precondition(saved == data)
}
let link = root.appendingPathComponent("link")
try manager.createSymbolicLink(at: link, withDestinationURL: source)
for urls in [
  [], [source, root], [source, link], [source, root.appendingPathComponent("missing")],
] {
  do {
    _ = try PickedFiles.copy(urls, under: root)
    fatalError("unexpected import")
  } catch {}
}
let kept = try manager.contentsOfDirectory(
  atPath: selection.directory.deletingLastPathComponent().path)
precondition(kept == [selection.directory.lastPathComponent])

final class UIDocumentPickerViewController {}
struct NativeTarget {
  var target = (node: UInt32(4), generation: UInt32(2), revision: UInt64(1))
  let authority = NSObject()
}
struct Snapshot {
  var header = (session: UInt64(9), revision: UInt64(5))
  var generation = UInt32(2)
  var covered = false
  func inert(_ id: UInt32) -> Bool { covered }
  func acceptsTarget(_ id: UInt32, generation: UInt32) -> Bool {
    id == 4 && self.generation == generation
  }
}

// The presenter can dismiss and release a picker without a delegate callback.
var dismissed: UIDocumentPickerViewController? = UIDocumentPickerViewController()
let abandoned = DocumentRequest(dismissed!, NativeTarget())
precondition(abandoned.active)
dismissed = nil
precondition(!abandoned.active)

var picked: UIDocumentPickerViewController? = UIDocumentPickerViewController()
let selectionRequest = DocumentRequest(picked!, NativeTarget())
precondition(!selectionRequest.beginImport(UIDocumentPickerViewController()))
precondition(selectionRequest.beginImport(picked!))
precondition(!selectionRequest.beginImport(picked!))
picked = nil
precondition(selectionRequest.active)

var snapshot = Snapshot()
let refreshed = selectionRequest.target(in: snapshot)
precondition(refreshed?.target.revision == snapshot.header.revision)
precondition(refreshed?.authority === selectionRequest.input.authority)
snapshot.covered = true
precondition(selectionRequest.target(in: snapshot) == nil)
snapshot.covered = false
snapshot.generation += 1
precondition(selectionRequest.target(in: snapshot) == nil)
