package exact.android

import android.os.Build
import android.view.accessibility.AccessibilityNodeInfo
import java.nio.ByteBuffer

const val MASK_GEOM = 1 shl 0
const val MASK_PAINT = 1 shl 1
const val MASK_TEXT_STYLE = 1 shl 2
const val MASK_CLIP = 1 shl 3
const val MASK_SCROLL = 1 shl 4
const val MASK_CHILDREN = 1 shl 5
const val MASK_TEXT_STR = 1 shl 6
const val MASK_META_STR = 1 shl 7

internal val SceneNode.textAlign: Int get() = paragraphFlags and 3
internal val SceneNode.noWrap: Boolean get() = singleLine

const val ENTRIES_TAIL_MAGIC = 0x454E5452

// Bitmask flags recorded in `SceneState.axStateChanged` for targeted virtual accessibility
// state-change events when accessibility services are active.
const val AX_CHANGE_EXPANDED = 1 shl 0
const val AX_CHANGE_INVALID = 1 shl 1
const val AX_CHANGE_CHECKED = 1 shl 2
const val AX_CHANGE_STATE = 1 shl 3
const val AX_CHANGE_VALUE = 1 shl 4

// Canonical `exact_scene::Role` wire ordinals (`scene/tables/scene.json`).
const val ROLE_NONE = 0
const val ROLE_TEXT = 1
const val ROLE_HEADING = 2
const val ROLE_BUTTON = 3
const val ROLE_TEXTBOX = 4
const val ROLE_LIST = 5
const val ROLE_IMAGE = 6
const val ROLE_ALERT = 7
const val ROLE_CHECKBOX = 15
const val ROLE_COMBOBOX = 18
const val ROLE_LINK = 39
const val ROLE_LISTBOX = 40
const val ROLE_LOG = 42
const val ROLE_MENU = 47
const val ROLE_MENUITEM = 49
const val ROLE_MENUITEM_CHECKBOX = 50
const val ROLE_MENUITEM_RADIO = 51
const val ROLE_OPTION = 55
const val ROLE_PROGRESSBAR = 57
const val ROLE_RADIO = 58
const val ROLE_SEARCHBOX = 66
const val ROLE_SLIDER = 70
const val ROLE_SPINBUTTON = 71
const val ROLE_STATUS = 72
const val ROLE_SWITCH = 77
const val ROLE_TAB = 78
const val ROLE_TABLIST = 80

const val FIT_FILL = 0
const val FIT_CONTAIN = 1
const val FIT_COVER = 2
const val FIT_NONE = 3
const val FIT_SCALE_DOWN = 4

internal data class FieldStyle(
    val bare: Boolean,
    val top: Float,
    val right: Float,
    val bottom: Float,
    val left: Float,
)

internal val SceneNode.textContentWidth: Float
    get() {
        val edges = fieldStyle ?: return width
        return (width - edges.left - edges.right).coerceAtLeast(0f)
    }

// The normal child array serves draw, hit testing and occlusion. Keep the
// authored sequence for text and accessibility only when the two differ.
internal fun SceneState.readPaintOrder(buf: ByteBuffer, stamp: Long): Boolean {
    if (buf.remaining() < 4 || buf.getInt(buf.position()) != 0x4f5a5845) return false // EXZO
    buf.int
    check(buf.remaining() >= 4) { "Missing stacking count" }
    val count = buf.int
    check(count in 1..buf.remaining() / 12) { "Invalid stacking count" }
    repeat(count) {
        check(buf.remaining() >= 4) { "Missing stacking parent id" }
        val node = checkNotNull(nodes[buf.int]) { "Missing stacking parent" }
        val source = node.children
        check(stamp != 0L && node.lastApplyStamp == stamp && node.childListSupplied && node.sourceOrder == null) {
            "Duplicate or stale stacking parent"
        }
        check(source.size in 2..buf.remaining() / 4) { "Invalid stacking list" }
        val seen = BooleanArray(source.size)
        val paint = IntArray(source.size) {
            val index = buf.int
            check(index in source.indices && !seen[index]) { "Invalid stacking permutation" }
            seen[index] = true
            source[index]
        }
        node.sourceOrder = source
        node.children = paint
        markEnclosingRowDirty(node.id)
    }
    return true
}

