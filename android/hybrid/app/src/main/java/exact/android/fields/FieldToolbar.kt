package exact.android

import android.content.Context
import android.os.Handler
import android.os.Looper
import android.text.InputFilter
import android.util.Log
import java.nio.ByteBuffer

internal const val FIELD_TOOLBAR = true

internal open class ToolbarHost : DisclosureHost() {
    /** An edit that waits for the keyboard's batch of edits to end, and the field commands after it. */
    val waiting = ArrayDeque<() -> Unit>()

    /** Whether the first of [waiting] still waits for a batch. */
    var isPaused = false
}

internal open class ToolbarBinding {
    /** Runs once when the keyboard's batch of edits ends or the field goes away. */
    var afterBatch: (() -> Unit)? = null
}

// Android remembers a single cursor per edit. Keep both ends of a toolbar selection
// and restore them only when the platform actually reverses that replacement.
internal data class ToolbarStep(
    val start: Int, val length: Int, val removed: String, val inserted: String,
    val before: Pair<Int, Int>, val after: Pair<Int, Int>,
)

internal open class MarkdownEditText(context: Context) : ExactFieldHost.ExactEditText(context) {
    private var history: ArrayDeque<ToolbarStep>? = null
    private var applied = 0

    fun resetToolbarHistory() {
        history = null
        applied = 0
    }

    // Only a toolbar replacement or a matching Undo or Redo can carry history across an edit.
    override fun onTextChanged(text: CharSequence?, start: Int, before: Int, count: Int) {
        resetToolbarHistory()
        super.onTextChanged(text, start, before, count)
    }

    fun replaceFromToolbar(step: ToolbarStep) {
        val steps = history ?: ArrayDeque<ToolbarStep>()
        while (steps.size > applied) steps.removeLast()
        withoutKeyFilter { text!!.replace(step.start, step.start + step.removed.length, step.inserted) }
        steps.addLast(step)
        // Match the platform editor's history limit.
        if (steps.size > 100) steps.removeFirst()
        history = steps
        applied = steps.size
    }

    override fun onTextContextMenuItem(id: Int): Boolean {
        val steps = history ?: return super.onTextContextMenuItem(id)
        val index = applied
        val undo = id == android.R.id.undo
        val step = when (id) {
            android.R.id.undo -> steps.getOrNull(index - 1)
            android.R.id.redo -> steps.getOrNull(index)
            else -> null
        } ?: return super.onTextContextMenuItem(id)
        val old = if (undo) step.inserted else step.removed
        val new = if (undo) step.removed else step.inserted
        val size = step.length - step.removed.length
        fun matches(part: String) = length() == size + part.length &&
            text!!.regionMatches(step.start, part, 0, part.length)
        val field = binding
        if (field == null || !matches(old)) return super.onTextContextMenuItem(id)
        // Undo deletes the replacement before inserting the original. Report only the finished edit.
        val suppressed = field.suppressWatch
        field.suppressWatch = true
        try {
            val handled = withoutKeyFilter { super.onTextContextMenuItem(id) }
            if (handled && matches(new)) {
                history = steps
                applied = if (undo) index - 1 else index + 1
                val (anchor, edge) = if (undo) step.before else step.after
                restoreSelection(anchor, edge)
            }
            return handled
        } finally {
            field.suppressWatch = suppressed
            if (FIELD_COMPOSITION) field.sampleComposition()
            if (field.changeOnlyMode) field.changeDraftDirty = text.toString() != field.changeDraftOriginal
            onCompositionChanged?.invoke()
        }
    }
}

/** Read past the toolbar texts, which stand after the last row in the same order. */
internal fun ByteBuffer.skipToolbarText(rows: ByteBuffer) {
    var text = rows.limit()
    for (row in 0 until rows.limit() step 24) {
        val kind = rows.getInt(row + 4)
        if (kind !in 7..11) continue
        val min = if (kind == 7) 1 else 0
        check(rows.getInt(row + 8) == text && rows.getInt(row + 12) in min..rows.capacity() - text) { "invalid EXRV text" }
        text += rows.getInt(row + 12)
    }
    position(position() + text - rows.limit())
}

