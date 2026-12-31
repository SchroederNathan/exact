// Kotlin gap program for `life` (LLP 1279 step 5).
import exact.app.*

class LifeApp {
    fun lifeStatus(): String = "unsupported"
    fun probeBgTask(): String = "unsupported"
}

val exactApp = exactExport(::LifeApp, "lifeStatus", "probeBgTask")
