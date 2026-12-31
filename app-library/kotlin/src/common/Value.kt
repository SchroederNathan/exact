// Plan value encoding (LLP 1279.000 D3), matching `app-library/sdk/src/value.rs`.
package exact.app

import kotlin.math.floor

/** Maximum nesting depth accepted by Exact. */
private const val DEEPEST = 64

sealed class Value {
    data class Number(val value: Double) : Value()
    data class Bool(val value: Boolean) : Value()
    data class Text(val value: String) : Value()
    data object Unit : Value()
    data class Option(val value: Value?) : Value()
    data class List(val items: kotlin.collections.List<Value>) : Value()
    data class Record(val items: kotlin.collections.List<Value>) : Value()
    /** Owned IBSL v1 table bytes handed over to Exact via `EXACT_ANSWER_VIEW` + `drop_view`. */
    class Table(val bytes: ByteArray) : Value()
    /** Incoming turn [RawTable] handle passed through without copying via `EXACT_ANSWER_HANDLE`. */
    class TableHandle internal constructor(val handle: Long) : Value()
    /** Incoming [Kept] table passed through without copying via `EXACT_ANSWER_HANDLE` and closed after. */
    class KeptTable internal constructor(val kept: Kept) : Value()
    /** Auto-kept typed table passed through without copying via `EXACT_ANSWER_HANDLE`. */
    class AutoHeldTable internal constructor(internal val hold: PlatformAutoHold) : Value()

    val text: String?
        get() = (this as? Text)?.value

    val number: Double?
        get() = (this as? Number)?.value

    val bool: Boolean?
        get() = (this as? Bool)?.value

    internal val whole: Long?
        get() {
            val n = (this as? Number)?.value ?: return null
            if (!n.isFinite() || n < 0.0 || n >= 9_007_199_254_740_992.0 || floor(n) != n) {
                return null
            }
            return n.toLong()
        }

    internal val wholeInt: Int?
        get() {
            val w = whole ?: return null
            return if (w <= Int.MAX_VALUE.toLong()) w.toInt() else null
        }

    fun encode(out: ByteBuilder) {
        if (!tryEncode(out, 0)) {
            throw ExactError("E_TOO_DEEP", "value exceeds maximum nesting depth")
        }
    }

    internal fun tryEncode(out: ByteBuilder, depth: Int): Boolean {
        if (depth > DEEPEST) return false
        when (this) {
            is Number -> {
                out.putByte(Abi.TAG_NUMBER)
                out.putDoubleLE(value)
                return true
            }
            is Bool -> {
                out.putByte(Abi.TAG_BOOL)
                out.putByte(if (value) 1 else 0)
                return true
            }
            is Text -> {
                val utf8 = value.encodeToByteArray()
                out.putByte(Abi.TAG_TEXT)
                out.putIntLE(utf8.size)
                out.putBytes(utf8)
                return true
            }
            Unit -> {
                out.putByte(Abi.TAG_UNIT)
                return true
            }
            is Option -> {
                return if (value == null) {
                    out.putByte(Abi.TAG_NONE)
                    true
                } else {
                    out.putByte(Abi.TAG_SOME)
                    value.tryEncode(out, depth + 1)
                }
            }
            is List -> {
                out.putByte(Abi.TAG_LIST)
                out.putIntLE(items.size)
                for (item in items) {
                    if (!item.tryEncode(out, depth + 1)) return false
                }
                return true
            }
            is Record -> {
                out.putByte(Abi.TAG_RECORD)
                out.putIntLE(items.size)
                for (item in items) {
                    if (!item.tryEncode(out, depth + 1)) return false
                }
                return true
            }
            is Table, is TableHandle, is KeptTable, is AutoHeldTable -> return false
        }
    }

    fun encoded(): ByteArray {
        val out = ByteBuilder()
        encode(out)
        return out.toByteArray()
    }

    companion object {
        val none: Value = Option(null)
        fun some(value: Value): Value = Option(value)
        fun table(bytes: ByteArray): Value = Table(bytes)
        fun passThrough(table: RawTable): Value = TableHandle(table.handle)
        fun passThrough(kept: Kept): Value = KeptTable(kept)

        fun decode(bytes: ByteArray): Value? = decode(ByteArrayReader(bytes))

        internal fun decode(reader: ByteReader): Value? {
            val value = readValue(reader, 0) ?: return null
            return if (reader.remaining == 0) value else null
        }

        private fun readValue(reader: ByteReader, depth: Int): Value? {
            if (depth > DEEPEST || reader.remaining < 1) return null
            val tag = reader.readByte().toInt() and 0xff
            return when (tag) {
                Abi.TAG_NUMBER -> {
                    if (reader.remaining < 8) return null
                    Number(reader.readDoubleLE())
                }
                Abi.TAG_BOOL -> {
                    if (reader.remaining < 1) return null
                    Bool(reader.readByte().toInt() != 0)
                }
                Abi.TAG_TEXT -> {
                    if (reader.remaining < 4) return null
                    val length = reader.readIntLE()
                    if (length < 0 || length > reader.remaining) return null
                    val text = reader.readUtf8(length) ?: return null
                    Text(text)
                }
                Abi.TAG_UNIT -> Unit
                Abi.TAG_NONE -> none
                Abi.TAG_SOME -> some(readValue(reader, depth + 1) ?: return null)
                Abi.TAG_LIST, Abi.TAG_RECORD -> {
                    if (reader.remaining < 4) return null
                    val count = reader.readIntLE()
                    if (count < 0 || count > reader.remaining) return null
                    val items = ArrayList<Value>(count)
                    for (i in 0 until count) {
                        items.add(readValue(reader, depth + 1) ?: return null)
                    }
                    if (tag == Abi.TAG_LIST) List(items) else Record(items)
                }
                else -> null
            }
        }
    }
}

