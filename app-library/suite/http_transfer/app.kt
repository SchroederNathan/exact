// Kotlin gap program for `http_transfer` (LLP 1279 step 5b).
import exact.app.*

class App {
    fun transferOp(op: String): String = "unsupported"
}

val exactApp = exactExport(::App, "transferOp")
