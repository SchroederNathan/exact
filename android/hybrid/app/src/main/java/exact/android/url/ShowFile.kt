package exact.android

import android.content.ActivityNotFoundException
import android.content.Intent
import android.net.Uri
import android.util.Log
import exact.android.images.AppFiles
import java.io.File
import java.nio.channels.FileChannel
import java.nio.channels.WritableByteChannel
import java.nio.file.Files
import java.nio.file.LinkOption
import java.nio.file.Path
import java.nio.file.StandardOpenOption
import java.util.UUID
import kotlin.concurrent.thread

internal const val SHOW_FILES = true

private const val DAY_MS = 86_400_000L
private const val NAME_BYTES = 255
private const val WRITING = "The app was still writing the file."

/** The name that the viewer shows. It keeps the file's extension, which decides the viewer. */
internal fun shownName(title: String, file: String): String {
    val plain = title.filter { !it.isISOControl() && it != '/' && it != '\\' }
    val ends = { it: Char -> it == ' ' || it == '.' }
    val name = plain.trim(ends).take(80).dropLastWhile(Char::isHighSurrogate).trimEnd(ends)
    if (name.isEmpty()) return file
    val extension = file.substringAfterLast('.', "")
    val shown = if (extension.isEmpty() || name.endsWith(".$extension", ignoreCase = true)) name else "$name.$extension"
    return if (shown.toByteArray().size > NAME_BYTES) file else shown
}

/** Copies a whole file of the app. A file that another writer changes meanwhile is refused. */
internal fun copyWhole(source: Path, to: WritableByteChannel, limit: Long = LENT_BYTES) {
    FileChannel.open(source, StandardOpenOption.READ, LinkOption.NOFOLLOW_LINKS).use { from ->
        val changed = { Files.getLastModifiedTime(source, LinkOption.NOFOLLOW_LINKS) }
        val before = changed()
        val size = from.size()
        check(size <= limit) { "The files have more than 16 MiB in all." }
        var copied = 0L
        while (copied < size) {
            val count = from.transferTo(copied, size - copied, to)
            check(count > 0) { WRITING }
            copied += count
        }
        check(from.size() == size && changed() == before) { WRITING }
    }
}

/** Use a private folder outside the three app:/ roots. No other app can write to the app's own file. */
internal fun ExactActivity.copyToLend(path: String, title: String, limit: Long): File {
    check(showFileGrants.any { path == it || path.startsWith("$it/") }) { "No `fs.read` grant in app.json covers $path." }
    val files = AppFiles.forApp(filesDir, cacheDir)
    val source = checkNotNull(files.path(path)) {
        val place = files.place(path)?.let { (root, names) -> File(root, names.joinToString("/")) }
        "$path names $place, which is not a file."
    }
    val root = File(cacheDir, "exact-show")
    // Android does not say when the other app has finished, so an earlier copy stays for a day.
    val expired = System.currentTimeMillis() - DAY_MS
    root.listFiles()?.forEach { if (it.lastModified() < expired) it.deleteRecursively() }
    val folder = File(root, UUID.randomUUID().toString())
    check(folder.mkdirs())
    try {
        val copy = File(folder, shownName(title, source.fileName.toString()))
        copy.outputStream().use { copyWhole(source, it.channel, limit) }
        return copy
    } catch (failure: Throwable) {
        folder.deleteRecursively()
        throw failure
    }
}

internal fun ExactActivity.lentAddress(file: File): Uri =
    Uri.parse("content://$packageName.exact-show/${file.parentFile!!.name}/${Uri.encode(file.name)}")

private fun ExactActivity.openViewer(file: File) {
    val uri = lentAddress(file)
    val view = Intent(Intent.ACTION_VIEW)
        .setDataAndType(uri, contentResolver.getType(uri))
        .addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
    try {
        startActivity(view)
    } catch (_: ActivityNotFoundException) {
        // The chooser says that no app can do this.
        startActivity(Intent.createChooser(view, null))
    }
}

/** The engine writes a mark, the path, NUL and the title. */
internal fun ExactActivity.showFile(entry: String, current: () -> Boolean) {
    val (path, title) = entry.substring(1).split('\u0000', limit = 2)
    preparing = true
    thread(name = "ExactShowFile") {
        val copied = runCatching { copyToLend(path, title, LENT_BYTES) }
        postOwnerResult {
            val file = copied.getOrNull()
            var opened = false
            if (file == null) {
                Log.w("Exact", "showFile refused. ${copied.exceptionOrNull()?.message}")
            } else if (current()) {
                try {
                    openViewer(file)
                    opened = true
                } catch (_: RuntimeException) {
                    Log.w("Exact", "Android refused to show the file.")
                }
            }
            if (file != null && !opened) {
                thread(name = "ExactShowFileCleanup") { file.parentFile?.deleteRecursively() }
            }
            finishLaunch()
        }
    }
}
