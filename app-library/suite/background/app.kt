// Kotlin gap program for `background` (LLP 1279 step 5).
import exact.app.*

class BackgroundApp {
    fun scheduleWork(): String = "unsupported"
    fun readWork(): String = "unsupported"
    fun cancelWork(): String = "unsupported"
    fun bgTick(): String = "unsupported"
}

val exactApp = exactExport(::BackgroundApp, "scheduleWork", "readWork", "cancelWork", "bgTick")
