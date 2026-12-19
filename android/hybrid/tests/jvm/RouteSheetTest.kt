package exact.android

import exact.android.ExactDialogHost.DialogSpec

internal fun verifyRouteSheetWire(name: String, scene: SceneState, visit: Long, node: Int) {
    val specs = HashMap<Int, DialogSpec>()
    val order = ArrayList<Int>()
    projectRouteSheets(scene, specs, order)
    when (name) {
        "modal-over-home", "modal-over-detail", "nested-modal" -> {
            check(order.size == if (name == "nested-modal") 2 else 1)
            check(order.last() == node && specs.getValue(node).visit == visit)
            check(scene.nodes.getValue(node).isDialogRoot && scene.backTopVisit() < 0L)
            check(scene.nodes.values.count { it.sheetLayer == -1 } == 1)
        }
        else -> check(order.isEmpty())
    }
}

private fun verifySheetExitLease() {
    val events = ArrayList<String>()
    fun lease() = SheetExitLease { events.add("release") }
    val detached = lease()
    check(!detached.publish(true))
    check(!detached.hold { events.add("late") })
    check(events == listOf("release"))

    for (valid in listOf(false, true)) {
        events.clear()
        val exit = lease()
        check(exit.hold { events.add("dismiss") })
        check(!exit.hold { events.add("another window") })
        check(exit.publish(valid) == valid)
        check(!exit.publish(true))
        if (valid) check(events.isEmpty())
        else check(events == listOf("release", "dismiss"))
        exit.finish()
        exit.finish()
        check(events == listOf("release", "dismiss"))
        check(!exit.publish(true))
    }

    events.clear()
    lateinit var paused: SheetExitLease
    paused = SheetExitLease {
        events.add("release")
        paused.finish()
    }
    check(paused.hold { events.add("dismiss") })
    paused.finish()
    check(!paused.publish(true))
    check(events == listOf("release", "dismiss"))
}

internal fun verifyRouteSheetProjection() {
    verifySheetExitLease()
    val theme = ExactThemeState()
    check(theme.sheetSurfaceArgb(false, true) == 0xFFF7F2FA.toInt())
    check(theme.sheetSurfaceArgb(true, true) == 0xFF1D1B20.toInt())
    val scene = SceneState()
    val alert = DialogSpec(99, 1, 0, false, 2, true, "Sign out?", "", emptyList())
    val specs = hashMapOf(99 to alert)
    val order = arrayListOf(99)
    fun page(visit: Long, group: Int, ordinal: Int, type: Int) =
        SceneEntry(visit, visit.toInt() + 10, 1, 0f, 0f, ordinal, group, 0, type, true, false, false)
    fun apply(vararg entries: SceneEntry) {
        scene.entries.clear()
        scene.entryByNode.clear()
        for (n in scene.nodes.values) n.sheetLayer = 0
        for (e in entries) {
            scene.entries.add(e)
            scene.entryByNode[e.nodeId] = e
            val n = scene.nodes.getOrPut(e.nodeId) { SceneNode(e.nodeId) }
            n.flags = if (e == entries.last()) 0 else FLAG_COVERED
        }
        projectRouteSheets(scene, specs, order)
        check(order.last() == 99 && specs.getValue(99) === alert)
    }
    val home = page(0, 0, 0, 0)
    val settings = page(1, 2, 0, PRESENTATION_SHEET).copy(isBackTop = true, backGuarded = true)
    val confirm = page(2, 2, 1, 0).copy(isBackTop = true)
    val viewer = page(3, 4, 0, 2).copy(isBackTop = true)
    val obsolete = page(4, 0, 1, 0).copy(selected = false)
    apply(home, obsolete, settings)
    check(order == listOf(11, 99))
    val first = specs.getValue(11)
    check(first.guarded && first.closedby == 2 && first.visit == 1L)
    val landing = checkNotNull(scene.sheetLanding(first, -1L))
    check(landing.visits.single().visit == 0L)
    check(scene.sheetLanding(first, 1L) == null)
    check(scene.sheetLanding(first, 0L) == null)
    apply(home)
    check(scene.sheetExitLive(landing))
    apply(home.copy(outlet = 3))
    check(!scene.sheetExitLive(landing))
    apply(home, settings)
    val lower = scene.nodes.getValue(10)
    lower.parentId = 90
    scene.nodes[90] = SceneNode(90)
    val parent = checkNotNull(scene.sheetLanding(first, -1L))
    apply(home)
    check(scene.sheetExitLive(parent))
    scene.nodes.getValue(90).inputToken = null
    check(!scene.sheetExitLive(parent))
    lower.parentId = 0
    lower.inputToken = null
    apply(home, settings)
    check(scene.sheetLanding(first, -1L) != landing)
    check(scene.nodes.getValue(10).let { it.isCovered && !it.coveredForPaint })
    check(scene.nodes.getValue(14).coveredForPaint)
    apply(home, settings)
    check(specs.getValue(11).mount === first.mount)
    scene.nodes.getValue(11).inputToken = null
    apply(home.copy(displayNone = true), settings)
    check(specs.getValue(11).mount !== first.mount && scene.nodes.getValue(10).coveredForPaint)
    apply(home, settings.copy(isBackTop = false), confirm)
    check(order == listOf(12, 99))
    check(scene.sheetLanding(specs.getValue(12), 1L) == null)
    check(specs.getValue(12).let { it.rootVisit == 1L && it.visit == 2L && it.closedby == 1 })
    check(scene.nodes.getValue(11).coveredForPaint)
    apply(home, settings.copy(isBackTop = false))
    check(specs.getValue(11).closedby == 0)
    apply(settings.copy(visit = 0, modalGroup = 1))
    check(specs.getValue(11).routed)
    apply(home, settings.copy(isBackTop = false), viewer)
    check(order == listOf(99) && scene.backTopVisit() == 3L && !scene.nodes.getValue(13).isDialogRoot)
    apply(home)
    check(order == listOf(99) && specs.size == 1)

    val density = 2.625f
    val available = 2400 - 136
    val medium = sheetStops("medium,large", available, 63, 680, density)
    check(medium == listOf(1195, 2264))
    check(sheetStops("medium, large", available, 63, 680, density) == medium)
    check(sheetStops("medium large", available, 63, 680, density) == medium)
    check(sheetStops("50%,large", available, 63, 680, density) == medium)
    check(sheetStops("389,large", available, 63, 680, density) == listOf(1084, 2264))
    check(sheetStops("fit-content,large", available, 63, 680, density) == listOf(680, 2264))
    check(sheetStops("fit-content,large", 600, 0, 680, density) == listOf(600))
    check(sheetStops("50%,fit-content", available, 63, 900, density) == listOf(900))
    check(sheetStops("medium fit-content  ", available, 63, 1196, density) == listOf(1196))
    check(sheetStops("50%,fit-content", available, 63, 1500, density) == listOf(1195, 1500))
    check(sheetStops("25% 50% fit-content", available, 63, 900, density) == listOf(629, 900))
    check(sheetStops("medium fit-content", 600, 0, 680, density) == listOf(300, 600))
    check(sheetStops("", available, 63, 680, density) == listOf(2264))
    check(sheetDestination(medium, 2200f, 1400f, density) == 0)
    check(sheetDestination(medium, 1200f, -1400f, density) == 1)
    check(sheetDestination(medium, 1190f, 1400f, density) == -1)
    check(sheetDestination(medium, 597.5f, 0f, density) == 0)
    check(sheetDestination(medium, 597f, 0f, density) == -1)
}
