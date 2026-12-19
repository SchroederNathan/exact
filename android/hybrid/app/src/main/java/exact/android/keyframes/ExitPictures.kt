package exact.android

import android.graphics.Canvas
import android.graphics.Picture
import android.graphics.RectF
import kotlin.math.ceil
import kotlin.math.roundToInt

// A picture records canvas commands and their resources before SceneState recycles the node.
// No node, callbacks, native child views or accessibility elements are kept in the picture.
private class Placement(scene: SceneState, view: ExactCanvasView, node: SceneNode, roots: IntArray) {
    val id = node.id
    val generation = node.generation
    val siblings = scene.nodes[node.parentId]?.children ?: roots
    val index = siblings.indexOf(id)
    val width = node.shownWidth
    val height: Float
    private val x = node.shownX + (scene.columnOf(id)?.colX ?: 0f)
    private val y = node.shownY
    private val angle: Float
    private val columnWidth = scene.columnOf(id)?.colW
    private val clip: RectF?
    private val scrollX = node.scrollX
    private val scrollY = node.scrollY
    val model: MotionValues

    init {
        val gt = view.gestureTransform(id)
        angle = gt?.rotateDeg ?: 0f
        height = gt.heightOr(node.shownHeight)
        model = MotionValues(node.opacity * (gt?.opacity ?: 1f), gt?.scale ?: 1f,
            scene.transforms.dx(node) + (gt?.tx ?: 0f), scene.transforms.dy(node) + (gt?.ty ?: 0f))
        clip = when {
            node.isScrollable -> RectF(0f, 0f, width, height)
            node.clipEnabled -> RectF(node.clipX, node.clipY, node.clipX + node.clipW, node.clipY + node.clipH)
            else -> null
        }
    }

    fun place(canvas: Canvas, dp: Float, sample: MotionValues?) {
        val tx = sample?.x?.takeUnless { it.isNaN() } ?: model.x
        val ty = sample?.y?.takeUnless { it.isNaN() } ?: model.y
        val scale = sample?.scale?.takeUnless { it.isNaN() } ?: model.scale
        val alpha = sample?.opacity?.takeUnless { it.isNaN() } ?: model.opacity
        val w = width * dp
        val h = height * dp
        canvas.translate((x + tx) * dp, (y + ty) * dp)
        if (angle != 0f) canvas.rotate(angle, w / 2, h / 2)
        if (scale != 1f) canvas.scale(scale, scale, w / 2, h / 2)
        if (columnWidth != null && columnWidth > 0f) canvas.clipRect(0f, 0f, columnWidth * dp, maxOf(h, canvas.height.toFloat()))
        if (alpha < 0.999f) canvas.saveLayerAlpha(0f, 0f, w, h, (alpha * 255f).roundToInt().coerceIn(0, 255))
        // The root picture already contains its own clip, scroll and children.
        if (sample == null) {
            if (clip != null) canvas.clipRect(clip.left * dp, clip.top * dp, clip.right * dp, clip.bottom * dp)
            canvas.translate(-(scrollX * dp).roundToInt().toFloat(), -(scrollY * dp).roundToInt().toFloat())
        }
    }
}

private class ExitPicture(
    val view: ExactCanvasView, val path: List<Placement>, val picture: Picture,
    private val timeline: KeyframeTimeline, slot: MountedAnimation, node: SceneNode,
) {
    // An exit is appended to the original list. Keep unrelated properties moving until
    // the final exit finishes, even when the list underneath it repeats forever.
    private val entering = if (slot.timeline.moving) slot.timeline.copyStopped() else null
    private val underlying = slot.model.snapshot()
    private val root = path.first()
    // Store only scalar samples. The original node can immediately return to the pool.
    private val alphaAtZero = if (CANVAS_PRESS) node.pressedOpacity(0f) else 0f
    private val alphaRange = (if (CANVAS_PRESS) node.pressedOpacity(1f) else 1f) - alphaAtZero
    private val capturedScale = slot.timeline.shown.scale.takeUnless { it.isNaN() } ?: underlying.scale
    private val scaleFactor = if (capturedScale > 0f) root.model.scale / capturedScale else 1f
    val id get() = root.id
    private var outer = 0
    private val dp = view.resources.displayMetrics.density
    private var started = false
    var parent = 0
    var next = 0
    val order get() = path[outer].index

    fun advance(now: Long, first: Boolean): Boolean {
        if (started == first) return true
        started = true
        timeline.sample(root.model, root.width, root.height, true, now)
        if (entering != null) {
            entering.sample(underlying, root.width, root.height, true, now)
            val sample = entering.shown
            sample.fillMissing(underlying)
            sample.scale *= scaleFactor
            sample.opacity = alphaAtZero + alphaRange * sample.opacity
            timeline.shown.fillMissing(sample)
        }
        return timeline.moving
    }

    // Draw at the former sibling position in the nearest surviving container. Freeze
    // intermediate geometry only while its owner is absent. An id reused by another mount
    // must never acquire a predecessor's snapshot.
    fun anchor(scene: SceneState, leaving: Set<Int>): Boolean {
        if (id in scene.nodes || id in scene.renewed) return false
        outer = 0
        parent = 0
        for (i in 1 until path.size) {
            val step = path[i]
            if (step.id in leaving || step.id in scene.renewed) return false
            val node = scene.nodes[step.id]
            if (node != null) {
                if (node.generation != step.generation || node.isCovered) return false
                parent = step.id
                break
            }
            outer = i
        }
        if (parent == 0 && view.renderRootOverride != 0) return false
        val anchor = path[outer]
        next = 0
        for (i in anchor.index + 1 until anchor.siblings.size) {
            val candidate = anchor.siblings[i]
            if (scene.nodes[candidate]?.parentId == parent) {
                next = candidate
                break
            }
        }
        return true
    }

    fun draw(canvas: Canvas) {
        val save = canvas.save()
        try {
            for (i in outer downTo 1) path[i].place(canvas, dp, null)
            root.place(canvas, dp, timeline.shown)
            canvas.drawPicture(picture)
        } finally {
            canvas.restoreToCount(save)
        }
    }
}

