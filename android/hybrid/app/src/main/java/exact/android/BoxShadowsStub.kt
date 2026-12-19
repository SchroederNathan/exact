package exact.android

import android.graphics.Canvas
import android.graphics.RectF
import java.nio.ByteBuffer

internal const val CANVAS_SHADOWS = false
typealias ShadowNode = PatternNode
internal typealias ShadowPainter = Any

internal fun SceneNode.clearShadows(stamp: Long) {}
internal fun SceneNode.hasShadows() = false
internal fun SceneNode.invalidateShadowOverflow() {}
internal fun SceneNode.shadowOverflow(scene: SceneState) = 0f
internal fun SceneNode.shadowIntersects(
    scene: SceneState, x: Float, y: Float, width: Float, height: Float,
    left: Float, right: Float, top: Float, bottom: Float,
) = false
internal fun SceneState.readBoxShadows(buf: ByteBuffer, stamp: Long) {}
internal fun CanvasPrimitives.drawBoxShadows(
    canvas: Canvas, node: SceneNode, w: Float, h: Float, density: Float, bounds: RectF?,
    overlay: GestureController?, opacity: Float, inset: Boolean,
) {}
