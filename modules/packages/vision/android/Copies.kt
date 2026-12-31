package exact.modules.exact_vision

import exact.android.ExactCallFailure
import exact.android.ExactModuleContext
import java.io.File
import java.io.OutputStream
import java.util.UUID
import java.util.concurrent.CancellationException

internal fun ExactModuleContext.copies(): Copies = try {
    service(Copies::class.java) { Copies() }
} catch (_: IllegalStateException) {
    throw CancellationException()
}

/** The files that a session made. They last as long as it does. */
internal class Copies : AutoCloseable {
    private val files = mutableListOf<File>()
    private var closed = false

    @Synchronized private fun keep(file: File) {
        if (closed) throw CancellationException()
        files.add(file)
    }

    @Synchronized override fun close() {
        closed = true
        files.forEach { it.delete() }
    }

    /** Returns the path of a new file. A failure leaves no file. */
    fun save(context: ExactModuleContext, type: String, write: (OutputStream) -> Unit): String {
        val app = context.active()
        val path = "app:/tmp/picked/${android.os.Process.myPid()}-${UUID.randomUUID()}.$type"
        val file = AppFiles.forApp(app.filesDir, app.cacheDir).target(path)?.toFile()
            ?: throw ExactCallFailure("OperationError", "Could not create the copy.")
        try {
            file.outputStream().use(write)
            context.active()
            keep(file)
            return path
        } catch (e: Exception) {
            file.delete()
            if (e is CancellationException) throw e
            throw ExactCallFailure("OperationError", "Could not save the copy.", e)
        }
    }
}