internal fun SceneState.readTextStyle(node: SceneNode, buf: ByteBuffer, isNew: Boolean) {
    node.textColor = buf.int
    node.fontSize = buf.float
    node.fontWeight = buf.short.toInt() and 0xFFFF
    node.lineHeight = buf.float
    node.paragraphFlags = buf.get().toInt() and 0xFF
    node.textFlags = buf.get().toInt() and 0xFF
    val previousOpacity = node.modelOpacity
    node.opacity = buf.float
    if (!isNew) layoutMotion.opacity(node, previousOpacity)
    node.objectFit = buf.get().toInt() and 0xFF
    node.fontFamily = buf.short.toInt() and 0xFFFF
    node.maxLines = when {
        node.singleLine -> 1
        node.ellipsize -> buf.int.also { require(it > 1) }
        else -> 0
    }
    node.letterSpacing = if (node.paragraphFlags and 16 != 0) buf.float else 0f
    check(node.letterSpacing.isFinite()) { "non-finite letter spacing" }
}

// Tag 2 is date bounds on a button and insets on a text run.
internal fun SceneState.readFieldMetadata(node: SceneNode, buf: ByteBuffer, mask: Int) {
    if (DATE_PICKERS) {
        removePicker(node.id)
        if (node.kind == KIND_BUTTON && buf.get(buf.position()).toInt() == 2) {
            check(mask and MASK_TEXT_STR != 0)
            buf.get()
            node.hasFieldHints = false
            node.fieldHints = 0
            node.placeholderColor = 0
            node.fieldStyle = null
            readPicker(node, buf)
            return
        }
    }
    node.readFieldMetadata(buf)
}

// Keep geometry out of the IME trait word. A padding change must not restart input.
internal fun SceneNode.readFieldMetadata(buf: ByteBuffer) {
    val tag = buf.get().toInt() and 0xFF
    check(tag == 0 || (tag == 2 && kind == KIND_TEXT) || (tag in 1..7 && tag and 1 != 0)) {
        "unexpected field_hints tag $tag"
    }
    hasFieldHints = tag and 1 != 0
    fieldHints = if (hasFieldHints) buf.int else 0
    placeholderColor = if (hasFieldHints) buf.int else 0
    val bare = tag and 4 != 0
    fieldStyle = when {
        tag and 2 != 0 -> {
            check(buf.remaining() >= 16) { "truncated field insets" }
            fun edge() = buf.float.also { check(it.isFinite() && it >= 0f) { "invalid field inset" } }
            FieldStyle(bare, edge(), edge(), edge(), edge())
        }
        bare -> FieldStyle(true, 0f, 0f, 0f, 0f)
        else -> null
    }
}

internal class SavedScroll(
    val gen: Int,
    val x: Float,
    val y: Float,
)

class ReorderSlotMeta(
    val rowNode: Int,
    val logicalIndex: Int,
    val key: String,
)

class ReorderListMeta(
    val node: Int,
    val listId: String,
    val group: String,
    val totalCount: Int,
    val slots: ArrayList<ReorderSlotMeta> = ArrayList(16),
)

class ReorderHandleMeta(
    val handleNode: Int,
    val rowNode: Int,
    val listNode: Int,
    val disabled: Boolean,
)

data class SceneEntry(
    val visit: Long,
    val nodeId: Int,
    val outlet: Int,
    val colX: Float,
    val colW: Float,
    val order: Int,
    val modalGroup: Int,
    val column: Int,
    val presentation: Int,
    val selected: Boolean,
    val backGuarded: Boolean,
    val isPlaceholder: Boolean,
    val isBackTop: Boolean = false,
    val isBackIncoming: Boolean = false,
    val displayNone: Boolean = false,
)

