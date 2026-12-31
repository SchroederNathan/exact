//! The Swift links of the uniform renderer.

use crate::build::SelectedPlan;
use crate::links::hooks;

pub(crate) fn emit_uniform_links(selected: &SelectedPlan, swift: &mut String) {
    hooks! { swift, selected.uniform;
        "prepareMacUniform()" => "exact_uniform_prepare()";
        @MainActor "applyMacUniform(_ host: SessionView, _ revision: Revision, _ snapshot: Snapshot)" =>
            "UniformPages.of(host)?.apply(revision, snapshot)";
        @MainActor "showMacUniform(_ host: SessionView)" => "UniformPages.of(host)?.show()";
        @MainActor "scrollMacUniform(_ host: SessionView, _ node: UInt32, _ view: NSView)" =>
            "UniformPages.of(host)?.scrolled(node, view: view)";
        @MainActor "turnMacUniform(_ host: SessionView, over node: UInt32, _ on: Bool, _ scales: Bool)" =>
            "UniformPages.of(host)?.state(.over, node, on, scales: scales)";
        @MainActor "turnMacUniform(_ host: SessionView, keyed node: UInt32, _ on: Bool, _ scales: Bool)" =>
            "UniformPages.of(host)?.state(.keyed, node, on, scales: scales)";
        @MainActor "turnMacUniform(_ host: SessionView, held node: UInt32, _ on: Bool, _ scales: Bool)" =>
            "UniformPages.of(host)?.state(.held, node, on, scales: scales)";
        @MainActor "closeMacUniform(_ host: SessionView)" => "UniformPages.close(host)";
        @MainActor "stillMacUniform(_ host: SessionView, _ view: NSView, _ node: UInt32? = nil, _ scale: CGFloat? = nil) -> () -> Void" =>
            ["{ uniformStill(host, view, node, scale) }"], "{}";
        @MainActor "drawnMacUniform(_ host: SessionView, _ node: UInt32, _ size: CGSize) -> NSBitmapImageRep?" =>
            ["{ uniformStill(host, node, size, nil, whole: true) }"], "nil";
    }
    if !selected.uniform {
        swift.push_str(
            r#"@MainActor @inline(__always) func macDrawsTextAlone(_ host: SessionView, _ scene: Snapshot, _ node: ExactSceneNode) -> Bool { false }
@MainActor @inline(__always) func addMacParagraphs(_ host: SessionView, _ scene: Snapshot, _ changed: inout Set<UInt32>) {}
@MainActor @inline(__always) func mountedMacView(_ host: SessionView, _ id: UInt32) -> NSView? { host.views[id] }
@inline(__always) func mountedMacText(_ host: SessionView, _ id: UInt32, in clip: NSView, _ port: CGRect) -> NSView? { nil }
@inline(__always) func mountMacTexts(_ host: SessionView, under event: NSEvent) {}
@inline(__always) func mountMacLinks(_ host: SessionView, at point: NSPoint, in window: NSWindow?) -> Bool { false }
@inline(__always) func mountMacStops(_ host: SessionView) {}
@inline(__always) func macDrawsBoxAlone(_ host: SessionView, _ scene: Snapshot, _ node: ExactSceneNode) -> Bool { false }
@inline(__always) func hearMacReader(_ host: SessionView?) {}
"#,
        );
    }
    hooks! { swift, selected.uniform;
        @MainActor "giveMacUniform(_ host: SessionView, _ source: String, _ image: CGImage)" =>
            "UniformPages.of(host)?.give(source, image)";
    }
    hooks! { swift, selected.uniform && selected.archive_plan.images;
        @MainActor "offerMacPicture(_ view: NSView, _ host: SessionView)" => "(view as? SceneImageView)?.givePicture(to: host)";
    }
    if selected.uniform && selected.archive_plan.image_fade {
        swift.push_str(
            r#"@MainActor func fadesDrawing(_ view: SceneImageView, _ seconds: Float) -> Bool {
  let above = sequence(first: view as NSView, next: \.superview).lazy
  let host = above.compactMap { $0 as? SessionView }.first
  host.flatMap(UniformPages.of)?.arrives(view.nodeId, in: seconds)
  return true
}
"#,
        );
    }
    hooks! { swift, selected.uniform && selected.scroll;
        @MainActor "uniformScroller(_ view: NSView) -> (NSView, NSView)?" =>
            ["{ (view as? SceneScrollView).map { ($0.contentView, $0.flippedDoc) } }"], "nil";
    }
    hooks! { swift, selected.uniform && selected.dialogs;
        @MainActor "macUniformDialogs(_ host: SessionView) -> Set<UInt32>" =>
            ["{ (host.dialogHostStorage as? MacDialogHost)?.openDialogIds ?? [] }"], "[]";
    }
    hooks! { swift, selected.uniform && selected.vectors;
        "macUniformDrawings() -> Data" => ["{ macVectorData() }"], "Data()";
    }
    hooks! { swift, selected.uniform && selected.paragraph_links;
        "hasDrawnLinks(_ snapshot: Snapshot, _ id: UInt32) -> Bool" =>
            "exact_snapshot_row(snapshot.raw, SceneTable.paragraphlinks.rawValue, UInt64(id)) != nil", "false";
    }
}
