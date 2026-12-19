@file:Suppress("UNUSED_PARAMETER")
package exact.android

import android.widget.OverScroller
import java.nio.ByteBuffer

internal const val LIST_REVEALS = false
internal typealias RowDestination = Any
internal inline fun SceneState.landRow(node: SceneNode, gesture: Any?, end: RowDestination) = false

// Inline the empty call so the compiler drops the glide callback with its list-only helpers.
internal inline fun SceneState.revealRows(
    buf: ByteBuffer,
    fingerDown: Boolean,
    dragId: Int,
    reportDrag: (SceneNode) -> Unit,
    glideId: Int,
    stopGlide: () -> Unit,
    root: Int = 0,
    move: (SceneNode, Float, Float, ListLanding?) -> Unit,
) {}

internal fun ExactCanvasView.startListScroll(scroller: OverScroller, node: SceneNode, x: Float, y: Float, density: Float) {}

internal fun SceneState.glideOwner(hit: CanvasHitResult?, id: Int, root: Int): SceneNode? = null