internal fun accessibilityClassNameOf(node: SceneNode): String = when (node.role) {
    ROLE_BUTTON, ROLE_MENUITEM -> "android.widget.Button"
    ROLE_TEXTBOX, ROLE_SEARCHBOX -> "android.widget.EditText"
    ROLE_CHECKBOX, ROLE_MENUITEM_CHECKBOX -> "android.widget.CheckBox"
    ROLE_SWITCH -> "android.widget.Switch"
    ROLE_RADIO, ROLE_MENUITEM_RADIO -> "android.widget.RadioButton"
    ROLE_SLIDER -> "android.widget.SeekBar"
    ROLE_PROGRESSBAR -> "android.widget.ProgressBar"
    ROLE_COMBOBOX, ROLE_SPINBUTTON -> "android.widget.Spinner"
    ROLE_TAB -> "android.widget.TabWidget"
    ROLE_LIST, ROLE_LISTBOX, ROLE_MENU -> "android.widget.ListView"
    ROLE_IMAGE -> "android.widget.ImageView"
    ROLE_HEADING, ROLE_LINK, ROLE_TEXT -> "android.widget.TextView"
    else -> when {
        node.isEditable -> "android.widget.EditText"
        node.isPressable -> "android.widget.Button"
        node.isScrollable && node.maxScrollX > 0.5f && node.maxScrollY <= 0.5f ->
            "android.widget.HorizontalScrollView"
        node.isScrollable -> "android.widget.ScrollView"
        node.kind == KIND_TEXT -> "android.widget.TextView"
        node.kind == KIND_IMAGE -> "android.widget.ImageView"
        else -> "android.view.ViewGroup"
    }
}

internal fun isCheckableAccessibilityRole(role: Int): Boolean = when (role) {
    ROLE_CHECKBOX,
    ROLE_SWITCH,
    ROLE_RADIO,
    ROLE_MENUITEM_CHECKBOX,
    ROLE_MENUITEM_RADIO,
    -> true
    else -> false
}

internal fun applyAccessibilityNodeRoleAndRange(info: AccessibilityNodeInfo, node: SceneNode) {
    info.className = accessibilityClassNameOf(node)
    info.isHeading = node.role == ROLE_HEADING
    info.isSelected = node.isAxSelected || node.isAxPressed
    val checkable = isCheckableAccessibilityRole(node.role) || node.isAxChecked
    info.isCheckable = checkable
    if (checkable) {
        @Suppress("DEPRECATION")
        info.isChecked = node.isAxChecked
    }
    info.liveRegion = CanvasAccessibility.liveRegionModeOf(node)
    info.isContentInvalid = node.isAxInvalid
    if (Build.VERSION.SDK_INT >= 36) {
        info.expandedState = CanvasAccessibility.expandedStateOf(node)
    }
    if (node.isAxValued) {
        val pct = CanvasAccessibility.rangePercentOf(node)
        info.rangeInfo = if (Build.VERSION.SDK_INT >= 30) {
            AccessibilityNodeInfo.RangeInfo(
                AccessibilityNodeInfo.RangeInfo.RANGE_TYPE_PERCENT,
                0f,
                100f,
                pct,
            )
        } else {
            @Suppress("DEPRECATION")
            AccessibilityNodeInfo.RangeInfo.obtain(
                AccessibilityNodeInfo.RangeInfo.RANGE_TYPE_PERCENT,
                0f,
                100f,
                pct,
            )
        }
    } else if (node.role == ROLE_PROGRESSBAR && Build.VERSION.SDK_INT >= 36) {
        info.rangeInfo = AccessibilityNodeInfo.RangeInfo.INDETERMINATE
    }
}

// A theme refresh rebuilds the node pool. Only active or previously observed
// input identities and images have work that can span that refresh.
internal class ObservedMount(node: SceneNode) {
    val generation = node.generation
    val mountedAt = node.mountedAt
    val token = node.inputToken
}

internal fun SceneState.survivingMounts(removed: IntArray): Map<Int, ObservedMount>? {
    var observed: HashMap<Int, ObservedMount>? = null
    for (node in nodes.values) {
        if (node.inputToken == null && !(IMAGE_EVENTS && node.kind == KIND_IMAGE)) continue
        if (node.id in renewed) continue
        val saved = observed ?: HashMap<Int, ObservedMount>().also { observed = it }
        saved[node.id] = ObservedMount(node)
    }
    for (id in removed) observed?.remove(id)
    return observed
}

internal fun SceneState.beginFieldMounts(whole: Boolean): Map<Int, Int>? {
    autofocusRequests = null
    // A theme refresh replaces the scene objects without remounting the editors.
    if (!whole || editableIds.isEmpty()) return null
    return editableIds.associateWith { nodes.getValue(it).generation }
}

