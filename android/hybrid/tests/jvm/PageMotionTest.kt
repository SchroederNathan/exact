package exact.android

import kotlin.math.abs

/** Host regressions exercise the published scene, the displayed pose and real hit testing. */
internal object PageMotionTest {
    fun run() {
        stackChanges()
        guardRails()
        timing()
        departureRipple()
        displayedHit()
        backOwnership()
        hiddenPreview()
    }

    private fun SceneState.mount(id: Int, parent: Int, type: Int = KIND_BOX) = SceneNode(id).also {
        it.generation = 1
        it.parentId = parent
        it.kind = type
        it.width = 400f
        it.height = 800f
        nodes[id] = it
    }

    private fun scene() = SceneState().apply {
        generation = 5
        roots = intArrayOf(1)
        mount(1, 0)
        mount(2, 1)
        mount(3, 1)
        mount(4, 1)
        // Common native header control and an independent host module.
        mount(5, 3, KIND_NATIVE_VIEW).apply { width = 48f; height = 48f }
        mount(6, 1, KIND_NATIVE_VIEW).apply { width = 1f; height = 1f }
        nodes.getValue(3).children = intArrayOf(5)
        publish(2)
    }

    private fun SceneState.publish(vararg pageIds: Int) {
        nodes.getValue(1).children = pageIds + 6
        entries.clear()
        entryByNode.clear()
        for ((order, id) in pageIds.withIndex()) {
            val covered = order < pageIds.lastIndex
            val page = nodes.getValue(id)
            page.flags = if (covered) FLAG_COVERED else 0
            page.inert = covered
            val row = SceneEntry(
                visit = if (id == 3) 0L else id.toLong(),
                nodeId = id, outlet = 1, colX = 0f, colW = 0f, order = order,
                modalGroup = 0, column = 0, presentation = 0, selected = true,
                backGuarded = false, isPlaceholder = false, isBackTop = !covered && order > 0,
                isBackIncoming = order == pageIds.lastIndex - 1,
            )
            entries.add(row)
            entryByNode[id] = row
        }
    }

    private fun stackChanges() = with(scene()) {
        val home = checkNotNull(pageStack())
        check(backTopVisit() == -1L)
        publish(2, 3)
        check(backTopVisit() == 0L)
        val detail = checkNotNull(pageStack())
        check(home.directionTo(detail) == 1)
        check(detail.directionTo(home) == -1)
        entries.reverse()
        check(detail == pageStack())
        publish(2, 3, 4)
        val nested = checkNotNull(pageStack())
        check(detail.directionTo(nested) == 1 && nested.directionTo(detail) == -1)
        check(home.directionTo(nested) == 0 && nested.directionTo(home) == 0)
        check(detail.directionTo(detail) == 0)
        publish(2, 4)
        check(detail.directionTo(checkNotNull(pageStack())) == 0)
        publish(3, 4)
        check(home.directionTo(checkNotNull(pageStack())) == 0)
        publish(2, 3)
        nodes.getValue(2).inputToken = null
        check(home.directionTo(checkNotNull(pageStack())) == 0)
        check(home.directionTo(detail.copy(generation = 6)) == 0)
        check(home.directionTo(detail.copy(outlet = 9)) == 0)
        check(home.directionTo(detail.copy(parentMount = Any())) == 0)
        check(home.directionTo(detail.copy(box = detail.box.copy(width = 320f))) == 0)
    }

