package exact.android

import android.view.MotionEvent
import android.view.VelocityTracker

// Each call is guarded by LAYOUT_PANS. The lean canvas keeps no per-hit or per-controller state.
internal const val LAYOUT_PANS = false
internal typealias CanvasHitState = Any
internal typealias CanvasGestureState = Any

internal fun CanvasHitState.includePan(node: SceneNode, scrollCount: Int) {}
internal val CanvasHitResult.hasPan get() = false
internal fun CanvasHitResult.discardPans() {}
internal val GestureController.hasActivePan get() = false
internal fun GestureController.refreshLayoutPans(hit: CanvasHitResult?) {}
internal fun GestureController.cancelLayoutPan(hit: CanvasHitResult? = null) {}
internal fun GestureController.beginLayoutPan(
    hit: CanvasHitResult?, event: MotionEvent, downX: Float, downY: Float, cancelPending: () -> Unit,
) = false
internal fun GestureController.continueLayoutPan(event: MotionEvent, velocity: VelocityTracker?) = false
