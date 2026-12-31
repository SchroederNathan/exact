// Kotlin gap program for `http_upload` (LLP 1279 step 5b).
import exact.app.*

class App {
    fun uploadOp(op: String): String = "unsupported"
}

val exactApp = exactExport(::App, "uploadOp")