    private fun guardRails() = with(scene()) {
        publish(2, 3)
        val top = entries.last()
        for (blocked in listOf(
            top.copy(presentation = 1), top.copy(presentation = 2), top.copy(modalGroup = 1),
            top.copy(column = 1), top.copy(colW = 200f), top.copy(isPlaceholder = true),
            top.copy(displayNone = true), top.copy(isBackTop = false), top.copy(order = 0),
            top.copy(nodeId = 2), top.copy(nodeId = 99), top.copy(visit = 2L),
        )) {
            entries[1] = blocked
            check(pageStack() == null) { "Blocked entry was accepted $blocked" }
        }
        entries[1] = top.copy(backGuarded = true)
        // A guard still decides whether a pop commits. The committed scene can animate.
        check(pageStack() != null)
        val detail = nodes.getValue(3)
        detail.flags = FLAG_DIALOG_ROOT
        check(pageStack() == null)
        detail.flags = 0
        detail.inert = true
        check(pageStack() == null)
        detail.inert = false
        detail.opacity = 0.5f
        check(pageStack() == null)
        detail.opacity = 1f
        nodes.getValue(2).flags = 0
        check(pageStack() == null)
        nodes.getValue(2).flags = FLAG_COVERED
        mount(7, 1, KIND_FIELD)
        editableIds.add(7)
        check(pageStack() != null)
        nodes.getValue(7).parentId = 3
        check(pageStack() == null)
    }

    private fun near(actual: Float, expected: Float) {
        check(abs(actual - expected) < 0.0001f) { "Expected $expected, got $actual" }
    }

    private fun departureRipple() {
        val wave = MaterialRipple(1000L, 120f, 45f, 0xff102030.toInt(), 2f)
        wave.release(1000L)
        fun layer(side: Int) = android.graphics.RenderNode("test").apply {
            setPosition(0, 0, side, side)
            beginRecording(side, side)
            endRecording()
        }
        val departure = PageDeparture(checkNotNull(scene().pageStack()), 0L, layer(600))
        val ripple = DepartureRipple(layer(90), wave, 600f, 90f)
        departure.ripple = ripple
        ripple.sample(1075L)
        val early = ripple.layer.scaleX
        val initial = ripple.layer.translationX
        check(early in 1.04f..1.08f && initial in 89f..91f)
        near(ripple.layer.translationY, 0f)
        near(ripple.layer.scaleY, early)
        check(ripple.layer.alpha in 0.31f..0.34f)
        ripple.sample(1110L)
        check(ripple.layer.scaleX > early && ripple.layer.translationX > initial)
        check(ripple.layer.alpha > 0.5f)
        departure.discard()
        check(departure.ripple == null && !ripple.layer.hasDisplayList() && !departure.picture.hasDisplayList())
    }

    private fun timing() {
        val forward = PagePose(1, false)
        near(forward.arrival.tx, 30f)
        near(forward.departureAlpha, 1f)
        check(forward.sample(52L))
        near(forward.departureX, -12.805701f)
        near(forward.departureAlpha, 53f / 105f)
        near(forward.arrival.opacity, 0f)
        check(forward.sample(105L))
        near(forward.departureAlpha, 0f)
        near(forward.arrival.opacity, 0f)
        near(forward.arrival.tx, 7.457567f)
        check(forward.sample(150L))
        near(forward.arrival.tx, 3.664992f)
        near(forward.arrival.opacity, 45f / 195f)
        val interrupted = PagePose(-1, false)
        near(interrupted.departureX, 0f)
        near(interrupted.departureAlpha, 1f)
        near(interrupted.arrival.tx, -30f)
        val rtlPush = PagePose(1, true)
        val rtlPop = PagePose(-1, true)
        for (ms in 0L..300L) {
            check(forward.sample(ms) == (ms < 300L))
            interrupted.sample(ms)
            rtlPush.sample(ms)
            rtlPop.sample(ms)
            near(forward.arrival.tx, -interrupted.arrival.tx)
            near(rtlPush.departureX, interrupted.departureX)
            near(rtlPop.arrival.tx, forward.arrival.tx)
            check(forward.arrival.opacity * forward.departureAlpha == 0f)
        }
        check(!forward.sample(500L))
        near(forward.arrival.tx, 0f)
        near(forward.arrival.opacity, 1f)
    }

