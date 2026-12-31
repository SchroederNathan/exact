import UIKit
import UniformTypeIdentifiers

@MainActor func linkFileItems(_ offer: LinkOffer) -> [UIDragItem] {
  return offer.photos.enumerated().map { index, photo in
    let provider = NSItemProvider()
    provider.suggestedName = photo.name
    provider.preferredPresentationStyle = .attachment
    provider.registerFileRepresentation(
      forTypeIdentifier: photo.type.identifier, fileOptions: [], visibility: .all
    ) { done in
      // The system copies the immutable resource for the receiver.
      done(photo.url, false, nil)
      return nil
    }
    if index == 0 && !offer.plain.isEmpty {
      if let url = offer.fileLink {
        provider.registerObject(url as NSURL, visibility: .all)
      }
      provider.registerObject(offer.plain as NSString, visibility: .all)
    }
    return UIDragItem(itemProvider: provider)
  }
}
