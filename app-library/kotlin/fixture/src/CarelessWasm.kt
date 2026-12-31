// Browser WebAssembly entry points for Careless & Waiting test libraries.
@file:OptIn(kotlin.wasm.ExperimentalWasmInterop::class)
package exact.notes

import exact.app.ExactError
import exact.app.ExactTestingApi
import exact.app.RawTable
import exact.app.Value
import exact.app.WasmLibrary
import exact.app.lastTurnJobCount
import kotlin.wasm.WasmExport

internal fun carelessRecordReadAtClose(ok: Boolean) {}

internal class CarelessPlatformState {
    fun markClosing() {}
}

@OptIn(ExactTestingApi::class)
internal suspend fun carelessPlatformCall(
    state: CarelessPlatformState,
    source: String,
    args: List<Value>,
    tables: List<RawTable>,
): Value {
    return when (source) {
        "wait" -> {
            exact.app.Http.get("https://notes.test/").send()
            Value.Unit
        }
        "polls" -> Value.Number(lastTurnJobCount().toDouble())
        "read late" -> {
            val t = tables[0]
            exact.app.Http.get("https://notes.test/").send()
            Value.Number(t.read { it.size }.toDouble())
        }
        else -> throw ExactError.code("E_ARGUMENTS", source)
    }
}

private val carelessLib = WasmLibrary(
    exportsBytes = Value.List(emptyList()).encoded(),
    functionCount = 0,
    makeApp = { afterFailure -> Careless(afterFailure) },
)

@WasmExport("exact_library")
fun exactLibrary(): Int = carelessLib.library()

@WasmExport("exact_reserve")
fun exactReserve(length: Int): Int = carelessLib.reserve(length)

@WasmExport("exact_open")
fun exactOpen(hostPtr: Int): Int = carelessLib.open(hostPtr)

@WasmExport("exact_turn")
fun exactTurn(app: Int, eventsPtr: Int, workPtr: Int): Int =
    carelessLib.turn(app, eventsPtr, workPtr)

@WasmExport("exact_release")
fun exactRelease(app: Int) = carelessLib.release(app)

@WasmExport("exact_close")
fun exactClose(app: Int) = carelessLib.close(app)
