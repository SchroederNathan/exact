package exact.android

import android.os.SystemClock
import android.view.View

// The canvas view's part of a predictive back gesture. Its state stays in the view.

private fun ExactCanvasView.ensurePredictiveBack(): PredictiveBackController =
    predictiveBack ?: PredictiveBackController().also {
        predictiveBack = it
        scene.beforeRemovals = ::keepLeavingPage
    }

internal fun ExactCanvasView.ensurePbRender(): ExactPredictiveBackRenderer =
    pbRender ?: ExactPredictiveBackRenderer(density) {
        val pb = predictiveBack
        if (!isAttachedToWindow || pb == null) {
            cancelPredictiveBackImmediate(clearGestureFence = true)
            return@ExactPredictiveBackRenderer
        }
        val more = pb.stepAnimation(SystemClock.uptimeMillis())
        if (!more) pbRender?.discardExitSnapshot()
        notifyPredictiveBackTransform()
        invalidate()
        if (more) pbRender?.stepRunnable?.let { postOnAnimation(it) }
    }.also { pbRender = it }

internal fun ExactCanvasView.notifyPredictiveBackTransform() {
    if (!ExactPredictiveBack.ENABLED) return
    val listener = onPredictiveBackTransformChanged ?: return
    val pb = predictiveBack
    val outId = if (renderRootOverride == 0 && pb != null && pb.isActive) pb.outgoingNodeId else 0
    val frame = if (outId != 0) currentPredictiveBackFrame() else null
    if (frame == null) return listener(null, 0, 0f, 0f)
    val origin = ExactPredictiveBack.absOriginPx(scene, outId, density)
    listener(frame, outId, ExactPredictiveBack.unpackOriginX(origin), ExactPredictiveBack.unpackOriginY(origin))
}

/** Where the page shows that a Back gesture let go: its scale, and the offset that places it, in dp. */
internal fun ExactCanvasView.heldPage(): FloatArray? {
    val pb = predictiveBack
    if (pb == null || pb.phase != ExactPredictiveBack.Phase.COMMITTING) return null
    val frame = currentPredictiveBackFrame() ?: return null
    val origin = ExactPredictiveBack.absOriginPx(scene, pb.outgoingNodeId, density)
    val rest = 1f - frame.outgoingScale
    return floatArrayOf(
        frame.outgoingScale,
        ((ExactPredictiveBack.unpackOriginX(origin) + frame.pivotXPx) * rest + frame.outgoingTxPx) / density,
        ((ExactPredictiveBack.unpackOriginY(origin) + frame.pivotYPx) * rest + frame.outgoingTyPx) / density,
    )
}

/** End the preview, because a shared element carries the gesture on. */
internal fun ExactCanvasView.letGoOfPage() {
    predictiveBack?.suppressVisualPreviewKeepSwipe()
    pbRender?.discardExitSnapshot()
}

internal fun ExactCanvasView.outgoingHasRenderConflict(pb: PredictiveBackController): Boolean {
    val outId = pb.outgoingNodeId
    if (outId == 0 || scene.nodes[outId] == null) return false
    if (nodeHasRenderOverlay(outId) ||
        ((EXACT_NATIVE_VIEWS_ENABLED || WEB_FRAMES) && pb.anyIncomingMatches(this::nodeHasRenderOverlay))
    ) {
        return true
    }
    return hasTransform(outId)
}

private fun ExactCanvasView.hasTransform(id: Int): Boolean {
    val gt = gestures.transformFor(id)
    return gt != null && (gt.hasNonIdentity() || !gt.heightOverride.isNaN())
}

private fun ExactCanvasView.clearCommitSafetyTimer() {
    commitSafetyRunnable?.let { removeCallbacks(it) }
    commitSafetyToken = 0L
}

private fun ExactCanvasView.scheduleCommitSafetyTimer(token: Long) {
    commitSafetyRunnable?.let { removeCallbacks(it) }
    commitSafetyToken = token
    val r = commitSafetyRunnable ?: Runnable {
        val pb = predictiveBack
        if (pb != null && pb.onCommitTimeout(commitSafetyToken)) {
            commitSafetyToken = 0L
            pbRender?.discardExitSnapshot()
            swallowingTouchForPredictiveBack = false
            notifyPredictiveBackTransform()
            invalidate()
        }
    }.also { commitSafetyRunnable = it }
    postDelayed(r, ExactPredictiveBack.COMMIT_SAFETY_TIMEOUT_MS)
}

