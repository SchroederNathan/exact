@file:Suppress("UNUSED_PARAMETER")

package exact.android

import android.graphics.Canvas
import java.nio.ByteBuffer

// Every caller is constant-folded. No clock, scene or node storage in an unselected product.
internal const val CANVAS_KEYFRAMES = false
typealias KeyframeScene = CanvasRevealState
typealias KeyframeNode = SelectionNode
typealias KeyframeSurface = SelectionSurface

internal fun SceneNode.displayOpacity(model: Float) = model
internal fun SceneNode.hasAnimatedAlpha() = false
internal fun SceneNode.resetKeyframe() {}
internal fun ExactCanvasView.installExitPainter(draw: (Canvas, SceneNode, Float, Float) -> Boolean) {}
internal val SceneState.keyframes get() = this
internal fun SceneState.prepare(scene: SceneState, previous: Int, whole: Boolean, roots: IntArray, removed: IntArray) {}
internal fun SceneState.commit(scene: SceneState, buf: ByteBuffer, whole: Boolean): Boolean = false
internal fun SceneState.clearKeyframes() {}
internal fun SceneState.forEachAnchor(visit: (Int) -> Unit) {}
internal fun SceneState.present(view: ExactCanvasView, now: Long) {}
internal fun SceneState.detach(view: ExactCanvasView) {}
internal fun SceneState.painted(node: SceneNode, view: ExactCanvasView) {}
internal fun SceneState.hasExits(parent: Int) = false
internal fun SceneState.drawExits(view: ExactCanvasView, canvas: Canvas, parent: Int, next: Int) {}
internal fun SceneState.visual(id: Int, base: GestureController.TransformState?) = base
internal fun SceneState.hasVisuals() = false
internal fun SceneState.ownsPage(id: Int) = false
