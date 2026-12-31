// Shared notes app fixture in Kotlin, matching `app-library/fixtures/src/lib.rs`, `notes.c`,
// and `Notes.swift`. Compiled identically for both the Java runtime and browser WebAssembly.
package exact.notes

import exact.app.App
import exact.app.ExactError
import exact.app.Export
import exact.app.Http
import exact.app.Kept
import exact.app.RawBytes
import exact.app.RawTable
import exact.app.Value
import exact.app.awaitAll
import exact.app.byteLength
import exact.app.taskScope
import exact.app.getDoubleLE
import exact.app.getIntLE
import exact.app.reopen
import exact.app.spawn

private const val NOTES_URL = "https://notes.test/notes"
internal const val TYPES_DIGEST = "notes-1"

internal val SOURCE_NAMES = listOf(
    "addNote",
    "putNote",
    "readNotes",
    "count",
    "sum",
    "crash",
    "addThenCrash",
    "signOut",
    "reading",
    "fanOut",
    "spawnWork",
    "makeTable",
    "echoTable",
)

internal class Crash : RuntimeException("the test asked for it")

internal class BestResult(
    val total: Double,
    val active: Int,
    val row: Int,
)

/** `price * quantity` over active rows in the format of `js/value/src/slab.rs`. */
internal fun bestOf(table: RawBytes): BestResult {
    val len = table.byteLength
    if (len < 44) return BestResult(0.0, 0, 0)
    val count = table.getIntLE(24)
    val stride = table.getIntLE(28)
    val rowsOffset = table.getIntLE(40)
    if (count == 0) return BestResult(0.0, 0, 0)
    if (count < 0 || stride < 20 || rowsOffset < 0) return BestResult(0.0, 0, 0)
    val lastEnd = rowsOffset.toLong() + (count - 1).toLong() * stride.toLong() + 20L
    if (lastEnd > len.toLong()) return BestResult(0.0, 0, 0)

    var total = 0.0
    var active = 0
    var bestRow = 0
    var most = Double.NEGATIVE_INFINITY
    var at = rowsOffset
    for (row in 0 until count) {
        if (table.getIntLE(at + 16) != 0) {
            val value = table.getDoubleLE(at) * table.getDoubleLE(at + 8)
            total += value
            active++
            if (value > most) {
                most = value
                bestRow = row
            }
        }
        at += stride
    }
    return BestResult(total, active, bestRow)
}

internal fun notesExports(): ByteArray {
    val list = ArrayList<Export>(SOURCE_NAMES.size + 1)
    for (name in SOURCE_NAMES) list.add(Export.source(name, TYPES_DIGEST))
    list.add(Export.function("best", TYPES_DIGEST))
    return Export.encode(list)
}

class Notes(private val afterFailure: Boolean) : App {
    private var count: Int = 0
    internal val state = NotesPlatformState()

    override fun close() {
        state.markClosing()
    }

    override suspend fun call(source: String, args: List<Value>, tables: List<RawTable>): Value {
        return when {
            source == "addNote" && args.size == 1 && tables.isEmpty() -> {
                val title = args[0].text ?: throw ExactError.code("E_ARGUMENTS", source)
                add(title)
            }
            source == "putNote" && args.size == 2 && tables.isEmpty() -> {
                val title = args[0].text ?: throw ExactError.code("E_ARGUMENTS", source)
                val token = args[1].text ?: throw ExactError.code("E_ARGUMENTS", source)
                put(title, token)
            }
            source == "readNotes" && args.isEmpty() && tables.isEmpty() -> {
                answer(Http.get(NOTES_URL).send())
            }
            source == "count" && args.isEmpty() && tables.isEmpty() -> {
                count++
                Value.Record(listOf(Value.Number(count.toDouble()), Value.Bool(afterFailure)))
            }
            source == "sum" && args.size == 1 && tables.size == 1 -> {
                val rounds = args[0].number?.toInt() ?: throw ExactError.code("E_ARGUMENTS", source)
                val kept = tables[0].keep()
                Value.Number(runSum(state, rounds, kept))
            }
            source == "reading" && args.isEmpty() && tables.isEmpty() -> {
                Value.Bool(state.isReading())
            }
            source == "crash" && args.isEmpty() && tables.isEmpty() -> {
                throw Crash()
            }
            source == "addThenCrash" && args.size == 1 && tables.isEmpty() -> {
                val title = args[0].text ?: throw ExactError.code("E_ARGUMENTS", source)
                add(title)
                throw Crash()
            }
            source == "signOut" && args.isEmpty() && tables.isEmpty() -> {
                reopen()
                Value.Unit
            }
            source == "fanOut" && args.size == 1 && tables.isEmpty() -> {
                val n = args[0].number?.toInt() ?: throw ExactError.code("E_ARGUMENTS", source)
                val replies = taskScope {
                    (0 until n).map {
                        async { Http.get(NOTES_URL).timeout(2500L).send() }
                    }.awaitAll()
                }
                val ok = replies.count { it.status == 200 }
                Value.Number(ok.toDouble())
            }
            source == "spawnWork" && args.isEmpty() && tables.isEmpty() -> {
                spawn {
                    Http.get("https://notes.test/bg").noTimeout().send()
                }
                answer(Http.get("https://notes.test/fg").send())
            }
            source == "makeTable" && args.size == 1 && tables.isEmpty() -> {
                val len = args[0].number?.toInt() ?: throw ExactError.code("E_ARGUMENTS", source)
                val bytes = ByteArray(len) { i -> (i % 251).toByte() }
                Value.table(bytes)
            }
            source == "echoTable" && args.size == 1 && tables.size == 1 -> {
                val across = args[0].number?.toInt() ?: throw ExactError.code("E_ARGUMENTS", source)
                if (across == 0) {
                    Value.passThrough(tables[0])
                } else {
                    val kept = tables[0].keep()
                    try {
                        Http.get(NOTES_URL).send()
                    } catch (e: Throwable) {
                        kept.close()
                        throw e
                    }
                    Value.passThrough(kept)
                }
            }
            else -> throw ExactError.code("E_ARGUMENTS", source)
        }
    }

    private suspend fun add(title: String): Value {
        if (title.isEmpty()) {
            throw ExactError.code("E_EMPTY", "A title is required")
        }
        return answer(Http.post(NOTES_URL, title).header("Content-Type", "text/plain").send())
    }

    private suspend fun put(title: String, token: String): Value {
        val reply = Http.request("PUT", NOTES_URL)
            .header("Authorization", token)
            .header("X-Tag", "a")
            .header("X-Tag", "b")
            .body(title)
            .send()
        val body = try {
            reply.body.decodeToString(throwOnInvalidSequence = true)
        } catch (_: Exception) {
            throw ExactError.code("E_TEXT", "not text")
        }
        val etag = reply.header("etag") ?: ""
        val headers = reply.headers.map { Value.List(listOf(Value.Text(it.name), Value.Text(it.value))) }
        return Value.Record(
            listOf(
                Value.Number(reply.status.toDouble()),
                Value.Text(body),
                Value.Text(etag),
                Value.List(headers),
            )
        )
    }

    private fun answer(reply: Http.Reply): Value {
        val body = try {
            reply.body.decodeToString(throwOnInvalidSequence = true)
        } catch (_: Exception) {
            throw ExactError.code("E_TEXT", "not text")
        }
        return Value.Record(listOf(Value.Number(reply.status.toDouble()), Value.Text(body)))
    }
}
