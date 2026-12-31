@file:Suppress("NOTHING_TO_INLINE", "UNUSED_PARAMETER")

package exact.android

import java.nio.ByteBuffer

internal const val FIELD_TOOLBAR = false
internal typealias ToolbarHost = DisclosureHost
internal typealias ToolbarBinding = Any
internal typealias MarkdownEditText = ExactFieldHost.ExactEditText
internal inline fun ByteBuffer.skipToolbarText(rows: ByteBuffer) {}
internal inline fun ByteBuffer.toolbarText(row: Int) = ""
internal inline fun ExactFieldHost?.inOrder(id: Int, command: () -> Unit) = command()
internal inline fun ExactFieldHost.dropCommands() {}
internal inline fun ExactFieldHost.FieldBinding.batchEnded() {}
internal inline fun MarkdownEditText.resetToolbarHistory() {}
internal inline fun ExactFieldHost.replaceRange(id: Int, value: String, first: Int, last: Int, mode: Int) {}