internal fun SceneState.takeAutofocus(live: Set<Int>): Int? {
    val requests = autofocusRequests ?: return null
    autofocusRequests = null
    return requests.firstOrNull { id ->
        val node = nodes.getValue(id)
        id in live && !node.isDisabled && !node.isReadonlyField && !isEffectivelyAxHidden(id)
    }
}

// Only nodes with an authored position need a record. The requested value
// stays independent of the clamped offset and any subsequent user swipe.
internal class ScrollRequest(
    val generation: Int,
    val left: Float?,
    val top: Float?,
    val stamp: Long,
    val across: Boolean,
    previous: ScrollRequest?,
) {
    val writeX = left != null && left != previous?.left
    var writeY = top != null && top != previous?.top
    var reportDue: Boolean = previous != null && previous.across == across && previous.reportDue
}

internal fun SceneState.wroteScroll(id: Int, across: Boolean): Boolean {
    val request = scrollRequests?.get(id) ?: return false
    return request.stamp == applyStamp && (if (across) request.writeX else request.writeY)
}

// A pending owner still needs a report if the new value clamps to the
// same offset. Resample at delivery, just as for owners already queued.
internal fun SceneState.replaceDeferredScroll(id: Int, generation: Int, across: Boolean): Boolean {
    if (!wroteScroll(id, across)) return false
    scrollRequests?.get(id)?.takeIf { it.generation == generation && it.across == across }?.reportDue = true
    return true
}

// A glide owns both axes. Preserve the final report if the app wrote only the other one.
internal inline fun SceneState.interruptScroll(id: Int, across: Boolean, glide: Boolean, stop: (Boolean) -> Unit) {
    if (wroteScroll(id, across) || (glide && wroteScroll(id, !across))) {
        val written = wroteScroll(id, nodes[id]?.reportsScrollX == true)
        if (written) scrollRequests?.get(id)?.reportDue = true
        stop(glide && !written)
    }
}

internal fun SceneState.readScrollRequest(node: SceneNode, geometry: Int, buf: ByteBuffer): ScrollRequest? {
    if (geometry and 12 == 0) {
        scrollRequests?.remove(node.id)
        return null
    }
    val left = if (geometry and 4 != 0) buf.float else null
    val top = if (geometry and 8 != 0) buf.float else null
    check(node.isScrollable && left?.isFinite() != false && top?.isFinite() != false)
    val requests = scrollRequests ?: HashMap<Int, ScrollRequest>().also { scrollRequests = it }
    val previous = requests[node.id]?.takeIf { it.generation == node.generation }
    val request = ScrollRequest(node.generation, left, top, applyStamp, node.reportsScrollX, previous)
    requests[node.id] = request
    if (CANVAS_REVEALS && (request.writeX || request.writeY)) {
        retireRevealAxes(node.id, request.writeX, request.writeY)
    }
    return request
}

internal fun SceneNode.applyScrollBounds(saved: SavedScroll?, request: ScrollRequest?, deferY: Boolean): Boolean {
    if (saved != null && saved.gen == generation) {
        scrollX = saved.x
        scrollY = saved.y
    }
    val beforeX = scrollX
    val beforeY = scrollY
    if (request?.writeX == true) scrollX = checkNotNull(request.left)
    if (request?.writeY == true) scrollY = checkNotNull(request.top)
    scrollX = scrollX.coerceIn(0f, maxScrollX)
    if (!deferY || request?.writeY == true) scrollY = scrollY.coerceIn(0f, maxScrollY)
    if (request != null) {
        if (reportsScrollX && request.writeX && scrollX != beforeX) request.reportDue = true
        if (!reportsScrollX && request.writeY && scrollY != beforeY) request.reportDue = true
    }
    return scrollX != beforeX || scrollY != beforeY
}

/** The visit identifier of the nearest enclosing `SceneEntry` for `nodeId`, or `0L` if unrouted. */
fun SceneState.enclosingEntryVisit(nodeId: Int): Long {
    var cur = nodeId
    var depth = 0
    val maxSteps = nodes.size
    while (cur != 0) {
        entryByNode[cur]?.let { return it.visit }
        val pid = nodes[cur]?.parentId ?: 0
        if (pid == 0 || pid == cur || depth >= maxSteps) break
        cur = pid
        depth++
    }
    return 0L
}

