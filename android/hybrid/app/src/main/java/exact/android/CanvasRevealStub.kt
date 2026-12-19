@file:Suppress("UNUSED_PARAMETER")

package exact.android

import java.nio.ByteBuffer

// Every use is guarded by the constant. The unselected scene has no reveal storage.
internal const val CANVAS_REVEALS = false
typealias CanvasRevealState = PlacementOwner

internal fun SceneState.revealMotion(id: Int): Any? = null
internal fun SceneState.readReveals(buf: ByteBuffer) {}
internal fun SceneState.applyReveals(view: ExactCanvasView?) {}
internal fun SceneState.cancelReveals(view: ExactCanvasView) {}
internal fun SceneState.retireRevealAxes(owner: Int, x: Boolean, y: Boolean) {}
internal fun SceneState.retireReveals(ids: Set<Int>) {}
internal fun SceneState.clearReveals() {}
