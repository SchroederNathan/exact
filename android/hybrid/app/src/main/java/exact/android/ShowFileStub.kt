@file:Suppress("UNUSED_PARAMETER")
package exact.android

import java.io.File

internal const val SHOW_FILES = false

internal inline fun ExactActivity.showFile(entry: String, current: () -> Boolean) {}

internal inline fun ExactActivity.copyToLend(path: String, title: String, limit: Long): File =
    throw SecurityException("This app shares no files.")

internal inline fun ExactActivity.lentAddress(file: File): android.net.Uri = throw SecurityException()
