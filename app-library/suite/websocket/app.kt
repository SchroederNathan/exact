// Kotlin gap program for `websocket` (LLP 1279 step 5b).
import exact.app.*

class App {
    fun wsOp(op: String): String = "unsupported"
}

val exactApp = exactExport(::App, "wsOp")