internal class ExitPictures {
    private val pictures = ArrayList<ExitPicture>()
    private val before = HashMap<Int, MutableList<ExitPicture>>()
    private val after = HashMap<Int, MutableList<ExitPicture>>()
    private val parents = HashSet<Int>()
    val empty get() = pictures.isEmpty()
    var recording = false
        private set

    fun clear() {
        pictures.clear()
        before.clear()
        after.clear()
        parents.clear()
    }

    fun capture(scene: SceneState, slots: Map<Int, MountedAnimation>, roots: IntArray, removed: Set<Int>?) {
        for ((id, slot) in slots) {
            if (removed != null && id !in removed) continue
            val view = slot.view ?: continue
            if (id in scene.renewed || slot.paintedAt != view.paintEpoch || slot.root != view.renderRootOverride) continue
            if (slot.exit.none { it.endTime > 0.0 }) continue
            val node = scene.nodes[id] ?: continue
            val path = ArrayList<Placement>()
            var ancestor: SceneNode? = node
            while (ancestor != null && path.size < MAX_SCENE_DEPTH) {
                path.add(Placement(scene, view, ancestor, roots))
                if (ancestor.id == view.renderRootOverride || ancestor.parentId == 0) break
                ancestor = scene.nodes[ancestor.parentId]
            }
            val root = path.first()
            val dp = view.resources.displayMetrics.density
            val width = root.width * dp
            val height = root.height * dp
            if (width <= 0f || height <= 0f || root.model.opacity <= 0f) continue
            val picture = Picture()
            val rec = picture.beginRecording(ceil(width).toInt(), ceil(height).toInt())
            recording = true
            try {
                if (!view.paintExit(rec, node, width, height)) continue
            } finally {
                picture.endRecording()
                recording = false
            }
            val timeline = KeyframeTimeline()
            timeline.replace(slot.exit)
            timeline.sample(root.model, root.width, root.height, true)
            if (timeline.moving) pictures.add(ExitPicture(view, path, picture, timeline, slot, node))
        }
    }

    private fun index() {
        before.clear()
        after.clear()
        parents.clear()
        pictures.sortBy { it.order }
        for (picture in pictures) {
            parents.add(picture.parent)
            if (picture.next == 0) after.getOrPut(picture.parent) { ArrayList() }.add(picture)
            else before.getOrPut(picture.next) { ArrayList() }.add(picture)
        }
    }

    fun reconcile(scene: SceneState, enabled: Boolean): Boolean {
        if (empty) return false
        if (!enabled) {
            clear()
            return true
        }
        val leaving = pictures.mapNotNullTo(HashSet()) { if (it.id in scene.nodes) null else it.id }
        pictures.removeAll { !it.anchor(scene, leaving) }
        index()
        return true
    }

    fun start(view: ExactCanvasView, now: Long) {
        for (i in pictures.indices) if (pictures[i].view === view) pictures[i].advance(now, first = true)
    }

    fun advance(scene: SceneState, now: Long, enabled: Boolean): Boolean {
        if (empty) return false
        var changed = false
        for (i in pictures.indices.reversed()) {
            val picture = pictures[i]
            if (!enabled || !picture.advance(now, first = false)) {
                pictures.removeAt(i)
                scene.nodes[picture.parent]?.renderDirty = true
                scene.markEnclosingRowDirty(picture.parent)
                changed = true
            }
        }
        if (changed) index()
        return changed
    }

    fun detach(view: ExactCanvasView): Boolean {
        if (!pictures.removeAll { it.view === view }) return false
        index()
        return true
    }

    fun forEachParent(visit: (Int) -> Unit) {
        for (id in parents) if (id != 0) visit(id)
    }

    fun hasParent(id: Int) = !recording && id in parents

    fun draw(view: ExactCanvasView, canvas: Canvas, parent: Int, next: Int) {
        if (empty || recording) return
        val rows = (if (next == 0) after[parent] else before[next]) ?: return
        for (i in rows.indices) {
            val picture = rows[i]
            if (picture.parent == parent && picture.view === view) picture.draw(canvas)
        }
    }
}
