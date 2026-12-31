import UIKit

extension SessionView {
  func openEditorFind(_ id: UInt32) -> Bool {
    guard let area = views[id] as? SceneTextArea, area.isFindInteractionEnabled,
      area.markedTextRange == nil, let snapshot, !snapshot.fieldInert(id),
      takeFocus(id, area), views[id] === area, area.isFirstResponder
    else { return false }
    area.findInteraction?.presentFindNavigator(showingReplace: false)
    return true
  }
}