internal fun ExactCanvasView.onPredictiveBackStarted(swipeEdge: Int, touchYPx: Float, hasOpenDialog: Boolean) {
    if (!ExactPredictiveBack.ENABLED) return
    val pb = ensurePredictiveBack()
    val wasActive = pb.isActive
    pbRender?.stepRunnable?.let { removeCallbacks(it) }
    if (pb.phase != ExactPredictiveBack.Phase.COMMITTING) {
        pbRender?.discardExitSnapshot()
    }
    val started = pb.onStarted(scene, swipeEdge, touchYPx, ExactPredictiveBack.isReducedMotion(), hasOpenDialog)
    if (wheeling && pb.inProgress) stopScroll()
    if (started) {
        if (SHARED_ELEMENTS) scene.shared.land(scene)
        if (outgoingHasRenderConflict(pb)) {
            if (LAYOUT_PANS) gestures.cancelLayoutPan(downHit)
            pb.suppressVisualPreviewKeepSwipe()
        } else {
            ensurePbRender()
            cancelActiveInteractionForPredictiveBack()
        }
    }
    if (wasActive || pb.isActive) {
        notifyPredictiveBackTransform()
        invalidate()
    }
}

internal fun ExactCanvasView.onPredictiveBackProgressed(progress: Float, swipeEdge: Int, touchYPx: Float) {
    if (!ExactPredictiveBack.ENABLED) return
    val pb = predictiveBack ?: return
    if (pb.onProgressed(progress, swipeEdge, touchYPx)) {
        if (outgoingHasRenderConflict(pb)) {
            pb.suppressVisualPreviewKeepSwipe()
            pbRender?.discardExitSnapshot()
        }
        notifyPredictiveBackTransform()
        invalidate()
    }
}

internal fun ExactCanvasView.onPredictiveBackCancelled() {
    if (!ExactPredictiveBack.ENABLED) return
    val pb = predictiveBack ?: return
    val wasActive = pb.isActive || (STATUS_BAR_STYLE && pb.inProgress)
    pbRender?.stepRunnable?.let { removeCallbacks(it) }
    if (pb.onCancelled(SystemClock.uptimeMillis())) {
        postOnAnimation(ensurePbRender().stepRunnable)
    } else if (pb.phase != ExactPredictiveBack.Phase.COMMITTING) {
        pbRender?.discardExitSnapshot()
    }
    if (wasActive || pb.isActive) {
        notifyPredictiveBackTransform()
        invalidate()
    }
}

internal fun ExactCanvasView.onPredictiveBackInvoked(): Long {
    if (!ExactPredictiveBack.ENABLED) return -1L
    pbRender?.stepRunnable?.let { removeCallbacks(it) }
    val pb = ensurePredictiveBack()
    val token = pb.onInvoked()
    if (pb.phase == ExactPredictiveBack.Phase.COMMITTING) {
        if (wheeling) stopScroll()
        if (token > 0L) scheduleCommitSafetyTimer(token)
        if (!pb.isActive) pbRender?.discardExitSnapshot()
    } else if (!pb.isActive) {
        clearCommitSafetyTimer()
        pbRender?.discardExitSnapshot()
    }
    notifyPredictiveBackTransform()
    invalidate()
    return token
}

internal fun ExactCanvasView.lastPredictiveBackExpectedVisit(): Long =
    if (ExactPredictiveBack.ENABLED) {
        predictiveBack?.lastInvokedExpectedVisit ?: ExactPredictiveBack.UNSET_VISIT
    } else {
        ExactPredictiveBack.UNSET_VISIT
    }

private fun ExactCanvasView.movesPages() =
    isShown && windowVisibility == View.VISIBLE && isHardwareAccelerated && !ExactPredictiveBack.isReducedMotion()

/** A change is about to remove these nodes. Keep how the top page looks if it is one of them and slides away. */
internal fun ExactCanvasView.keepLeavingPage(removed: IntArray) {
    if (!ExactPredictiveBack.ENABLED || removed.isEmpty() || !movesPages()) return
    val pb = predictiveBack ?: return
    val page = pb.leavingPage(scene, removed, density) ?: return
    // The picture has neither the turn nor the offset of the page.
    if (scene.transforms.hasTransform(page.id) || hasTransform(page.id)) return pb.forgetLeavingPage()
    val width = page.shownWidth * density
    val height = page.shownHeight * density
    ensurePbRender().recordLeaving(width, height) {
        drawNodeBody(it, page, width, height, childrenCanCache = true, suppressVideoPunch = true)
    }
}