/** The text that follows the command rows. */
internal fun ByteBuffer.toolbarText(row: Int): String {
    val words = ByteArray(getInt(row + 12))
    val all = duplicate()
    all.limit(all.capacity())
    all.position(getInt(row + 8))
    all.get(words)
    return String(words, Charsets.UTF_8)
}

/** Run a command for the element [id], after an edit that still waits for the keyboard. */
internal fun ExactFieldHost?.inOrder(id: Int, command: () -> Unit) {
    if (this == null || waiting.isEmpty()) command() else waiting += whileLive(id, command)
}

/** [command], unless the element [id] goes away or is replaced before it runs. */
private fun ExactFieldHost.whileLive(id: Int, command: () -> Unit): () -> Unit {
    val generation = scene.nodes[id]?.generation
    return { if (scene.nodes[id]?.generation == generation) command() }
}

internal fun ExactFieldHost.FieldBinding.batchEnded() {
    val run = afterBatch ?: return
    afterBatch = null
    run()
}

internal fun ExactFieldHost.dropCommands() = waiting.clear()

private fun ExactFieldHost.runWaiting() {
    isPaused = false
    while (!isPaused && waiting.isNotEmpty()) waiting.removeFirst()()
}

internal fun ExactFieldHost.waitForBatch(binding: ExactFieldHost.FieldBinding, retry: () -> Unit): Boolean {
    if (!binding.view.inImeBatchEdit) return false
    isPaused = true
    waiting.addFirst(whileLive(binding.id, retry))
    // Resume outside the keyboard batch so the platform records a separate Undo step.
    binding.afterBatch = { Handler(Looper.getMainLooper()).post { runWaiting() } }
    return true
}

internal fun ExactFieldHost.replaceRange(id: Int, value: String, first: Int, last: Int, mode: Int) {
    val node = scene.nodes[id] ?: return
    val binding = bindings[id]?.takeIf { it.generation == node.generation } ?: return
    if (!isSurfaceActive() || node.inert || node.isCovered || node.isDisabled || node.isReadonlyField) return
    if (waitForBatch(binding) { replaceRange(id, value, first, last, mode) }) return
    val edit = binding.view
    val text = edit.text ?: return
    val anchor = edit.selectionStart.coerceAtLeast(0)
    val edge = edit.selectionEnd.coerceAtLeast(0)
    val low = minOf(anchor, edge)
    val high = maxOf(anchor, edge)
    val from = if (first < 0) low else ExactFieldHost.clampSelectionUtf16(text, first)
    val to = if (last < 0) high else ExactFieldHost.clampSelectionUtf16(text, last)
    val range = text.pillEditRange(from, to)
    val start = range?.first ?: from
    val end = range?.second ?: to
    val insert = if (node.isFieldMultiline) value.replace("\r\n", "\n").replace('\r', '\n')
        else value.replace("\r", "").replace("\n", "")
    val limit = (edit.filters.lastOrNull() as? InputFilter.LengthFilter)?.max ?: Int.MAX_VALUE
    if (insert.length > limit - (text.length - (end - start))) {
        Log.w("Exact", "`setRangeText` would exceed the field's `maxlength`.")
        return
    }
    if (!edit.isFocused) applyFieldCommand(id, blur = false)
    if (!edit.isFocused) return
    binding.endComposition()
    val next = start + insert.length
    // HTML preserve moves an endpoint inside the replacement to the corresponding edge.
    fun preserve(at: Int, inside: Int) = when {
        at > end -> at - end + next
        at > start -> inside
        else -> at
    }
    val after = when (mode) {
        1 -> start to next
        2 -> start to start
        3 -> next to next
        else -> if (anchor > edge) preserve(high, next) to preserve(low, start)
            else preserve(low, start) to preserve(high, next)
    }
    if (end - start != insert.length || !text.regionMatches(start, insert, 0, insert.length)) {
        if (binding.fieldHints and SECURE_BIT != 0) {
            edit.withoutKeyFilter { text.replace(start, end, insert) }
        } else {
            val removed = text.substring(start, end)
            edit.replaceFromToolbar(ToolbarStep(start, text.length, removed, insert, anchor to edge, after))
        }
    }
    edit.restoreSelection(after.first, after.second)
}
