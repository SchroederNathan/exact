// Zero-copy IBSL v1 typed tables (`Table<T>`, `Rows<T>`, `TableBuilder<T>`, `TableEditor<T>`)
// matching `app-library/slab/src/lib.rs` (LLP 1279 D1, D4, D6).
// Shared unchanged between JVM/Android and Kotlin/Wasm.
package exact.app

const val EXACT_ERR_PANIC: Int = -1
const val EXACT_ERR_INVALID: Int = -2
const val EXACT_ERR_TABLE: Int = -3
const val EXACT_ERR_UTF8: Int = -4

internal const val SLAB_MAGIC: Int = 0x4c534249 // "IBSL"
internal const val SLAB_VERSION: Int = 1
internal const val SLAB_HEADER_BYTES: Int = 64
internal const val SLAB_DIR_ENTRY_BYTES: Int = 24
internal const val SLAB_FLAG_ASCII_ONLY: Int = 1 shl 0
internal const val SLAB_FLAG_STR_OFFS_UTF16: Int = 1 shl 1
internal const val SLAB_FLAG_HAS_NULL_MASK: Int = 1 shl 2

/** Non-zero error code thrown by a synchronous direct function (`exact:app`). */
class DirectError(val code: Int) : Exception("direct function failed with code $code")

/** Contract wire value encoder/decoder implemented by generated types. */
interface ExactValueCodec<T> {
    fun toExactValue(value: T): Value
    fun fromExactValue(value: Value): T?
}

/** Validated IBSL v1 header bounds. */
class SlabHeader(
    val rowCount: Int,
    val rowsOffset: Int,
    val poolOffset: Int,
    val poolEnd: Int,
    val flags: Int,
) {
    companion object {
        fun open(
            access: SlabAccess,
            schemaId: Long,
            rowStride: Int,
            hasNullMask: Boolean,
        ): SlabHeader? {
            val len = access.byteLength
            if (len < SLAB_HEADER_BYTES) return null
            if (access.getIntLE(0) != SLAB_MAGIC || access.getIntLE(4) != SLAB_VERSION) return null
            if (access.getLongLE(8) != schemaId) return null
            val rowCountU = access.getIntLE(24).toLong() and 0xffff_ffffL
            val strideU = access.getIntLE(28).toLong() and 0xffff_ffffL
            val flags = access.getIntLE(32)
            if (strideU != rowStride.toLong()) return null
            val allowed = SLAB_FLAG_ASCII_ONLY or SLAB_FLAG_STR_OFFS_UTF16 or SLAB_FLAG_HAS_NULL_MASK
            if ((flags and allowed.inv()) != 0 ||
                (flags and SLAB_FLAG_STR_OFFS_UTF16) != 0 ||
                ((flags and SLAB_FLAG_HAS_NULL_MASK) != 0) != hasNullMask
            ) {
                return null
            }
            val dirOff = access.getIntLE(36).toLong() and 0xffff_ffffL
            val rowsOff = access.getIntLE(40).toLong() and 0xffff_ffffL
            val poolOff = access.getIntLE(44).toLong() and 0xffff_ffffL
            val poolLen = access.getIntLE(48).toLong() and 0xffff_ffffL
            val totalBytes = access.getLongLE(56)
            val expRows = SLAB_HEADER_BYTES.toLong() + rowCountU * SLAB_DIR_ENTRY_BYTES.toLong()
            val expPool = rowsOff + rowCountU * strideU
            val poolEnd = poolOff + poolLen
            if (dirOff != SLAB_HEADER_BYTES.toLong() ||
                rowsOff != expRows ||
                poolOff != expPool ||
                totalBytes != len.toLong() ||
                poolEnd > len.toLong() ||
                rowCountU > Int.MAX_VALUE.toLong()
            ) {
                return null
            }
            return SlabHeader(
                rowCount = rowCountU.toInt(),
                rowsOffset = rowsOff.toInt(),
                poolOffset = poolOff.toInt(),
                poolEnd = poolEnd.toInt(),
                flags = flags,
            )
        }
    }
}

internal fun align8(n: Int): Int = (n + 7) and 7.inv()

internal fun putIntLE(buf: ByteArray, offset: Int, v: Int) {
    buf[offset] = v.toByte()
    buf[offset + 1] = (v ushr 8).toByte()
    buf[offset + 2] = (v ushr 16).toByte()
    buf[offset + 3] = (v ushr 24).toByte()
}

