package exact.android

internal fun testLayoutPan(pan: Int, release: Int, cancel: Int) {
    val scene = SceneState().apply { roots = intArrayOf(1) }
    fun motion(policy: Int) = CanvasMotion(0, 0, policy, 0f, 0f, 1f, null)
    fun node(id: Int, parent: Int) = SceneNode(id).apply {
        generation = 1
        width = 200f
        height = 200f
        parentId = parent
        scene.nodes[id] = this
        scene.nodes[parent]?.children = intArrayOf(id)
    }
    val sheet = node(1, 0).apply { motion = motion(12) }
    val list = node(2, 1).apply {
        flags = FLAG_SCROLLS
        contentHeight = 400f
        contentWidth = 400f
    }
    val chart = node(3, 2).apply { motion = motion(31) }
    fun hit() = hitTestScene(scene, 0, { null }, 40f, 40f)
    fun target(x: Float, y: Float) = hit().choosePan(scene, 0, x, y)

    val control = node(4, chart.id).apply { kind = KIND_NATIVE_VIEW }
    check(hasLayoutPan(scene, control.id, 0, 30f, 2f))
    check(!hasLayoutPan(scene, control.id, 0, 2f, -30f))
    check(!hasLayoutPan(scene, control.id, control.id, 30f, 2f))
    chart.children = SceneNode.EMPTY_INTS
    scene.nodes.remove(control.id)

    val horizontal = checkNotNull(target(30f, 2f))
    check(horizontal.id == chart.id && hit().choose(scene, 30f, 2f).nodeId == 0)
    check(target(2f, -30f) == null && hit().choose(scene, 2f, 30f).nodeId == list.id)
    list.scrollY = 10f
    check(target(2f, 30f) == null)
    list.scrollY = 0f
    val downward = checkNotNull(target(2f, 30f))
    check(downward.id == sheet.id)

    val events = ArrayList<Triple<Int, Int, String>>()
    fun begin(t: PanTarget) = LayoutPan(t, scene, 0, 2f, 10f, 20f) { id, kind, payload ->
        events.add(Triple(id, kind, payload))
    }
    val drag = begin(horizontal)
    drag.move(70f, 24f)
    chart.x = 8f
    scene.revision++
    drag.move(70f, 24f)
    drag.release(65f, 28f, -1300f, 32f)
    drag.cancel()
    check(events == listOf(
        Triple(3, pan, "30.0,2.0"), Triple(3, pan, "-2.5,2.0"), Triple(3, release, "-650.0,16.0"),
    ))
    events.clear()
    val interrupted = begin(horizontal)
    interrupted.move(60f, 20f)
    interrupted.cancel()
    interrupted.cancel()
    begin(downward).cancel()
    check(events == listOf(Triple(3, pan, "25.0,0.0"), Triple(3, cancel, ""), Triple(1, release, "0,0")))

    events.clear()
    val fading = begin(horizontal)
    fading.move(50f, 20f)
    chart.opacity = 0f
    fading.refresh()
    check(target(30f, 2f) == null)
    fading.release(50f, 20f, 60f, 0f)
    check(events == listOf(Triple(3, pan, "20.0,0.0"), Triple(3, release, "30.0,0.0")))
    chart.opacity = 1f

    events.clear()
    val covered = begin(horizontal)
    covered.move(50f, 20f)
    sheet.flags = FLAG_COVERED
    covered.refresh()
    covered.release(55f, 20f, 60f, 0f)
    check(events == listOf(Triple(3, pan, "20.0,0.0"), Triple(3, cancel, "")))
    sheet.flags = 0

    for (block in 0..6) {
        events.clear()
        val active = begin(horizontal)
        active.move(50f, 20f)
        when (block) {
            0 -> chart.flags = FLAG_COVERED
            1 -> chart.flags = FLAG_DISABLED
            2 -> chart.inert = true
            3 -> chart.textFlags = 32
            4 -> chart.motion = motion(30)
            5 -> chart.motion = motion(23)
            6 -> chart.motion = motion(15)
        }
        active.refresh()
        active.release(55f, 20f, 80f, 0f)
        val end = if (block == 6) Triple(3, release, "0,0") else Triple(3, cancel, "")
        check(events == listOf(Triple(3, pan, "20.0,0.0"), end)) { "Interruption $block sent $events" }
        chart.flags = 0
        chart.inert = false
        chart.textFlags = 0
        chart.motion = motion(31)
    }

    events.clear()
    val replaced = begin(horizontal)
    chart.mountedAt++
    replaced.release(40f, 20f, 0f, 0f)
    check(events.isEmpty())
    chart.mountedAt--

    events.clear()
    val stale = begin(horizontal)
    chart.generation++
    stale.release(80f, 20f, 300f, 0f)
    check(events.isEmpty())
    chart.motion = null
    check(target(30f, 2f) == null)
    for (policy in listOf(4, 20)) {
        events.clear()
        chart.motion = motion(policy)
        val moving = begin(checkNotNull(target(30f, 2f)))
        moving.move(50f, 20f)
        moving.release(50f, 20f, 80f, 0f)
        moving.cancel()
        check(events == listOf(Triple(3, pan, "20.0,0.0"), Triple(3, release, "40.0,0.0")))
    }
    chart.motion = motion(6)
    check(target(2f, 30f)?.id == chart.id && target(30f, 2f) == null)

    sheet.motion = motion(31)
    list.motion = motion(3)
    list.contentWidth = list.width
    val shelf = node(4, list.id).apply {
        flags = FLAG_SCROLLS
        contentWidth = width * 2f
    }
    check(target(30f, 2f) == null && hit().choose(scene, 30f, 2f).nodeId == shelf.id)
    check(target(2f, 30f) == null && hit().choose(scene, 2f, 30f).nodeId == list.id)
    sheet.motion = motion(12)
    list.motion = null
    for (dx in listOf(-20f, 20f)) {
        check(hit().choose(scene, dx, -20f).nodeId == list.id)
        check(target(dx, -20f) == null) { "The vertical list owns a diagonal tie" }
    }
    list.contentHeight = list.height
    check(target(20f, -20f)?.id == sheet.id) { "A horizontal shelf cannot claim a vertical tie" }
    sheet.motion = motion(31)
    list.motion = motion(3)
    list.contentHeight = 400f
    shelf.contentWidth = shelf.width
    check(target(30f, 2f)?.id == sheet.id)
}