fun SceneState.hasEntryVisit(visit: Long): Boolean {
    if (visit == 0L) return false
    for (i in 0 until entries.size) {
        if (entries[i].visit == visit) return true
    }
    return false
}

// A document change can reuse both the numeric ID and the generation.
internal class ScrollOwner(node: SceneNode, val throughFade: Boolean = false, val settled: Boolean = false) {
    val id = node.id
    val generation = node.generation
    val across = node.reportsScrollX
    private val token = node.inputIdentity()

    fun matches(node: SceneNode) = node.id == id && node.generation == generation &&
        node.inputToken === token && node.reportsScrollX == across
}

// A distant write can leave all mounted rows outside the viewport. Queue
// the owner so a reveal in this publication can still change its offset.
internal fun SceneState.queueScrollWrites(
    pending: LinkedHashMap<Int, ScrollOwner>?, root: Int,
): LinkedHashMap<Int, ScrollOwner>? {
    var reports = pending
    for ((id, request) in scrollRequests ?: return reports) {
        if (!request.reportDue) continue
        val node = nodes[id] ?: continue
        if (node.generation != request.generation || !canReplayScroll(node, root)) continue
        request.reportDue = false
        // Placement reports authored vertical writes when it commits the mount.
        if (LIST_PLACEMENT && !node.reportsScrollX && placements.ownsScrollWrite(node)) continue
        if (reports == null) reports = LinkedHashMap()
        reports[id] = ScrollOwner(node, settled = true)
    }
    return reports
}

// Only the canvas that presents the entire chain can settle a scroll.
internal inline fun SceneState.walkScrollChain(
    start: SceneNode, root: Int, captured: Boolean = false, visit: (SceneNode) -> Unit,
): Boolean {
    var node = start
    var depth = 0
    // The captured target already carries effective inertness up to its modal boundary.
    var aboveModal = false
    while (true) {
        if (node.isCovered || ++depth > nodes.size || (node === start && node.inert)) return false
        if (!captured && (node.unpressedOpacity <= 0f || (node.inert && !aboveModal))) return false
        if (node.isDialogRoot && node.id != root) return false
        visit(node)
        if (root != 0 && node.id == root) return true
        if (!captured && !aboveModal && entryByNode.isNotEmpty()) {
            val entry = entryByNode[node.id]
            aboveModal = entry != null && (entry.modalGroup != 0 || entry.presentation == PRESENTATION_SHEET)
        }
        if (node.parentId == 0) return root == 0 && node.id in roots
        node = nodes[node.parentId] ?: return false
    }
}

// An immediate send for another owner leaves the quiet drag deferred until it settles.
internal fun MutableMap<Int, ScrollOwner>.nextDeferred(
    current: ScrollOwner?, incoming: ScrollOwner, defer: Boolean,
): ScrollOwner? {
    remove(incoming.id)
    if (!defer) return current?.takeUnless { it.id == incoming.id }
    if (current != null && current.id != incoming.id) put(current.id, current)
    return incoming
}

// A captured drag may finish through a fade. Its fling requires a visible owner.
internal fun SceneState.canReplayScroll(node: SceneNode, root: Int, captured: Boolean = false): Boolean =
    node.isScrollable && node.width > 0f && node.height > 0f && walkScrollChain(node, root, captured) {}

internal fun SceneState.takePendingScroll(pending: MutableMap<Int, ScrollOwner>, root: Int, captured: Int = 0): SceneNode? {
    val entries = pending.entries.iterator()
    while (entries.hasNext()) {
        val (id, report) = entries.next()
        val node = nodes[id]
        if (node == null || !report.matches(node) || isUnboundedQuiet(node.quietLo, node.quietHi) ||
            !canReplayScroll(node, root, report.throughFade || id == captured)
        ) {
            entries.remove()
            continue
        }
        if (CANVAS_REVEALS && !report.settled && revealing(id) &&
            node.reportOffset in node.quietLo..node.quietHi
        ) continue
        entries.remove()
        return node
    }
    return null
}