internal fun putLongLE(buf: ByteArray, offset: Int, v: Long) {
    buf[offset] = v.toByte()
    buf[offset + 1] = (v ushr 8).toByte()
    buf[offset + 2] = (v ushr 16).toByte()
    buf[offset + 3] = (v ushr 24).toByte()
    buf[offset + 4] = (v ushr 32).toByte()
    buf[offset + 5] = (v ushr 40).toByte()
    buf[offset + 6] = (v ushr 48).toByte()
    buf[offset + 7] = (v ushr 56).toByte()
}

internal fun writeSlabHeader(
    buf: ByteArray,
    schemaId: Long,
    rowCount: Int,
    rowStride: Int,
    hasNullMask: Boolean,
    asciiOnly: Boolean,
    rowsOffset: Int,
    poolOffset: Int,
    poolLen: Int,
    totalBytes: Int,
) {
    val flags = (if (asciiOnly) SLAB_FLAG_ASCII_ONLY else 0) or
        (if (hasNullMask) SLAB_FLAG_HAS_NULL_MASK else 0)
    putIntLE(buf, 0, SLAB_MAGIC)
    putIntLE(buf, 4, SLAB_VERSION)
    putLongLE(buf, 8, schemaId)
    putLongLE(buf, 16, 1L) // epoch = 1
    putIntLE(buf, 24, rowCount)
    putIntLE(buf, 28, rowStride)
    putIntLE(buf, 32, flags)
    putIntLE(buf, 36, SLAB_HEADER_BYTES)
    putIntLE(buf, 40, rowsOffset)
    putIntLE(buf, 44, poolOffset)
    putIntLE(buf, 48, poolLen)
    putIntLE(buf, 52, 0)
    putLongLE(buf, 56, totalBytes.toLong())
}

/** Column layout and IBSL v1 codec implemented by generated flat-record companion objects. */
interface RowSchema<R : Any, Ref> {
    val contractName: String
    val schemaId: Long
    val rowStride: Int
    val hasNullMask: Boolean

    fun readRef(access: SlabAccess, rowOffset: Int, poolOffset: Int, poolLen: Int): Ref
    fun toOwned(ref: Ref): R
    fun utf8ByteCount(row: R): Int
    fun writeRow(row: R, writer: SlabRowWriter)
}

/** Low-level row reader helpers called by generated `*Row` lazy view classes. */
fun slabIsNull(access: SlabAccess, rowOffset: Int, column: Int): Boolean =
    (access.getLongLE(rowOffset) and (1L shl column)) != 0L

fun slabReadDouble(access: SlabAccess, rowOffset: Int, offset: Int): Double =
    access.getDoubleLE(rowOffset + offset)

fun slabReadBool(access: SlabAccess, rowOffset: Int, offset: Int): Boolean =
    access.getIntLE(rowOffset + offset) != 0

fun slabReadString(
    access: SlabAccess,
    rowOffset: Int,
    poolOffset: Int,
    poolLen: Int,
    offset: Int,
): String {
    val start = access.getIntLE(rowOffset + offset)
    val length = access.getIntLE(rowOffset + offset + 4)
    if (length <= 0 || start < 0 || start.toLong() + length.toLong() > poolLen.toLong()) return ""
    return access.readUtf8(poolOffset + start, length)
}

fun slabReadStringLength(access: SlabAccess, rowOffset: Int, offset: Int): Int =
    access.getIntLE(rowOffset + offset + 4)

fun slabReadStringByte(
    access: SlabAccess,
    rowOffset: Int,
    poolOffset: Int,
    poolLen: Int,
    offset: Int,
    byteIndex: Int,
): Byte {
    val start = access.getIntLE(rowOffset + offset)
    val length = access.getIntLE(rowOffset + offset + 4)
    if (byteIndex < 0 || byteIndex >= length || start < 0 || start.toLong() + length.toLong() > poolLen.toLong()) {
        throw IndexOutOfBoundsException("byte index $byteIndex out of range 0..<$length")
    }
    return access.getByte(poolOffset + start + byteIndex)
}

