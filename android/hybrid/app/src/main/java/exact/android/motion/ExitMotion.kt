package exact.android

import android.animation.ValueAnimator
import android.graphics.Bitmap
import android.graphics.Canvas
import android.graphics.RenderNode
import android.view.animation.AnimationUtils
import java.nio.ByteBuffer
import kotlin.math.ceil
import kotlin.math.max

internal const val EXIT_MOTION = true

/** How far a picture reaches past the box of its element, in dp, for what the element draws outside. */
private const val MARGIN = 32f

/** The elements that have left the scene and still play `-exact-exit-animation` (LLP 1063). */
open class ExitOwner : SharedOwner() {
    internal val exits = ExitMotion()
}

private object ExitNative {
    @JvmStatic external fun play(
        wire: ByteArray, width: Double, height: Double,
        x: Double, y: Double, scaleX: Double, scaleY: Double, rotate: Double, opacity: Double,
    ): Long
    @JvmStatic external fun sample(handle: Long, seconds: Double, out: DoubleArray): Boolean
    @JvmStatic external fun end(handle: Long)
}

/** The picture of an element, and where its box was in its parent, in dp. */
private class Leaving(
    val id: Int, val parent: Int, val generation: Int, val x: Float, val y: Float,
    val picture: RenderNode, val margin: Float, val handle: Long,
) {
    val began = AnimationUtils.currentAnimationTimeMillis()
}

internal class ExitMotion {
    private val leaving = ArrayList<Leaving>(0)
    private val look = DoubleArray(6)
    private var recorded: SceneNode? = null
    private var changed = false
    var view: ExactCanvasView? = null
    /** The canvas of the open dialog that holds an element. */
    var sheet: ((SceneNode) -> ExactCanvasView?)? = null
    val running get() = leaving.isNotEmpty()

    /** Take the pictures while the elements are still in the scene. */
    fun read(scene: SceneState, buf: ByteBuffer) {
        repeat(buf.int) {
            val id = buf.int
            val length = buf.int
            check(length in 0..buf.remaining()) { "invalid exit length $length (remaining=${buf.remaining()})" }
            val wire = ByteArray(length).also(buf::get)
            leave(scene, scene.nodeById(id) ?: return@repeat, wire)
        }
    }

    private fun leave(scene: SceneState, node: SceneNode, wire: ByteArray) {
        val view = sheet?.invoke(node) ?: view ?: return
        if (node.isDialogRoot || scene.anyAbove(node) { it.isCovered }) return
        // A row also leaves a list because it has scrolled away.
        val (left, top) = scene.origin(node)
        if (!scene.isInView(node, left, top)) return
        val own = view.gestureTransform(node.id)
        val height = own.heightOr(node.shownHeight)
        val margin = if (BOX_SHADOWS) max(MARGIN, scene.shadowOutset) else MARGIN
        recorded = node
        val picture = try {
            view.picture(node, height, margin)
        } finally {
            recorded = null
        }
        val handle = ExitNative.play(
            wire, node.shownWidth.toDouble(), height.toDouble(),
            (scene.transforms.dx(node) + (own?.tx ?: 0f)).toDouble(),
            (scene.transforms.dy(node) + (own?.ty ?: 0f)).toDouble(),
            (own?.scale ?: 1f).toDouble(), (own?.scaleY ?: 1f).toDouble(), (own?.rotateDeg ?: 0f).toDouble(),
            own.drawnOpacity(node.opacity).toDouble(),
        )
        if (handle == 0L) return
        val generation = scene.nodeById(node.parentId)?.generation ?: 0
        leaving.add(Leaving(node.id, node.parentId, generation, node.shownX, node.shownY, picture, margin, handle))
        changed = true
    }

    val recording get() = recorded != null

    /** Whether the element goes into its picture now. That has no opacity, as the exit plays it. */
    fun records(node: SceneNode) = recorded === node

    /** A field is a view of its own and goes at once, so the picture holds a copy of it. */
    fun drawField(fields: ExactFieldHost?, canvas: Canvas, node: SceneNode) {
        val field = fields?.bindings?.get(node.id)?.view ?: return
        if (field.width <= 0 || field.height <= 0) return
        val copy = Bitmap.createBitmap(field.width, field.height, Bitmap.Config.ARGB_8888)
        field.draw(Canvas(copy))
        canvas.drawBitmap(copy, 0f, 0f, null)
    }

    /** Forget what is back, and what has no parent any more. True when the elements are not those of before. */
    fun commit(scene: SceneState, whole: Boolean): Boolean {
        if (leaving.isNotEmpty()) {
            drop {
                whole || scene.nodeById(it.id) != null || !show(it) ||
                    it.parent != 0 && scene.nodeById(it.parent)?.generation != it.generation
            }
        }
        return changed.also { changed = false }
    }

    /** Set how each element looks in this frame. True while one is still on its way. */
    fun step(scene: SceneState): Boolean {
        if (leaving.isEmpty()) return false
        val still = !ValueAnimator.areAnimatorsEnabled()
        drop { still || !show(it) }
        if (changed) scene.rebuildGestureAncestors()
        changed = false
        return running
    }

    fun holds(parent: Int) = running && leaving.any { it.parent == parent }

    fun forEachParent(visit: (Int) -> Unit) = leaving.forEach { if (it.parent != 0) visit(it.parent) }

    /** Draw what has left [parent] over what is still in it. */
    fun draw(scene: SceneState, canvas: Canvas, parent: Int, density: Float) {
        if (leaving.isEmpty() || scene.backdrops.stopped || !canvas.isHardwareAccelerated) return
        for (left in leaving) {
            if (left.parent != parent) continue
            canvas.save()
            canvas.translate((left.x - left.margin) * density, (left.y - left.margin) * density)
            canvas.drawRenderNode(left.picture)
            canvas.restore()
        }
    }

    fun clear() = drop { true }

    private fun show(left: Leaving): Boolean {
        val density = view?.primitives?.density ?: return false
        val seconds = (AnimationUtils.currentAnimationTimeMillis() - left.began) / 1000.0
        if (!ExitNative.sample(left.handle, seconds, look)) return false
        with(left.picture) {
            setTranslationX(look[0].toFloat() * density)
            setTranslationY(look[1].toFloat() * density)
            setScaleX(look[2].toFloat())
            setScaleY(look[3].toFloat())
            setRotationZ(look[4].toFloat())
            setAlpha(look[5].toFloat().coerceIn(0f, 1f))
        }
        return true
    }

    private inline fun drop(crossinline goes: (Leaving) -> Boolean) {
        val gone = leaving.removeAll { left -> goes(left).also { if (it) ExitNative.end(left.handle) } }
        changed = changed || gone
    }
}

private fun ExactCanvasView.picture(node: SceneNode, height: Float, margin: Float): RenderNode {
    val density = primitives.density
    val width = node.shownWidth
    val picture = RenderNode("exit")
    picture.setClipToBounds(false)
    picture.setPosition(0, 0, ceil((width + 2 * margin) * density).toInt(), ceil((height + 2 * margin) * density).toInt())
    picture.setPivotX((width / 2 + margin) * density)
    picture.setPivotY((height / 2 + margin) * density)
    val canvas = picture.beginRecording()
    canvas.translate(margin * density, margin * density)
    drawNodeBody(canvas, node, width * density, height * density, childrenCanCache = false, childCacheDepth = 1, suppressVideoPunch = true)
    picture.endRecording()
    return picture
}
