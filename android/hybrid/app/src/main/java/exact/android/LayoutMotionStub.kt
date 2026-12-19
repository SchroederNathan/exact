@file:Suppress("UNUSED_PARAMETER")

package exact.android

import java.nio.ByteBuffer

internal const val CANVAS_LAYOUT_MOTION = false
internal val SceneNode.animatingLayout get() = false
internal val SceneNode.animatingTranslation get() = false
internal val SceneNode.animatingOpacity get() = false
internal val SceneNode.shownOpacity get() = modelOpacity
internal fun SceneNode.translatedOffset(horizontal: Boolean) = 0f
internal val SceneNode.shownX get() = x
internal val SceneNode.shownY get() = y
internal val SceneNode.shownWidth get() = width
internal val SceneNode.shownHeight get() = height

internal class LayoutMotion(scene: SceneState) {
    fun opacity(node: SceneNode, previous: Float) {}
    fun read(node: SceneNode, buf: ByteBuffer, flags: Int) {
        check(flags == 0) { "Canvas timing requires the motion presenter" }
    }
    fun onFrame(invalidate: () -> Unit) {}
    fun geometry(node: SceneNode, gen: Int, parent: Int, x: Float, y: Float, w: Float, h: Float) {}
    fun commit(whole: Boolean) = false
    fun forEachNode(visit: (Int) -> Unit) {}
    fun remove(id: Int) {}
    fun clear() {}
}
