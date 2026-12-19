package exact.android

import android.animation.ValueAnimator
import android.content.Context
import android.graphics.Canvas
import android.view.Choreographer
import java.nio.ByteBuffer

internal const val CANVAS_KEYFRAMES = true

abstract class KeyframeScene : CanvasRevealState() {
    internal val keyframes = CanvasKeyframes()
}

abstract class KeyframeNode : SelectionNode() {
    internal var keyframe: MountedAnimation? = null
    internal fun resetKeyframe() { keyframe = null }
    internal fun hasAnimatedAlpha() = keyframe?.animatesAlpha == true
    internal fun displayOpacity(model: Float): Float {
        val sample = keyframe?.timeline?.shown ?: return model
        return if (sample.opacity.isNaN()) model else sample.opacity
    }
}

abstract class KeyframeSurface(context: Context) : SelectionSurface(context) {
    internal var paintEpoch = 0L
    internal lateinit var paintExit: (Canvas, SceneNode, Float, Float) -> Boolean

    internal fun installExitPainter(draw: (Canvas, SceneNode, Float, Float) -> Boolean) {
        paintExit = draw
    }
}

internal class MountedAnimation(val generation: Int) {
    var enter: List<MotionEntry> = emptyList()
    var exit: List<MotionEntry> = emptyList()
    val timeline = KeyframeTimeline()
    val model = MotionValues()
    private val output = GestureController.TransformState()
    private var basisWidth = 0f
    private var basisHeight = 0f
    var root = 0
    var animatesAlpha = false
        private set
    var presented = false
    var paintedAt = -1L
    var view: ExactCanvasView? = null

    fun bind(lists: MotionLists) {
        if (enter != lists.enter) {
            timeline.replace(lists.enter)
            enter = lists.enter
            animatesAlpha = enter.any { entry -> entry.stops.any { it.opacity != null } }
            presented = false
        }
        exit = lists.exit
    }

    fun observe(scene: SceneState, node: SceneNode, enabled: Boolean, now: Long = Long.MIN_VALUE) {
        model.opacity = node.modelOpacity
        model.scale = node.motion?.scale ?: 1f
        model.x = scene.transforms.dx(node)
        model.y = scene.transforms.dy(node)
        basisWidth = node.shownWidth
        basisHeight = node.shownHeight
        timeline.sample(model, basisWidth, basisHeight, enabled, now)
        node.keyframe = this
    }

    fun resized(node: SceneNode) = basisWidth != node.shownWidth || basisHeight != node.shownHeight

    fun visual(base: GestureController.TransformState?, scene: SceneState, node: SceneNode): GestureController.TransformState? {
        val animated = timeline.shown
        if (!animated.hasTransform) return base
        // EXTF displacement is applied by each consumer outside this sample. Replace it once.
        output.tx = if (animated.x.isNaN()) base?.tx ?: 0f else animated.x - scene.transforms.dx(node)
        output.ty = if (animated.y.isNaN()) base?.ty ?: 0f else animated.y - scene.transforms.dy(node)
        output.scale = if (animated.scale.isNaN()) base?.scale ?: 1f else animated.scale
        output.rotateDeg = base?.rotateDeg ?: 0f
        output.opacity = base?.opacity ?: 1f
        output.heightOverride = base?.heightOverride ?: Float.NaN
        return output
    }

    fun suspendClock() {
        view = null
        paintedAt = -1
        timeline.stopClock()
        presented = false
    }
}

// One clock per scene, shared by its main window and any currently displayed sheet canvases.
// Only this object retains exits. Routing, hit tests and accessibility see the live scene.
internal class CanvasKeyframes : Choreographer.FrameCallback {
    private val slots = HashMap<Int, MountedAnimation>()
    fun ownsPage(id: Int) = id in slots
    private val surfaces = ArrayList<ExactCanvasView>()
    private val exits = ExitPictures()
    private var owner: SceneState? = null
    private var posted = false
    private var topologyChanged = false
    private var hasVisual = false

    fun clearKeyframes() {
        cancelFrame()
        exits.clear()
        for (id in slots.keys) owner?.nodes?.get(id)?.resetKeyframe()
        slots.clear()
        surfaces.clear()
        owner = null
        topologyChanged = false
        hasVisual = false
    }

