@file:Suppress("UNUSED_PARAMETER")

package exact.android

internal const val KEY_SURFACES = false
internal const val KEY = 6

typealias KeyCanvas = ControlCanvas
internal typealias KeyHit = CanvasHitState

internal val SceneNode.takesKeys get() = false
internal val CanvasHitResult.keysId get() = 0
internal fun CanvasHitResult.meetKeys(node: SceneNode) {}

internal fun ExactCanvasView.focusKeys(id: Int) = false
internal fun ExactCanvasView.commandKeys(id: Int, blur: Boolean) {}
internal inline fun ExactCanvasView.keysNode(left: Boolean): Int? = null
internal fun ExactCanvasView.syncKeys() {}
internal fun ExactActivity.dispatchKeyOnOwner(canvas: ExactCanvasView, rev: Long, node: Int, gen: Int, key: String) {}
