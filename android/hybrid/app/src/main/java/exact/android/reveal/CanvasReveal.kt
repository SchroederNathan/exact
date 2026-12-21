package exact.android

import android.animation.Animator
import android.animation.AnimatorListenerAdapter
import android.animation.ValueAnimator
import java.nio.ByteBuffer

internal const val CANVAS_REVEALS = true

// The final delta tail belongs to this publication only. Apply it after all surfaces sync.
internal fun SceneState.applyReveals(view: ExactCanvasView?) = presentReveals(this, view)

open class CanvasRevealState : PlacementOwner() {
    private class Running(
        val target: Int,
        val animator: ValueAnimator,
        var moveX: Boolean,
        var moveY: Boolean,
    )
    private var pending = emptyList<ElementReveal>()
    private var surface: ExactCanvasView? = null
    private val running = mutableMapOf<Int, Running>()

    internal fun readReveals(buf: ByteBuffer) {
        pending = emptyList()
        if (!buf.hasRemaining()) return
        check(buf.remaining() >= 8 && buf.int == 0x314c5652) { "Expected RVL1" }
        val count = buf.int
        check(count > 0 && count * 20L == buf.remaining().toLong()) { "Invalid reveal count" }
        pending = List(count) {
            val id = buf.int
            val generation = buf.int
            val mode = buf.int
            check(id != 0 && mode in 0..31) { "Invalid reveal" }
            ElementReveal(id, generation, mode, buf.int / 64f, buf.int / 64f)
        }
    }

    internal fun clearReveals() {
        pending = emptyList()
        stop()
    }

    internal fun revealing(id: Int) = id in running

    internal fun cancelReveals(view: ExactCanvasView) {
        if (surface === view) stop()
    }

    // A newer authored offset owns only its axis, even when it clamps to the current value.
    internal fun retireRevealAxes(owner: Int, x: Boolean, y: Boolean) {
        val motion = running[owner] ?: return
        if (x) motion.moveX = false
        if (y) motion.moveY = false
        if (!motion.moveX && !motion.moveY) motion.animator.cancel()
        else if (y && LIST_PLACEMENT) surface?.scene?.let { it.placements.rest(it, owner, motion) }
    }

    internal fun retireReveals(ids: Set<Int>) {
        if (running.isEmpty()) return
        for ((owner, motion) in running.toList()) {
            if (owner in ids || motion.target in ids) retireRevealAxes(owner, x = true, y = true)
        }
    }

    private fun stop() {
        for (motion in running.values.toList()) motion.animator.cancel()
        surface = null
    }

    internal fun takeReveals() = pending.also { pending = emptyList() }

    internal fun presentReveals(scene: SceneState, view: ExactCanvasView?) {
        if (surface !== view && surface != null) stop()
        val batch = takeReveals()
        if (view == null) return
        batch.forEach { request ->
            request.visit(scene, view.renderRootOverride) { node, step ->
                if (node.changesReportOffset(step.nextX, step.nextY)) {
                    retireRevealAxes(node.id, x = true, y = true)
                } else running[node.id]?.animator?.cancel()
                val moving = node.scrollX != step.nextX || node.scrollY != step.nextY
                if (!view.admitReveal(node, moving)) return@forEach
                if (!moving) return@visit
                if (request.smooth && view.canAnimateReveal && ValueAnimator.areAnimatorsEnabled() &&
                    view.isAnnouncementSurfaceActive()
                ) {
                    animate(scene, view, request, node, step)
                } else {
                    view.applyScroll(node, step, true)
                }
            }
        }
    }

    private fun animate(
        scene: SceneState, view: ExactCanvasView, request: ElementReveal,
        node: SceneNode, step: ExactCanvasView.ScrollStepResult,
    ) {
        val id = node.id
        val generation = node.generation
        val sceneGeneration = scene.generation
        val fromX = node.scrollX
        val fromY = node.scrollY
        val animation = ValueAnimator.ofFloat(0f, 1f)
        surface = view
        val motion = Running(request.target, animation, fromX != step.nextX, fromY != step.nextY)
        running[id] = motion
        animation.addListener(object : AnimatorListenerAdapter() {
            override fun onAnimationEnd(animation: Animator) {
                val observed = if (node.reportsScrollX) motion.moveX else motion.moveY
                if (observed && scene.nodes[id] === node && node.generation == generation) view.finishReveal(node)
                running.remove(id)
                if (running.isEmpty()) surface = null
                if (LIST_PLACEMENT) scene.placements.rest(scene, id, motion)
            }
        })
        animation.addUpdateListener {
            if (scene.generation != sceneGeneration || scene.nodes[id] !== node || node.generation != generation ||
                !node.isScrollable || !request.live(scene, view.renderRootOverride, id)
            ) {
                it.cancel()
                return@addUpdateListener
            }
            val t = it.animatedFraction
            val x = if (motion.moveX) {
                (fromX + (step.nextX - fromX) * t).coerceIn(0f, node.maxScrollX)
            } else node.scrollX
            val y = if (motion.moveY) {
                (fromY + (step.nextY - fromY) * t).coerceIn(0f, node.maxScrollY)
            } else node.scrollY
            if (x != node.scrollX || y != node.scrollY) {
                view.applyScroll(node, ExactCanvasView.ScrollStepResult(x, y), t == 1f)
            }
        }
        if (LIST_PLACEMENT && motion.moveY && !node.reportsScrollX) {
            scene.placements.begin(scene, id, motion, replace = false)
        }
        animation.start()
    }
}

internal class ElementReveal(
    val target: Int, private val generation: Int, private val mode: Int,
    private val top: Float, private val bottom: Float,
) {
    val smooth get() = mode and 16 != 0
    private val SceneNode.stationary get() = inert || width <= 0f || height <= 0f

    fun live(scene: SceneState, root: Int, owner: Int): Boolean {
        if (!isCanvasTargetLive(scene, target, generation, root)) return false
        var id = target
        while (id != 0 && id != root) {
            id = scene.nodes.getValue(id).parentId
            if (id == owner) return scene.nodes[id]?.stationary == false
        }
        return false
    }

    inline fun visit(scene: SceneState, root: Int, move: (SceneNode, ExactCanvasView.ScrollStepResult) -> Unit) {
        if (!isCanvasTargetLive(scene, target, generation, root)) return
        var node = scene.nodes.getValue(target)
        val width = node.width
        val height = (node.height + top + bottom).coerceAtLeast(0f)
        var x = 0f
        var y = -top
        while (node.id != root && node.parentId != 0) {
            x += scene.revealX(node)
            y += scene.revealY(node)
            node = scene.nodes.getValue(node.parentId)
            if (node.isScrollable && node.stationary) {
                x -= node.scrollX
                y -= node.scrollY
            } else if (node.isScrollable) {
                val left = revealOffset(node.scrollX, node.width, x, x + width, mode shr 2 and 3).coerceIn(0f, node.maxScrollX)
                val up = revealOffset(node.scrollY, node.height, y, y + height, mode and 3).coerceIn(0f, node.maxScrollY)
                move(node, ExactCanvasView.ScrollStepResult(left, up))
                // In the outer port the target will be at the inner port's destination.
                x -= left
                y -= up
            }
        }
    }
}
