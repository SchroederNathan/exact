import UIKit

private final class SheetPresenter: UIViewController {
  var presented: UIViewController?
  override var presentedViewController: UIViewController? { presented }
}

private final class SheetNavigation: UINavigationController {
  weak var presenter: UIViewController?
  override var presentingViewController: UIViewController? { presenter }
}

// This fixture supplies the scene's scroll axis for the fitted route.
@MainActor func fittedAxis(_ host: SessionView, _ node: UInt32, _ id: UInt32) -> UInt32? {
  guard let entry = host.entryByNode[node], entry.modal_group == 88 else { return nil }
  return entry.route
}

extension FoldHostProbeMain {
  private static func fittedReader() {
    let host = SessionView(frame: CGRect(x: 0, y: 0, width: 320, height: 400))
    host.snapshot?.header.revision = 9
    let page = SceneContent(frame: host.bounds)
    page.tag = 73
    host.entryByNode[73] = ProbeEntry(modal_group: 88, route: 2)
    host.addSubview(page)
    let list = ViewportScroll(frame: page.bounds)
    list.contentSize = list.bounds.size
    page.addSubview(list)
    host.views[11] = list
    host.locateScrollInset(11, under: page)
    host.applyReportedInsets()
    check(list.alwaysBounceVertical, "a fitted reader swallowed upward drags")
    check(!list.alwaysBounceHorizontal, "a vertical reader gained sideways travel")
    check(list.contentSize == list.bounds.size, "a fitted page grew artificial scroll space")
    host.terms.keyboard.bottom = 120
    host.applyReportedInsets()
    check(list.contentInset.bottom == 120, "fitted bounce displaced keyboard clearance")
    host.terms.keyboard.bottom = 0
    host.applyReportedInsets()
    check(list.contentInset == .zero, "the dismissed keyboard left an inset")

    list.alwaysBounceHorizontal = true
    host.entryByNode[73]?.route = 1
    host.applyReportedInsets()
    check(!list.alwaysBounceVertical && list.alwaysBounceHorizontal, "horizontal reader changed")
    list.refreshControl = UIRefreshControl()
    list.alwaysBounceVertical = true
    host.applyReportedInsets()
    check(list.alwaysBounceVertical, "a refresh control lost its pull")
    list.refreshControl = nil
    list.alwaysBounceVertical = false
    host.entryByNode[73]?.route = 2
    list.maximumZoomScale = 2
    host.applyReportedInsets()
    check(!list.alwaysBounceVertical, "a zoom surface gained vertical travel")
    list.maximumZoomScale = 1
    // A painted route adds its own mounted view above the controller's root.
    let route = UIView(frame: page.bounds)
    route.tag = page.tag
    page.addSubview(route)
    host.views[73] = route
    route.addSubview(list)
    host.applyReportedInsets()
    check(list.alwaysBounceVertical, "a painted route lost vertical bounce")
    let group = UIScrollView(frame: page.bounds)
    route.addSubview(group)
    group.addSubview(list)
    host.applyReportedInsets()
    check(!list.alwaysBounceVertical, "a nested reader intercepted sheet dismissal")
    page.addSubview(list)
    host.views[73] = nil
    route.removeFromSuperview()
    host.entryByNode[73]?.modal_group = 0
    host.applyReportedInsets()
    check(!list.alwaysBounceVertical, "an ordinary route acquired fitted bounce")
    let other = ViewportScroll(frame: page.bounds)
    page.addSubview(other)
    host.entryByNode[73]?.modal_group = 88
    host.views[12] = other
    host.locateScrollInset(12, under: page)
    host.applyReportedInsets()
    check(!other.alwaysBounceVertical, "a secondary reader acquired the primary gesture")
    check(list.alwaysBounceVertical, "the primary reader lost its gesture")
  }

  // The medium sheet observed in LLP 1263 R9 has a smaller frame than its
  // allocation. The keyboard stays in the window as the sheet changes size.
  static func sheetInsets() {
    fittedReader()
    let window = UIWindow(frame: CGRect(x: 0, y: 0, width: 402, height: 874))
    let host = SessionView(frame: window.bounds)
    window.addSubview(host)
    let controller = UIViewController()
    let page = SceneContent(frame: .zero)
    page.tag = 7
    controller.view = page
    host.controllers[42] = controller
    host.addSubview(page)
    page.host = host
    host.top = 0
    let dock: CGFloat = 328
    host.observed = CGRect(x: 0, y: 874 - dock, width: 402, height: dock)

    func sample() {
      let before = probe_owner_calls()
      page.layoutSubviews()
      let deadline = Date(timeIntervalSinceNow: 1)
      while probe_owner_calls() == before && Date() < deadline {
        RunLoop.main.run(until: Date(timeIntervalSinceNow: 0.005))
      }
      check(probe_owner_calls() > before, "missing sheet report")
    }

    func place(height: CGFloat, gap: CGFloat) {
      let scale = (402 - 2 * gap) / 402
      page.bounds = CGRect(x: 0, y: 0, width: 402, height: height)
      page.center = CGPoint(x: 201, y: 874 - gap - height * scale / 2)
      page.transform = CGAffineTransform(scaleX: scale, y: scale)
      sample()
      let report = probe_owner()
      check(report.width == 402 && report.height == Float(height), "sheet used screen size")
      check(report.safe_area.bottom == 34, "sheet changed local clearance")
      let overlap = Float((dock - gap) / scale)
      print("sheet width \(report.width), gap \(gap), keyboard \(probe_owner_keyboard())")
      check(
        abs(probe_owner_keyboard() - overlap) < 0.01, "keyboard depth outside sheet coordinates")
    }

    let medium: CGFloat = 469 + 2.0 / 3
    place(height: medium, gap: 8)
    place(height: 812, gap: 0)
    place(height: medium, gap: 8)
    host.observed = .zero
    sample()
    check(probe_owner_keyboard() == 0, "scaled sheet kept the dismissed keyboard")

    probe_cover()
    defer { probe_contain() }
    let nav = SheetNavigation(rootViewController: controller)
    nav.modalPresentationStyle = .pageSheet
    check(nav.sheetPresentationController != nil, "missing sheet configuration")
    sample()
    check(probe_owner().cover == 1, "unpresented navigation cleared the covering route")
    let presenter = SheetPresenter()
    nav.presenter = presenter
    presenter.presented = UIViewController()
    sample()
    check(probe_owner().cover == 1, "embedded stack inherited a parent presentation")
    presenter.presented = nav
    sample()
    check(probe_owner().cover == 0, "presented sheet lost its own clearance")
  }
}
