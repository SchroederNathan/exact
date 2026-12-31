// Kotlin gap program for `timers` (LLP 1279 step 5).
import exact.app.*

class TimersApp {
    fun waitFor(ms: Double): String = "unsupported"
    fun raceTimeout(): String = "unsupported"
    fun checkClock(): String = "unsupported"
}

val exactApp = exactExport(::TimersApp, "waitFor", "raceTimeout", "checkClock")
