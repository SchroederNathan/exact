@file:Suppress("UNUSED_PARAMETER", "NOTHING_TO_INLINE")
package exact.android

import android.graphics.Bitmap
import android.graphics.Canvas
import java.nio.ByteBuffer

internal const val IMAGE_FADES = false
typealias ImageFadeHost = BorderHost

internal fun SceneState.removeStandIn(node: SceneNode) {}
internal fun SceneState.readStandIn(node: SceneNode, buf: ByteBuffer) {}
internal fun SceneState.standsIn(node: SceneNode, url: String) = false
internal fun SceneState.pictureArrived(node: SceneNode) {}
internal inline fun SceneState.showsStandIn(node: SceneNode, know: (String) -> Boolean) = false
internal inline fun SceneState.forEachStandIn(
    width: Float, height: Float, root: Int, know: (String) -> Boolean, visit: (SceneNode) -> Unit,
) {}
internal fun SceneState.fades(url: String) = false
internal fun SceneState.stepFades() {}
internal fun ExactCanvasView.drawFading(canvas: Canvas, node: SceneNode, ready: Bitmap?, w: Float, h: Float, rounded: Boolean) {}
