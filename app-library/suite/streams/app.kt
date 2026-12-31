// Kotlin gap program for `streams` (LLP 1279 step 5c).
import exact.app.*
import exact.types.*

class StreamsApp {
    fun prices(): Price = Price(amount = 0.0, currency = "NONE")
    fun countTo(id: String): Double = 0.0
    fun silent(): Double = 0.0
    fun ticks(): Double = 0.0
    fun tableStream(): Table<Row> = TableBuilder(Row, 0).finish()
    fun bytesStream(): String = "unsupported"
}

val exactApp = exactExport(::StreamsApp, "prices", "ticks", "tableStream", "bytesStream", "countTo", "silent")
