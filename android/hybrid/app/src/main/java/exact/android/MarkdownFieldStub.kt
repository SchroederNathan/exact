@file:Suppress("NOTHING_TO_INLINE", "UNUSED_PARAMETER")

package exact.android

internal inline fun android.text.Spanned.pillPaint(range: IntRange, ink: android.text.TextPaint) = ink
internal const val MARKDOWN_BIT = 0
internal const val MARKDOWN_FIELD = false
internal typealias MarkdownHost = ToolbarHost
internal typealias MarkdownBinding = ToolbarBinding

internal inline fun ExactFieldHost.formatField(id: Int, words: String) {}
internal inline fun ExactFieldHost.syncMarkdown(binding: ExactFieldHost.FieldBinding) {}