/** Mutable row sink writing columns into a row byte buffer and string pool. */
class SlabRowWriter internal constructor(
    private val rowBuf: ByteArray,
    private val rowOffset: Int,
    private val rowStride: Int,
    private val poolBuilder: ByteBuilder,
    private var poolStartOffset: Int,
) {
    internal var asciiOnly: Boolean = true
        private set

    init {
        for (i in 0 until rowStride) rowBuf[rowOffset + i] = 0
    }

    fun setNull(column: Int) {
        val byteIdx = rowOffset + (column ushr 3)
        rowBuf[byteIdx] = (rowBuf[byteIdx].toInt() or (1 shl (column and 7))).toByte()
    }

    fun writeDouble(offset: Int, value: Double) {
        if (!value.isFinite()) {
            throw ExactError.code("E_TABLE", "table number columns must be finite")
        }
        putLongLE(rowBuf, rowOffset + offset, value.toRawBits())
    }

    fun writeBool(offset: Int, value: Boolean) {
        putIntLE(rowBuf, rowOffset + offset, if (value) 1 else 0)
    }

    fun writeString(offset: Int, value: String) {
        val utf8 = value.encodeToByteArray()
        for (b in utf8) {
            if ((b.toInt() and 0x80) != 0) {
                asciiOnly = false
                break
            }
        }
        val strOff = poolBuilder.size - poolStartOffset
        poolBuilder.putBytes(utf8)
        putIntLE(rowBuf, rowOffset + offset, strOff)
        putIntLE(rowBuf, rowOffset + offset + 4, utf8.size)
    }
}

/**
 * Zero-copy borrowed view over an IBSL v1 table in direct functions (`Rows<Order>`).
 *
 * Generated `ExactTypes.kt` defines `operator fun Rows<R>.get(index: Int)` and
 * `operator fun Rows<R>.iterator()` returning zero-copy lazy row cursors.
 */
class Rows<R : Any> internal constructor(
    internal val schema: RowSchema<R, *>,
    internal val access: SlabAccess,
    internal val header: SlabHeader,
) {
    val size: Int get() = header.rowCount
    val isEmpty: Boolean get() = header.rowCount == 0
    val byteLength: Int get() = access.byteLength

    fun <Ref> refAt(typedSchema: RowSchema<R, Ref>, index: Int): Ref {
        if (index < 0 || index >= header.rowCount) {
            throw IndexOutOfBoundsException("row index $index out of range 0..<${header.rowCount}")
        }
        val rowOff = header.rowsOffset + index * typedSchema.rowStride
        val poolLen = header.poolEnd - header.poolOffset
        return typedSchema.readRef(access, rowOff, header.poolOffset, poolLen)
    }

    fun rowAt(index: Int): R {
        @Suppress("UNCHECKED_CAST")
        val s = schema as RowSchema<R, Any?>
        return s.toOwned(refAt(s, index))
    }

    fun toList(): List<R> {
        val out = ArrayList<R>(header.rowCount)
        for (i in 0 until header.rowCount) out.add(rowAt(i))
        return out
    }

    companion object {
        fun <R : Any> openDirect(schema: RowSchema<R, *>, access: SlabAccess): Rows<R>? {
            val hdr = SlabHeader.open(access, schema.schemaId, schema.rowStride, schema.hasNullMask)
                ?: return null
            return Rows(schema, access, hdr)
        }
    }
}

/**
 * An immutable IBSL v1 table of flat Contract rows (LLP 1279 D4).
 *
 * Reading incoming tables is zero-copy on JVM/Android. Storing a [Table] on the app instance
 * automatically keeps it alive across turns; calling [close] releases an Exact-owned table early.
 */
