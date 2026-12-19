@file:Suppress("UNUSED_PARAMETER")

package exact.android

import android.view.View

// The compiler drops every call behind the constant before this facade is removed.
internal const val VIDEO_CONTROLS_ENABLED = false
internal fun ExactVideoHost.hasControls(nodeId: Int): Boolean = false
internal fun syncControls(scene: SceneState, canvas: ExactCanvasView, binding: Any) {}
internal fun removeControls(canvas: ExactCanvasView, picture: View) {}
internal fun Any.positionWithUserChoice(generation: Int, ms: Int, completed: Boolean, paused: Boolean): Nothing =
    error("controls not linked")
internal fun Any.observePause(authored: Boolean) {}
internal fun Any.userChoice(): Boolean? = null
