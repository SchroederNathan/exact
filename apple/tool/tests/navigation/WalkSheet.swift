import UIKit

@MainActor func trailingSheet(_ sheet: UISheetPresentationController) -> Bool? {
  guard #available(iOS 27.0, *) else { return nil }
  return sheet.preferredPlacement == .trailing
}
