package exact.android

import android.view.MotionEvent
import android.view.VelocityTracker

// Each call is guarded by LAYOUT_PANS. The lean canvas keeps no per-hit or per-controller state.
internal const val LAYOUT_PANS = false
internal fun hasLayoutPan(scene: SceneState, nodeId: Int, root: Int, dx: Float, dy: Float) = false
internal typealias CanvasHitState = Any
internal typealias CanvasGestureState = Any
internal typealias CanvasPanState = ExactPickerHost

internal fun SceneState.interruptPan() {}
internal fun SceneState.retireChangedPan(removed: IntArray, renewed: IntArray) {}
internal fun SceneState.finishInterruptedPan() {}

internal fun includePan(hit: CanvasHitState, node: SceneNode, scrollCount: Int) {}
internal val CanvasHitResult.hasPan get() = false
internal fun CanvasHitResult.discardPans() {}
internal val GestureController.hasActivePan get() = false
internal fun GestureController.rememberPanOrigin(event: MotionEvent) {}
internal fun GestureController.panX(event: MotionEvent) = event.x
internal fun GestureController.panY(event: MotionEvent) = event.y
internal fun GestureController.addPanSample(tracker: VelocityTracker, event: MotionEvent) {}
internal fun GestureController.refreshLayoutPans(hit: CanvasHitResult?) {}
internal fun GestureController.cancelLayoutPan(hit: CanvasHitResult? = null) {}
internal fun GestureController.beginLayoutPan(
    hit: CanvasHitResult?, event: MotionEvent, downX: Float, downY: Float, cancelPending: () -> Unit,
) = false
internal fun GestureController.continueLayoutPan(event: MotionEvent, velocity: VelocityTracker?) = false
