import ExactAppModules
import SwiftUI
import Translation

import struct ExactModules.CallContext
import enum ExactModules.ModuleCallError

extension ExactTranslationModule {
  func presentTranslation(context call: CallContext, args: ExactTranslation_PresentTranslationArgs)
    async throws -> Bool
  {
    guard #available(iOS 17.4, macOS 14.4, *) else {
      throw ModuleCallError.declaredRefusal(
        reason: "presentTranslation needs iOS 17.4 or macOS 14.4. Show the original text.")
    }
    guard !args.text.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty else {
      throw ModuleCallError.invalidArgument(field: "text", detail: "Pass text to translate.")
    }
    let panel = Panel()
    return try await context.present(call, waitForDismissal: { await panel.waitForDismissal() }) {
      presenter, reply in
      let element = try self.context.presentationElement(call)
      #if os(macOS)
        let root = presenter.contentView
      #else
        let root = presenter.viewIfLoaded
      #endif
      guard let root, let window = root.window,
        let anchor = args.element == nil ? root : element, anchor.window === window,
        let frame = visibleFrame(anchor, in: root)
      else {
        reply.send(false)
        return {}
      }
      let target = Target(text: args.text, panel: panel)
      #if os(macOS)
        let view = PassiveTarget(rootView: target)
        view.sizingOptions = []
        panel.remove = { view.removeFromSuperview() }
      #else
        let controller = UIHostingController(rootView: target)
        presenter.addChild(controller)
        let view = controller.view!
        view.backgroundColor = .clear
        view.isUserInteractionEnabled = false
        panel.remove = { [weak panel] in
          // SwiftUI can present from an ancestor of the hosting controller.
          panel?.closing =
            sequence(first: controller as UIViewController, next: { $0.parent })
            .lazy.compactMap { $0.presentedViewController }.first
          controller.willMove(toParent: nil)
          view.removeFromSuperview()
          controller.removeFromParent()
        }
      #endif
      panel.reply = reply
      view.frame = frame
      root.addSubview(view)
      #if os(iOS)
        controller.didMove(toParent: presenter)
      #endif
      return { panel.close() }
    }
  }
}

@MainActor private func visibleFrame(_ anchor: ExactNativeView, in root: ExactNativeView) -> CGRect?
{
  #if os(macOS)
    guard !anchor.isHiddenOrHasHiddenAncestor else { return nil }
    let frame = root.convert(anchor.bounds.intersection(anchor.visibleRect), from: anchor)
      .intersection(root.visibleRect)
  #else
    guard anchor.isDescendant(of: root) else { return nil }
    var frame = root.convert(anchor.bounds, from: anchor).intersection(root.bounds)
    for view in sequence(first: anchor, next: { $0.superview }) {
      guard !view.isHidden, view.alpha > 0 else { return nil }
      if view.clipsToBounds {
        frame = frame.intersection(root.convert(view.bounds, from: view))
      }
    }
  #endif
  return frame.isEmpty ? nil : frame
}

@MainActor private final class Panel: ObservableObject {
  @Published var showing = false
  var remove: (() -> Void)?
  var reply: ExactSDKReply<Bool>?

  #if os(iOS)
    weak var closing: UIViewController?
  #endif

  func waitForDismissal() async {
    #if os(iOS)
      // Removing the host starts a UIKit transition. The caller may already be cancelled.
      guard let closing else { return }
      await Task {
        while closing.presentingViewController != nil {
          try? await Task.sleep(for: .milliseconds(30))
        }
      }.value
    #endif
  }

  func close() {
    guard let reply else { return }
    self.reply = nil
    showing = false
    remove?()
    remove = nil
    reply.send(true)
  }
}

@available(iOS 17.4, macOS 14.4, *)
private struct Target: View {
  let text: String
  @ObservedObject var panel: Panel

  var body: some View {
    Color.clear
      .accessibilityHidden(true)
      .translationPresentation(isPresented: $panel.showing, text: text)
      .onAppear { panel.showing = true }
      .onChange(of: panel.showing) { _, showing in
        if !showing { panel.close() }
      }
  }
}

#if os(macOS)
  @available(macOS 14.4, *)
  private final class PassiveTarget: NSHostingView<Target> {
    override func hitTest(_ point: NSPoint) -> NSView? { nil }
  }
#endif