/** Growable little-endian byte buffer used to encode values and work batches. */
class ByteBuilder(initialCapacity: Int = 256) {
    internal var data = ByteArray(initialCapacity.coerceAtLeast(16))
        private set
    var size: Int = 0
        private set

    fun clear() {
        size = 0
    }

    fun truncate(newSize: Int) {
        if (newSize in 0..size) size = newSize
    }

    fun ensure(extra: Int) {
        val needed = size + extra
        if (needed <= data.size) return
        var cap = data.size
        while (cap < needed) {
            cap = if (cap < (1 shl 30)) cap shl 1 else needed
        }
        data = data.copyOf(cap)
    }

    fun putByte(v: Int) {
        ensure(1)
        data[size++] = v.toByte()
    }

    fun putIntLE(v: Int) {
        ensure(4)
        val b = data
        val p = size
        b[p] = v.toByte()
        b[p + 1] = (v ushr 8).toByte()
        b[p + 2] = (v ushr 16).toByte()
        b[p + 3] = (v ushr 24).toByte()
        size = p + 4
    }

    fun patchIntLE(offset: Int, v: Int) {
        val b = data
        b[offset] = v.toByte()
        b[offset + 1] = (v ushr 8).toByte()
        b[offset + 2] = (v ushr 16).toByte()
        b[offset + 3] = (v ushr 24).toByte()
    }

    fun putDoubleLE(v: Double) {
        val bits = v.toRawBits()
        ensure(8)
        val b = data
        val p = size
        b[p] = bits.toByte()
        b[p + 1] = (bits ushr 8).toByte()
        b[p + 2] = (bits ushr 16).toByte()
        b[p + 3] = (bits ushr 24).toByte()
        b[p + 4] = (bits ushr 32).toByte()
        b[p + 5] = (bits ushr 40).toByte()
        b[p + 6] = (bits ushr 48).toByte()
        b[p + 7] = (bits ushr 56).toByte()
        size = p + 8
    }

    fun putBytes(src: ByteArray) {
        if (src.isEmpty()) return
        ensure(src.size)
        src.copyInto(data, destinationOffset = size)
        size += src.size
    }

    fun toByteArray(): ByteArray = data.copyOf(size)
}

/** Sequential little-endian reader implemented directly over host buffers with no extra copy. */
internal abstract class ByteReader {
    abstract val remaining: Int
    abstract fun readByte(): Byte
    abstract fun readIntLE(): Int
    abstract fun readDoubleLE(): Double
    abstract fun readUtf8(length: Int): String?
}

internal class ByteArrayReader(private val bytes: ByteArray) : ByteReader() {
    private var pos = 0

    override val remaining: Int
        get() = bytes.size - pos

    override fun readByte(): Byte {
        val b = bytes[pos++]
        return b
    }

    override fun readIntLE(): Int {
        val p = pos
        val v = (bytes[p].toInt() and 0xff) or
            ((bytes[p + 1].toInt() and 0xff) shl 8) or
            ((bytes[p + 2].toInt() and 0xff) shl 16) or
            ((bytes[p + 3].toInt() and 0xff) shl 24)
        pos = p + 4
        return v
    }

    override fun readDoubleLE(): Double {
        val p = pos
        val lo = (bytes[p].toLong() and 0xffL) or
            ((bytes[p + 1].toLong() and 0xffL) shl 8) or
            ((bytes[p + 2].toLong() and 0xffL) shl 16) or
            ((bytes[p + 3].toLong() and 0xffL) shl 24)
        val hi = (bytes[p + 4].toLong() and 0xffL) or
            ((bytes[p + 5].toLong() and 0xffL) shl 8) or
            ((bytes[p + 6].toLong() and 0xffL) shl 16) or
            ((bytes[p + 7].toLong() and 0xffL) shl 24)
        pos = p + 8
        return Double.fromBits(lo or (hi shl 32))
    }

    override fun readUtf8(length: Int): String? {
        val start = pos
        pos += length
        return try {
            bytes.decodeToString(start, start + length, throwOnInvalidSequence = true)
        } catch (_: Exception) {
            null
        }
    }
}
