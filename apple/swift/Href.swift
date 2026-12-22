import UIKit

class LinkFeedbackControl: UIControl {
  var dimsLink = false {
    didSet {
      if oldValue && !dimsLink { layer.removeAnimation(forKey: "exact.link") }
    }
  }
  override var isHighlighted: Bool {
    didSet {
      guard dimsLink else { return }
      let now = layer.convertTime(CACurrentMediaTime(), from: nil)
      let fade = CABasicAnimation(keyPath: "opacity")
      fade.isAdditive = true
      fade.fromValue = -0.35 * layer.opacity
      if isHighlighted {
        fade.toValue = fade.fromValue
        fade.beginTime = now
        fade.duration = .greatestFiniteMagnitude
      } else if oldValue, let hold = layer.animation(forKey: "exact.link") {
        // A scroller can deliver down and up together.
        fade.toValue = 0
        fade.beginTime = max(now, hold.beginTime + 0.1)
        fade.fillMode = .backwards
        fade.duration = 0.2
        fade.timingFunction = CAMediaTimingFunction(name: .easeOut)
      } else {
        return layer.removeAnimation(forKey: "exact.link")
      }
      layer.add(fade, forKey: "exact.link")
    }
  }
  override func cancelTracking(with event: UIEvent?) {
    super.cancelTracking(with: event)
    if dimsLink { layer.removeAnimation(forKey: "exact.link") }
  }
}

final class LinkTextControl: SceneControlBase {
  let label = PlatformLabel()
  override func layoutSubviews() {
    super.layoutSubviews()
    if label.superview == nil { addSubview(label) }
    label.frame = bounds
  }
}
extension SessionView {
  @discardableResult func followHref(_ id: UInt32) -> Bool {
    guard let s = snapshot, let r: ExactSceneHref = s.row(id, .href) else { return false }
    let destination = s.hrefValue(id)
    if r.external == 0 {
      if let target = s.nativeTarget(id) { nativeInput(target, .navigate, value: destination) }
    } else {
      guard let url = URL(string: destination) else {
        refuse("href is not a URL; include its scheme")
        return true
      }
      UIApplication.shared.open(url, options: [:]) { [weak self] opened in
        guard let self = self else { return }
        if !opened { self.refuse("external href was refused; use a URL the system can open") }
        self.notifyExternalHrefCompleted(destination, opened)
      }
    }
    return true
  }
  func hrefFace(_ id: UInt32) {
    guard let link = views[id] as? LinkFeedbackControl, let s = snapshot else { return }
    link.dimsLink =
      s.row(id, .href) as ExactSceneHref? != nil
      && s.row(id, .pressfeedback) as ExactScenePressFeedback? == nil
    guard let control = link as? LinkTextControl else { return }
    clearAttributedForTypography(self, control.label)
    control.label.text = s.text(id)
    control.label.numberOfLines = 0
    control.label.font = platformFont(id)
    let colour: ExactSceneTextColour? = s.row(id, .textcolour)
    control.label.textColor = colour.map { packedControlColour($0.light, $0.dark) } ?? .link
    styleText(control.label, id)
    control.setNeedsLayout()
  }
}
private func clearAttributedForTypography(_: some UIView, _: UILabel) {}

extension Snapshot {
  func hrefValue(_ id: UInt32) -> String {
    stringBytes { exact_snapshot_side_text(raw, SceneTable.href.rawValue, UInt64(id), $0) }
  }
}
