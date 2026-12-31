// Kotlin gap program for `http_stream` (LLP 1279 step 5b).
import exact.app.*

class App {
    fun streamOp(op: String): String = "unsupported"
}

val exactApp = exactExport(::App, "streamOp")
