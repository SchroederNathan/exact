@file:Suppress("UNUSED_PARAMETER")

package exact.android

import android.graphics.Canvas
import android.view.accessibility.AccessibilityNodeInfo
import java.nio.ByteBuffer

// All calls are guarded by the constant. Plain products carry no row or view storage.
internal const val CANVAS_REFRESH = false
internal const val REFRESH_EVENT = 0
internal const val REFRESH_ACTION = 0
typealias RefreshNode = PressNode
typealias RefreshSurface = KeyframeSurface
internal val SceneNode.hasPullHandler: Boolean get() = false
internal val SceneNode.canPull: Boolean get() = false
internal fun SceneNode.retireRefresh() {}
internal fun SceneState.keepRefresh(removed: IntArray): Any? = null
internal fun SceneState.readRefresh(buf: ByteBuffer, saved: Any?, changes: MutableMap<Int, Int>?) {}
internal fun ExactCanvasView.bindRefresh(scene: SceneState, send: (Long, Int, Int, Int, String) -> Unit) {}
internal fun ExactCanvasView.captureRefresh(hit: CanvasHitResult) {}
internal fun ExactCanvasView.validateRefresh() {}
internal fun ExactCanvasView.cancelRefresh() {}
internal fun ExactCanvasView.refreshActivity(active: Boolean) {}
internal fun ExactCanvasView.consumeRefresh(node: SceneNode, dy: Float): Float = dy
internal fun ExactCanvasView.releaseRefresh(): Boolean = false
internal fun ExactCanvasView.drawRefresh(c: Canvas, node: SceneNode, w: Float, h: Float, theme: ExactThemeState, dark: Boolean) {}
internal fun ExactCanvasView.describeRefresh(node: SceneNode, info: AccessibilityNodeInfo) {}
internal fun ExactCanvasView.requestRefresh(node: SceneNode): Boolean = false
internal fun ExactCanvasView.refreshSettlement(id: Int): (() -> Unit)? = null
typealias RefreshTheme = Any
internal fun ExactThemeState.supplyRefreshColors(read: (Boolean, Int) -> Int) {}