class Table<R : Any> internal constructor(
    internal val schema: RowSchema<R, *>,
    internal val access: SlabAccess,
    internal val header: SlabHeader,
    internal val ownedBytes: ByteArray?,
    internal val nativeHandle: Long,
    internal val autoHold: PlatformAutoHold?,
) : AutoCloseable {
    val size: Int get() = header.rowCount
    val isEmpty: Boolean get() = header.rowCount == 0
    val byteLength: Int get() = access.byteLength

    fun rows(): Rows<R> {
        autoHold?.checkValid()
        return Rows(schema, access, header)
    }

    fun <Ref> refAt(typedSchema: RowSchema<R, Ref>, index: Int): Ref {
        autoHold?.checkValid()
        if (index < 0 || index >= header.rowCount) {
            throw IndexOutOfBoundsException("row index $index out of range 0..<${header.rowCount}")
        }
        val rowOff = header.rowsOffset + index * typedSchema.rowStride
        val poolLen = header.poolEnd - header.poolOffset
        return typedSchema.readRef(access, rowOff, header.poolOffset, poolLen)
    }

    fun rowAt(index: Int): R {
        @Suppress("UNCHECKED_CAST")
        val s = schema as RowSchema<R, Any?>
        return s.toOwned(refAt(s, index))
    }

    fun toList(): List<R> {
        val out = ArrayList<R>(header.rowCount)
        for (i in 0 until header.rowCount) out.add(rowAt(i))
        return out
    }

    /** Copies the raw IBSL v1 bytes of this table. */
    fun copyBytes(): ByteArray {
        autoHold?.checkValid()
        return ownedBytes?.copyOf() ?: access.copyAllBytes()
    }

    /** Internal ABI bridge for generated `ExactDirectBridge` return marshaling. */
    fun directNativeHandle(): Long = nativeHandle

    /** Internal ABI bridge for generated `ExactDirectBridge` return bytes. */
    fun directBytes(): ByteArray = ownedBytes ?: access.copyAllBytes()

    /** Opens a mutable copy-on-write editor for this table. */
    fun edit(): TableEditor<R> {
        autoHold?.checkValid()
        val copy = ownedBytes?.copyOf() ?: access.copyAllBytes()
        return TableEditor(schema, copy, header)
    }

    /** Releases an Exact-owned hold early. Optional; GC and session close also release holds. */
    override fun close() {
        autoHold?.release()
    }

    /** Converts this table to an outgoing source answer value. */
    fun intoValue(): Value {
        if (autoHold != null) {
            val passthrough = autoHold.passthroughValue()
            if (passthrough != null) return passthrough
        }
        return Value.Table(ownedBytes ?: access.copyAllBytes())
    }

    companion object {
        fun <R : Any> empty(schema: RowSchema<R, *>): Table<R> {
            val buf = ByteArray(SLAB_HEADER_BYTES)
            writeSlabHeader(
                buf = buf,
                schemaId = schema.schemaId,
                rowCount = 0,
                rowStride = schema.rowStride,
                hasNullMask = schema.hasNullMask,
                asciiOnly = true,
                rowsOffset = SLAB_HEADER_BYTES,
                poolOffset = SLAB_HEADER_BYTES,
                poolLen = 0,
                totalBytes = SLAB_HEADER_BYTES,
            )
            val hdr = SlabHeader(
                rowCount = 0,
                rowsOffset = SLAB_HEADER_BYTES,
                poolOffset = SLAB_HEADER_BYTES,
                poolEnd = SLAB_HEADER_BYTES,
                flags = SLAB_FLAG_ASCII_ONLY or (if (schema.hasNullMask) SLAB_FLAG_HAS_NULL_MASK else 0),
            )
            return Table(schema, SlabAccess.fromBytes(buf), hdr, buf, 0L, null)
        }

        fun <R : Any> fromList(schema: RowSchema<R, *>, rows: List<R>): Table<R> {
            val b = TableBuilder(schema, rows.size)
            for (r in rows) b.push(r)
            return b.finish()
        }

        fun <R : Any> fromRaw(schema: RowSchema<R, *>, raw: RawTable): Table<R> =
            openTypedTableFromRaw(schema, raw)

        fun <R : Any> fromDirect(
            schema: RowSchema<R, *>,
            handle: Long,
            access: SlabAccess,
        ): Table<R>? {
            val hdr = SlabHeader.open(access, schema.schemaId, schema.rowStride, schema.hasNullMask)
                ?: return null
            return if (handle != 0L) {
                Table(schema, access, hdr, null, handle, null)
            } else {
                val copy = access.copyAllBytes()
                Table(schema, SlabAccess.fromBytes(copy), hdr, copy, 0L, null)
            }
        }
    }
}

/** Incrementally builds a typed IBSL v1 [Table]. */
class TableBuilder<R : Any>(
    private val schema: RowSchema<R, *>,
    initialCapacity: Int = 0,
) {
    private var rowBytes = ByteArray((initialCapacity.coerceAtLeast(4)) * schema.rowStride)
    private var rowBytesLen = 0
    private val pool = ByteBuilder(initialCapacity.coerceAtLeast(4) * 16)
    private var rowCount = 0
    private var asciiOnly = true

    val size: Int get() = rowCount
    val isEmpty: Boolean get() = rowCount == 0

    fun push(row: R) {
        val stride = schema.rowStride
        val needed = rowBytesLen + stride
        if (needed > rowBytes.size) {
            var cap = rowBytes.size.coerceAtLeast(stride * 4)
            while (cap < needed) cap = cap shl 1
            rowBytes = rowBytes.copyOf(cap)
        }
        val poolSaved = pool.size
        val writer = SlabRowWriter(rowBytes, rowBytesLen, stride, pool, 0)
        try {
            schema.writeRow(row, writer)
        } catch (t: Throwable) {
            pool.truncate(poolSaved)
            throw t
        }
        if (!writer.asciiOnly) asciiOnly = false
        rowBytesLen = needed
        rowCount++
    }

    fun finish(): Table<R> {
        if (rowCount == 0) return Table.empty(schema)
        val rowsOff = align8(SLAB_HEADER_BYTES + rowCount * SLAB_DIR_ENTRY_BYTES)
        val poolOff = align8(rowsOff + rowBytesLen)
        val poolLen = pool.size
        val total = align8(poolOff + poolLen)
        val out = ByteArray(total)
        for (r in 0 until rowCount) {
            putLongLE(out, SLAB_HEADER_BYTES + r * SLAB_DIR_ENTRY_BYTES + 8, 1L)
        }
        rowBytes.copyInto(out, destinationOffset = rowsOff, startIndex = 0, endIndex = rowBytesLen)
        if (poolLen > 0) {
            pool.data.copyInto(out, destinationOffset = poolOff, startIndex = 0, endIndex = poolLen)
        }
        writeSlabHeader(
            buf = out,
            schemaId = schema.schemaId,
            rowCount = rowCount,
            rowStride = schema.rowStride,
            hasNullMask = schema.hasNullMask,
            asciiOnly = asciiOnly,
            rowsOffset = rowsOff,
            poolOffset = poolOff,
            poolLen = poolLen,
            totalBytes = total,
        )
        val hdr = SlabHeader(
            rowCount = rowCount,
            rowsOffset = rowsOff,
            poolOffset = poolOff,
            poolEnd = poolOff + poolLen,
            flags = (if (asciiOnly) SLAB_FLAG_ASCII_ONLY else 0) or
                (if (schema.hasNullMask) SLAB_FLAG_HAS_NULL_MASK else 0),
        )
        rowCount = 0
        rowBytesLen = 0
        pool.clear()
        asciiOnly = true
        return Table(schema, SlabAccess.fromBytes(out), hdr, out, 0L, null)
    }
}

