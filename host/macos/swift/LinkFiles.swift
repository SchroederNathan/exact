import AppKit
import UniformTypeIdentifiers

private final class LinkFile: NSObject, NSFilePromiseProviderDelegate {
  let photo: LinkPhoto
  let queue: OperationQueue

  init(_ photo: LinkPhoto, queue: OperationQueue) {
    self.photo = photo
    self.queue = queue
  }

  func filePromiseProvider(_ provider: NSFilePromiseProvider, fileNameForType type: String)
    -> String
  {
    photo.name
  }

  func operationQueue(for provider: NSFilePromiseProvider) -> OperationQueue { queue }

  func filePromiseProvider(
    _ provider: NSFilePromiseProvider, writePromiseTo url: URL,
    completionHandler: @escaping (Error?) -> Void
  ) {
    do {
      try FileManager.default.copyItem(at: photo.url, to: url)
      completionHandler(nil)
    } catch {
      completionHandler(error)
    }
  }
}

private final class LinkedPromise: NSFilePromiseProvider {
  let extra = NSPasteboardItem()

  override func writableTypes(for pasteboard: NSPasteboard) -> [NSPasteboard.PasteboardType] {
    super.writableTypes(for: pasteboard) + extra.types
  }

  override func pasteboardPropertyList(forType type: NSPasteboard.PasteboardType) -> Any? {
    extra.string(forType: type) ?? super.pasteboardPropertyList(forType: type)
  }
}

@MainActor func linkFileWriters(_ offer: LinkOffer) -> [NSPasteboardWriting] {
  let queue = OperationQueue()
  return offer.photos.enumerated().map { index, photo -> NSPasteboardWriting in
    let captioned = index == 0 && !offer.plain.isEmpty
    func addText(to item: NSPasteboardItem) {
      if let link = offer.fileLink { item.setString(link.absoluteString, forType: .URL) }
      item.setString(offer.plain, forType: .string)
    }
    if photo.path.hasPrefix("app:") {
      if !captioned { return photo.url as NSURL }
      let item = NSPasteboardItem()
      item.setString(photo.url.absoluteString, forType: .fileURL)
      addText(to: item)
      return item
    }
    let file = LinkFile(photo, queue: queue)
    let promise: NSFilePromiseProvider
    if captioned {
      let linked = LinkedPromise(fileType: photo.type.identifier, delegate: file)
      addText(to: linked.extra)
      promise = linked
    } else {
      promise = NSFilePromiseProvider(fileType: photo.type.identifier, delegate: file)
    }
    // AppKit holds its delegate weakly. Retain it for the life of the promise.
    promise.userInfo = file
    return promise
  }
}
