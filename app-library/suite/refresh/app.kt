// Kotlin gap program for `refresh` (LLP 1279 step 5c).
import exact.app.*

class RefreshApp {
    fun readCounter(): String = "unsupported"
    fun bumpOne(): String = "unsupported"
    fun bumpAll(): String = "unsupported"
}

val exactApp = exactExport(::RefreshApp, "readCounter", "bumpOne", "bumpAll")
