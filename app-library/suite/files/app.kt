// Kotlin gap program for `files` (LLP 1279 step 5).
import exact.app.*

class FilesApp {
    fun fileOp(op: String): String = "unsupported"
}

val exactApp = exactExport(::FilesApp, "fileOp")
