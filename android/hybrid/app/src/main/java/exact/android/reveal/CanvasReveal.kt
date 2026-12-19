package exact.android

import android.animation.Animator
import android.animation.AnimatorListenerAdapter
import android.animation.ValueAnimator
import java.nio.ByteBuffer

internal const val CANVAS_REVEALS = true

// The final delta tail belongs to this publication only. Apply it after all surfaces sync.
internal fun SceneState.applyReveals(view: ExactCanvasView?) = presentReveals(this, view)

open class CanvasRevealState : ScrollSnapHost() {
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

    internal fun cancelReveals(view: ExactCanvasView) {
        if (surface === view) stop()
    }

    // A newer authored offset owns only its axis, even when it clamps to the current value.
    internal fun retireRevealAxes(owner: Int, x: Boolean, y: Boolean) {
        val motion = running[owner] ?: return
        if (x) motion.moveX = false
        if (y) motion.moveY = false
        if (!motion.moveX && !motion.moveY) motion.animator.cancel()
    }

    internal fun retireReveals(ids: Set<Int>) {
        if (running.isEmpty()) return
        for ((owner, motion) in running.toList()) {
            if (owner in ids || motion.target in ids) motion.animator.cancel()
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
        for (request in batch) {
            request.visit(scene, view.renderRootOverride) { node, step ->
                running[node.id]?.animator?.cancel()
                if (node.scrollX != step.nextX || node.scrollY != step.nextY) {
                    if (request.smooth && ValueAnimator.areAnimatorsEnabled() && view.isAnnouncementSurfaceActive()) {
                        animate(scene, view, request, node, step)
                    } else {
                        view.applyScroll(node, step, true)
                    }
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
                running.remove(id)
                if (running.isEmpty()) surface = null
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
        animation.start()
    }
}

internal class ElementReveal(
    val target: Int, private val generation: Int, private val mode: Int,
    private val top: Float, private val bottom: Float,
) {
    val smooth get() = mode and 16 != 0

    fun live(scene: SceneState, root: Int, owner: Int): Boolean {
        if (!isCanvasTargetLive(scene, target, generation, root)) return false
        var id = target
        while (id != 0 && id != root) {
            id = scene.nodes.getValue(id).parentId
            if (id == owner) return true
        }
        return false
    }

    fun visit(scene: SceneState, root: Int, move: (SceneNode, ExactCanvasView.ScrollStepResult) -> Unit) {
        if (!isCanvasTargetLive(scene, target, generation, root)) return
        var node = scene.nodes.getValue(target)
        val width = node.width
        val height = (node.height + top + bottom).coerceAtLeast(0f)
        var x = 0f
        var y = -top
        while (node.id != root && node.parentId != 0) {
            x += node.x + scene.transforms.dx(node) + (scene.columnOf(node.id)?.colX ?: 0f)
            y += node.y + scene.transforms.dy(node)
            node = scene.nodes.getValue(node.parentId)
            if (node.isScrollable) {
                val left = offset(node.scrollX, node.width, node.maxScrollX, x, width, mode shr 2 and 3)
                val up = offset(node.scrollY, node.height, node.maxScrollY, y, height, mode and 3)
                move(node, ExactCanvasView.ScrollStepResult(left, up))
                // In the outer port the target will be at the inner port's destination.
                x -= left
                y -= up
            }
        }
    }

    private fun offset(current: Float, port: Float, limit: Float, start: Float, size: Float, align: Int): Float {
        val end = start + size - port
        val next = when (align) {
            0 -> start
            1 -> (start + end) / 2f
            2 -> end
            else -> {
                val before = start < current
                if (before == (end > current)) return current
                if (before == (size <= port)) start else end
            }
        }
        return next.coerceIn(0f, limit)
    }
}
