import UIKit

@MainActor func applySheetPlacement(_ sheet: UISheetPresentationController, _ placement: Int?) {
  guard #available(iOS 27.0, *), let placement else { return }
  switch placement {
  case 1: sheet.preferredPlacement = .leading
  case 2: sheet.preferredPlacement = .center
  case 3: sheet.preferredPlacement = .trailing
  default: sheet.preferredPlacement = .automatic
  }
}
