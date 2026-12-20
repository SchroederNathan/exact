@file:Suppress("UNUSED_PARAMETER")
package exact.android

import java.nio.ByteBuffer

internal const val LIST_PLACEMENT = false
typealias PlacementOwner = ScrollSnapHost
internal val SceneState.placements get() = PlacementStub
internal object PlacementStub {
    fun read(scene: SceneState, buf: ByteBuffer, renewed: Set<Int>) {}
    fun deferRest() {}
    fun resetOnDecodeFailure() {}
    fun owns(node: SceneNode) = false
    fun ownsScrollWrite(node: SceneNode) = false
    fun commit(scene: SceneState) {}
    fun begin(scene: SceneState, id: Int, gesture: Any, replace: Boolean = true) {}
    fun acknowledgeLanding(scene: SceneState, node: SceneNode, gesture: Any?, initialY: Float, rowY: Float) = false
    fun rest(scene: SceneState, id: Int, gesture: Any?) {}
    fun move(scene: SceneState, node: SceneNode, force: Boolean) = false
    fun send(h: Long, now: Long) {}
    val sequence: Int? get() = null
    inline fun attachOwner(
        scene: SceneState, owner: java.util.concurrent.Executor, postResult: (Runnable) -> Unit,
        deliver: (PlacementStub) -> Boolean, invalidate: (SceneNode) -> Unit,
    ) {}
}
internal object PlacementNative {
    fun scale(h: Long, density: Float) {}
}