internal fun ExactCanvasView.onPredictiveBackSceneUpdated(hasOpenDialog: Boolean) {
    if (!ExactPredictiveBack.ENABLED) return
    val pb = ensurePredictiveBack()
    val transitioned = pb.onSceneUpdated(scene, hasOpenDialog, SystemClock.uptimeMillis(), previewConflictCheck())
    if (pb.phase != ExactPredictiveBack.Phase.COMMITTING) {
        clearCommitSafetyTimer()
    }
    if (pb.phase == ExactPredictiveBack.Phase.SETTLING_COMMIT) {
        val r = ensurePbRender().stepRunnable
        removeCallbacks(r)
        postOnAnimation(r)
    } else if (transitioned) {
        pbRender?.stepRunnable?.let { removeCallbacks(it) }
        pbRender?.discardExitSnapshot()
    } else if (pb.isActive && outgoingHasRenderConflict(pb)) {
        pbRender?.stepRunnable?.let { removeCallbacks(it) }
        pbRender?.discardExitSnapshot()
        pb.suppressVisualPreviewKeepSwipe()
    }
    val still = hasOpenDialog || MOTION_TRANSACTION && scene.still || SHARED_ELEMENTS && scene.shared.flying || !movesPages()
    if (pb.onPagesChanged(scene, still, density, width.toFloat(), height.toFloat(), SystemClock.uptimeMillis())) {
        clearCommitSafetyTimer()
        if (outgoingHasRenderConflict(pb)) {
            pb.suppressVisualPreviewKeepSwipe()
        } else {
            if (pressedId != 0 || draggingScroll) cancelActiveInteractionForPredictiveBack()
            postOnAnimation(ensurePbRender().stepRunnable)
        }
    }
    pbRender?.settleLeaving(pb.sliding && pb.outgoingNodeId == 0)
    notifyPredictiveBackTransform()
}

internal fun ExactCanvasView.onPredictiveBackCommitSettled(token: Long, hasOpenDialog: Boolean) {
    if (!ExactPredictiveBack.ENABLED) return
    val pb = predictiveBack ?: return
    val needsAnim = pb.onCommitSettled(token, scene, hasOpenDialog, SystemClock.uptimeMillis(), previewConflictCheck())
    if (pb.phase != ExactPredictiveBack.Phase.COMMITTING) {
        clearCommitSafetyTimer()
    }
    if (needsAnim) {
        val r = ensurePbRender().stepRunnable
        removeCallbacks(r)
        postOnAnimation(r)
    } else if (!pb.isActive) {
        pbRender?.discardExitSnapshot()
    }
    notifyPredictiveBackTransform()
    invalidate()
}

internal fun ExactCanvasView.onPredictiveBackCallbackUnregistered() {
    if (!ExactPredictiveBack.ENABLED) return
    val pb = predictiveBack ?: return
    val wasActive = pb.isActive || (STATUS_BAR_STYLE && pb.inProgress)
    pb.onCallbackUnregistered()
    if (!pb.isActive) {
        clearCommitSafetyTimer()
        pbRender?.stepRunnable?.let { removeCallbacks(it) }
        pbRender?.discardExitSnapshot()
        swallowingTouchForPredictiveBack = false
        if (wasActive) {
            notifyPredictiveBackTransform()
            invalidate()
        }
    }
}

internal fun ExactCanvasView.cancelPredictiveBackImmediate(clearGestureFence: Boolean = false) {
    if (!ExactPredictiveBack.ENABLED) return
    clearCommitSafetyTimer()
    pbRender?.stepRunnable?.let { removeCallbacks(it) }
    // Also a page kept for a change that then failed.
    pbRender?.settleLeaving(false)
    pbRender?.discardExitSnapshot()
    swallowingTouchForPredictiveBack = false
    val pb = predictiveBack ?: return
    val wasActive = pb.isActive || (STATUS_BAR_STYLE && pb.inProgress)
    pb.resetImmediate(clearGestureFence)
    if (wasActive) {
        notifyPredictiveBackTransform()
        invalidate()
    }
}
