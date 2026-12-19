package exact.android

import android.view.MotionEvent
import android.view.View

// All call sites are constant-folded in a product without selectable groups.
internal const val CANVAS_SELECTION = false
typealias SelectionNode = Any
typealias SelectionSurface = View
internal typealias SelectionHit = Any

internal fun SceneNode.retireSelection() {}
internal fun SceneState.selectionOwner(node: SceneNode): SceneNode? = null
internal fun SelectionHit.select(node: SceneNode) {}
internal val SelectionHit.hasSelection: Boolean get() = false
internal fun View.selectionTouch(event: MotionEvent): Boolean = false
internal fun View.queueSelection(scene: SceneState, hit: CanvasHitResult, event: MotionEvent) {}
internal fun View.validateSelection() {}
internal fun View.clearSelection() {}
