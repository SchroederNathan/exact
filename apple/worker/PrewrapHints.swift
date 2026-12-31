// UIKit labels use hints to keep path segments together. Text areas wrap the original text.
func workerParagraph(
  _: WorkerCoreTextMeasurer, _ text: CFAttributedString, _ paragraph: ExactSceneMeasureParagraph
) -> CFAttributedString {
  paragraph.field < 2 && paragraph.whitespace == SceneKernelWhiteSpace.prewrap.rawValue
    ? prewrappedLayout(text as NSAttributedString) : text
}