/** Mutable editor for an existing typed IBSL v1 [Table]. */
class TableEditor<R : Any> internal constructor(
    private val schema: RowSchema<R, *>,
    private var buf: ByteArray,
    private var header: SlabHeader,
) {
    private val pool = ByteBuilder((header.poolEnd - header.poolOffset).coerceAtLeast(64))
    private var asciiOnly: Boolean = (header.flags and SLAB_FLAG_ASCII_ONLY) != 0

    init {
        val existingPoolLen = header.poolEnd - header.poolOffset
        if (existingPoolLen > 0) {
            pool.ensure(existingPoolLen)
            for (i in 0 until existingPoolLen) {
                pool.putByte(buf[header.poolOffset + i].toInt() and 0xff)
            }
        }
    }

    val size: Int get() = header.rowCount
    val isEmpty: Boolean get() = header.rowCount == 0

    fun set(index: Int, row: R) {
        if (index < 0 || index >= header.rowCount) {
            throw ExactError.code("E_TABLE", "row index $index out of range")
        }
        val rowOff = header.rowsOffset + index * schema.rowStride
        val savedRow = buf.copyOfRange(rowOff, rowOff + schema.rowStride)
        val savedPool = pool.size
        val writer = SlabRowWriter(buf, rowOff, schema.rowStride, pool, 0)
        try {
            schema.writeRow(row, writer)
        } catch (t: Throwable) {
            savedRow.copyInto(buf, destinationOffset = rowOff)
            pool.truncate(savedPool)
            throw t
        }
        if (!writer.asciiOnly) asciiOnly = false
    }

    fun finish(): Table<R> {
        val poolOff = header.poolOffset
        val poolLen = pool.size
        val total = align8(poolOff + poolLen)
        val out = if (buf.size == total) {
            buf
        } else {
            val resized = ByteArray(total)
            buf.copyInto(resized, destinationOffset = 0, startIndex = 0, endIndex = poolOff)
            resized
        }
        if (poolLen > 0) {
            pool.data.copyInto(out, destinationOffset = poolOff, startIndex = 0, endIndex = poolLen)
        }
        for (i in (poolOff + poolLen) until total) out[i] = 0
        writeSlabHeader(
            buf = out,
            schemaId = schema.schemaId,
            rowCount = header.rowCount,
            rowStride = schema.rowStride,
            hasNullMask = schema.hasNullMask,
            asciiOnly = asciiOnly,
            rowsOffset = header.rowsOffset,
            poolOffset = poolOff,
            poolLen = poolLen,
            totalBytes = total,
        )
        val newHeader = SlabHeader(
            rowCount = header.rowCount,
            rowsOffset = header.rowsOffset,
            poolOffset = poolOff,
            poolEnd = poolOff + poolLen,
            flags = (if (asciiOnly) SLAB_FLAG_ASCII_ONLY else 0) or
                (if (schema.hasNullMask) SLAB_FLAG_HAS_NULL_MASK else 0),
        )
        return Table(schema, SlabAccess.fromBytes(out), newHeader, out, 0L, null)
    }
}