    fun prepare(scene: SceneState, previous: Int, whole: Boolean, roots: IntArray, removed: IntArray) {
        if (previous != scene.generation) clearKeyframes()
        owner = scene
        if (slots.isEmpty()) return
        if ((whole || removed.isNotEmpty()) && ValueAnimator.areAnimatorsEnabled()) {
            exits.capture(scene, slots, roots, if (whole) null else removed.toHashSet())
        }
        for (id in removed) retire(scene, id)
        for (id in scene.renewed) retire(scene, id)
    }

    private fun retire(scene: SceneState, id: Int) {
        if (slots.remove(id) == null) return
        scene.nodes[id]?.resetKeyframe()
        touch(scene, id)
    }

    private fun touch(scene: SceneState, id: Int) {
        scene.nodes[id]?.renderDirty = true
        scene.markEnclosingRowDirty(id)
        scene.axTopologyChanged = true
        if (EXACT_NATIVE_VIEWS_ENABLED) scene.nativeViewLayoutSeq++
        topologyChanged = true
    }

    private fun read(scene: SceneState, buf: ByteBuffer): Map<Int, MotionLists?> {
        if (buf.remaining() < 4 || buf.getInt(buf.position()) != MotionWire.MAGIC) return emptyMap()
        buf.int
        val count = buf.int
        check(count in 1..buf.remaining() / 8) { "Invalid EXKA update count" }
        val rows = HashMap<Int, MotionLists?>()
        repeat(count) {
            val id = buf.int
            val size = buf.int
            check(id != 0 && !rows.containsKey(id)) { "Invalid or duplicate EXKA owner" }
            if (size == 0) {
                rows[id] = null
            } else {
                val node = checkNotNull(scene.nodes[id]) { "Missing EXKA owner" }
                val lists = MotionWire.read(buf, size)
                check(lists.enter.isNotEmpty() || lists.exit.isNotEmpty()) { "Empty EXKA list" }
                check(!node.hasGesture && node.motion?.scalePivot != true) { "Conflicting EXKA transform owner" }
                check(node.kind == KIND_BOX || node.kind == KIND_PRESSABLE || node.kind == KIND_TEXT || node.kind == KIND_IMAGE ||
                    node.kind == KIND_SVG || (node.kind == KIND_NATIVE_VIEW && lists.exit.isEmpty())) {
                    "Unsupported EXKA owner"
                }
                rows[id] = lists
            }
        }
        return rows
    }

    fun commit(scene: SceneState, buf: ByteBuffer, whole: Boolean): Boolean {
        val rows = read(scene, buf)
        if (rows.isEmpty() && slots.isEmpty() && exits.empty && !topologyChanged) return false
        val live = slots.iterator()
        while (live.hasNext()) {
            val (id, slot) = live.next()
            if (scene.nodes[id]?.generation != slot.generation || (whole && !rows.containsKey(id))) {
                live.remove()
                scene.nodes[id]?.resetKeyframe()
                touch(scene, id)
            }
        }
        for ((id, lists) in rows) {
            if (lists == null) {
                retire(scene, id)
            } else {
                val node = scene.nodes.getValue(id)
                slots.getOrPut(id) { MountedAnimation(node.generation) }.bind(lists)
                touch(scene, id)
            }
        }
        val enabled = ValueAnimator.areAnimatorsEnabled()
        if (exits.reconcile(scene, enabled)) topologyChanged = true
        hasVisual = false
        for ((id, slot) in slots) {
            val node = scene.nodes.getValue(id)
            val root = scene.presentationRoot(node)
            if (slot.root != root) slot.suspendClock()
            slot.root = root
            slot.observe(scene, node, enabled)
            hasVisual = hasVisual || slot.timeline.shown.hasTransform || !slot.timeline.shown.opacity.isNaN()
        }
        if (!needsFrame()) cancelFrame()
        return topologyChanged.also { topologyChanged = false }
    }