    private fun displayedHit() = with(scene()) {
        publish(2, 3)
        mount(7, 3).apply { flags = FLAG_PRESSABLE; x = 50f; width = 20f; height = 32f }
        nodes.getValue(3).children = intArrayOf(5, 7)
        trackNativeViews = true
        val pose = PagePose(1, false)
        fun hit(x: Float) = hitTestScene(this, 0, { if (it == 3) pose.arrival else null }, x, 12f)
        check(hit(58f).pressableId == 0 && hit(38f).nativeViewId == 0)
        pose.sample(106L)
        check(hit(56f).pressableId == 0 && hit(76f).pressableId == 7)
        check(hit(51f).nativeViewId == 5)
        pose.sample(300L)
        check(hit(56f).pressableId == 7 && hit(76f).pressableId == 0)
        check(hit(51f).nativeViewId == 0)
        check(ExactPredictiveBack.collectPreviewBypassIds(this, 3, intArrayOf()).toSet() == setOf(1, 3))
        nodes.getValue(1).y = 24f
        val stack = checkNotNull(pageStack())
        check(!stack.containsContact(this, 3f, 99f, 71f))
        check(stack.containsContact(this, 3f, 99f, 72f))
        check(!stack.containsContact(this, 3f, 1200f, 72f))
    }

    private fun hiddenPreview() = with(scene()) {
        for (edge in listOf(0, 1, 2)) {
            publish(2, 3)
            val back = PredictiveBackController()
            check(back.onStarted(this, edge, 60f, false, false))
            back.suppressVisualPreviewKeepSwipe(atStart = true)
            check(back.ownsPageMotion && back.hiddenExitSign(0L) == 0)
            check(back.onInvoked() > 0L && back.lastInvokedExpectedVisit == 0L)
            val sign = if (edge == 1) -1 else 1
            check(back.hiddenExitSign(0L) == sign && back.hiddenExitSign(2L) == 0)
            val pose = PagePose(-1, false, sign * 40f)
            near(pose.arrival.opacity, 1f)
            check(pose.sample(52L))
            near(pose.departureX, sign * 17.074268f)
            near(pose.departureAlpha, 53f / 105f)
            near(pose.arrival.tx, 0f)
            near(pose.arrival.opacity, 1f)
            check(!pose.sample(105L))
            near(pose.departureAlpha, 0f)
            publish(2)
            back.onSceneUpdated(this, false)
            check(!back.ownsPageMotion && back.hiddenExitSign(0L) == 0)
        }
        publish(2, 3)
        val cancelled = PredictiveBackController()
        check(cancelled.onStarted(this, 0, 60f, false, false))
        cancelled.suppressVisualPreviewKeepSwipe(atStart = true)
        check(!cancelled.onCancelled(11L))
        check(cancelled.onInvoked() > 0L && cancelled.hiddenExitSign(0L) == 0)
        val changed = PredictiveBackController()
        check(changed.onStarted(this, 0, 60f, false, false))
        changed.suppressVisualPreviewKeepSwipe(atStart = true)
        publish(2, 3, 4)
        changed.onSceneUpdated(this, false)
        check(changed.onInvoked() == 0L && changed.hiddenExitSign(0L) == 0)
    }

    private fun backOwnership() = with(scene()) {
        publish(2, 3)
        val direct = PredictiveBackController()
        check(direct.onInvoked() > 0L && !direct.ownsPageMotion)
        for (blocked in listOf(false, true)) {
            val back = PredictiveBackController()
            check(back.onStarted(this, 0, 60f, false, false, blocked) == !blocked)
            check(back.ownsPageMotion)
            check(back.onInvoked() > 0L && back.ownsPageMotion)
            check(back.lastInvokedExpectedVisit == 0L)
            back.resetImmediate(clearGestureFence = true)
            check(!back.ownsPageMotion)
        }
        val reduced = PredictiveBackController()
        check(!reduced.onStarted(this, 0, 60f, true, false))
        check(reduced.ownsPageMotion)
        check(reduced.onInvoked() > 0L && reduced.ownsPageMotion)
    }
}
