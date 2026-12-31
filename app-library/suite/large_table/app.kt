import exact.app.*
import exact.types.*

private const val ONE_MIB = 1024 * 1024

class LargeTableApp {
    fun makeLarge(count: Double): Table<Chunk> {
        val n = count.toInt()
        val builder = TableBuilder(Chunk, n)
        for (i in 0 until n) {
            val ch = ('A'.code + (i % 26)).toChar()
            val body = CharArray(ONE_MIB) { ch }.concatToString()
            builder.push(Chunk(id = i.toDouble(), body = body))
        }
        return builder.finish()
    }

    fun measureLarge(chunks: Table<Chunk>): String {
        var idSum = 0L
        var totalBytes = 0L
        for (i in 0 until chunks.size) {
            val row = chunks[i]
            idSum += row.id.toLong()
            val len = row.bodyByteLength
            totalBytes += len.toLong()
            val want = ('A'.code + (i % 26)).toByte()
            if (len == 0 || row.bodyByteAt(0) != want || row.bodyByteAt(len - 1) != want) {
                return "bad"
            }
        }
        return "$idSum:$totalBytes:ok"
    }
}

val exactApp = exactExport(::LargeTableApp, "makeLarge", "measureLarge")