    fun visual(id: Int, base: GestureController.TransformState?): GestureController.TransformState? {
        if (!hasVisual) return base
        val slot = slots[id] ?: return base
        // A layout frame can arrive before the next canvas draw, even after a forwards fill.
        // Re-evaluate its percentage basis without advancing the animation clock.
        val scene = owner ?: return base
        val node = scene.nodes[id] ?: return base
        if (slot.resized(node)) slot.observe(scene, node, true)
        return slot.visual(base, scene, node)
    }

    fun hasVisuals() = hasVisual

    fun forEachAnchor(visit: (Int) -> Unit) {
        for ((id, slot) in slots) {
            // A cached parent would skip the visibility stamp for an exit-only child.
            // Its unchanged body can still use its own RenderNode.
            val anchor = if (slot.enter.isNotEmpty()) id else owner?.nodes?.get(id)?.parentId ?: 0
            if (anchor != 0) visit(anchor)
        }
        exits.forEachParent(visit)
    }

    fun painted(node: SceneNode, view: ExactCanvasView) {
        if (exits.recording) return
        val slot = node.keyframe ?: return
        if (slot.exit.isNotEmpty()) {
            slot.view = view
            slot.paintedAt = view.paintEpoch
        }
    }

    fun hasExits(parent: Int) = exits.hasParent(parent)
    fun drawExits(view: ExactCanvasView, canvas: Canvas, parent: Int, next: Int) {
        exits.draw(view, canvas, parent, next)
    }

    fun present(view: ExactCanvasView, now: Long) {
        val scene = owner ?: return
        if (slots.isEmpty() && exits.empty) return
        if (view !in surfaces) surfaces.add(view)
        view.paintEpoch++
        val enabled = ValueAnimator.areAnimatorsEnabled()
        for ((id, slot) in slots) {
            if (slot.root != view.renderRootOverride) continue
            val node = scene.nodes[id] ?: continue
            if (!slot.presented || slot.resized(node) || !enabled) {
                slot.observe(scene, node, enabled, if (slot.presented) Long.MIN_VALUE else now)
                slot.presented = true
            }
        }
        if (enabled) {
            exits.start(view, now)
            schedule()
        } else {
            if (exits.reconcile(scene, false)) scene.rebuildGestureAncestors()
            if (!needsFrame()) cancelFrame()
        }
    }

    fun detach(view: ExactCanvasView) {
        surfaces.remove(view)
        for (slot in slots.values) {
            if (slot.view === view || slot.root == view.renderRootOverride) slot.suspendClock()
        }
        if (exits.detach(view)) owner?.rebuildGestureAncestors()
        if (!needsFrame()) cancelFrame()
    }

    private fun needsFrame(): Boolean = surfaces.isNotEmpty() &&
        (!exits.empty || slots.values.any { it.presented && it.timeline.moving })

    private fun schedule() {
        if (!posted && needsFrame()) {
            Choreographer.getInstance().postFrameCallback(this)
            posted = true
        }
    }

    private fun cancelFrame() {
        if (posted) Choreographer.getInstance().removeFrameCallback(this)
        posted = false
    }

    override fun doFrame(frameTimeNanos: Long) {
        posted = false
        val scene = owner ?: return
        if (surfaces.isEmpty()) return
        val enabled = ValueAnimator.areAnimatorsEnabled()
        hasVisual = false
        for ((id, slot) in slots) {
            val node = scene.nodes[id] ?: continue
            if (slot.presented && (slot.timeline.moving || !enabled)) {
                slot.observe(scene, node, enabled, frameTimeNanos)
            }
            hasVisual = hasVisual || slot.timeline.shown.hasTransform || !slot.timeline.shown.opacity.isNaN()
        }
        if (exits.advance(scene, frameTimeNanos, enabled)) scene.rebuildGestureAncestors()
        for (i in surfaces.indices) surfaces[i].layoutFrame()
        schedule()
    }
}

private fun SceneState.presentationRoot(start: SceneNode): Int {
    var node = start
    repeat(MAX_SCENE_DEPTH) {
        if (node.isCovered) return -1
        if (node.isDialogRoot) return node.id
        if (node.parentId == 0) return 0
        node = nodes[node.parentId] ?: return -1
    }
    return -1
}
