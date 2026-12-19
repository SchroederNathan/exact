package exact.android

import java.nio.ByteBuffer

// An unselected canvas has neither feedback state nor a decoder.
internal const val CANVAS_PRESS = false
typealias PressNode = KeyframeNode
internal typealias PressMotion = Any

internal fun SceneNode.retirePress() {}
internal fun SceneNode.clearPressStamp() {}
internal fun SceneNode.replacePressPaint(stamp: Int) {}
internal fun SceneNode.pressedOpacity(base: Float) = base
internal fun SceneNode.pressedBackground(base: Int) = base
internal fun SceneState.readPressFeedback(buf: ByteBuffer, stamp: Int) {}
internal fun PressMotion.startFeedback(view: ExactCanvasView, scene: SceneState, target: SceneNode) {}
internal fun PressMotion.releaseFeedback() {}
internal fun PressMotion.cancelFeedback() {}
internal fun PressMotion.capturePress(node: SceneNode?) {}
internal fun PressMotion.ownsMount(node: SceneNode) = false
internal fun PressMotion.syncFeedback(view: ExactCanvasView, scene: SceneState, node: SceneNode, held: Boolean) {}
internal val PressMotion.feedbackActive get() = false
internal fun PressMotion.pressPose(id: Int, base: GestureController.TransformState?) = base
