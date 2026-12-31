// Kotlin gap program for `tcp_udp` (LLP 1279 step 5b).
import exact.app.*

class App {
    fun netOp(op: String): String = "unsupported"
}

val exactApp = exactExport(::App, "netOp")
