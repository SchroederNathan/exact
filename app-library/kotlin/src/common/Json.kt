// Zero-dependency strict RFC 8259 JSON encoder and decoder for generated Contract types
// (LLP 1279 D1, D6). Shared unchanged between JVM/Android and Kotlin/Wasm.
package exact.app

/** Maximum JSON container nesting depth matching Rust and Swift SDKs. */
const val EXACT_JSON_MAX_DEPTH: Int = 127

/** Encodes a Contract value into strict RFC 8259 JSON. */
interface ExactJsonEncoder<in T> {
    fun encodeJson(value: T, writer: JsonWriter)
}

/** Decodes a Contract value from strict RFC 8259 JSON with RFC 6901 error paths. */
interface ExactJsonDecoder<out T> {
    fun decodeJson(reader: JsonReader, path: JsonPath): T
}

/** Combined JSON encoder and decoder implemented by generated Contract companion objects. */
interface ExactJsonCodec<T> : ExactJsonEncoder<T>, ExactJsonDecoder<T>

/** Encodes [value] to strict UTF-8 RFC 8259 JSON bytes. */
fun <T> encodeJsonBytes(encoder: ExactJsonEncoder<T>, value: T): ByteArray {
    val writer = JsonWriter()
    encoder.encodeJson(value, writer)
    return writer.toByteArray()
}

/** Encodes [value] to a strict RFC 8259 JSON string. */
fun <T> encodeJson(encoder: ExactJsonEncoder<T>, value: T): String =
    encodeJsonBytes(encoder, value).decodeToString()

/** Decodes strict UTF-8 RFC 8259 JSON bytes into [T], throwing [ExactError] (`E_JSON`) on error. */
fun <T> decodeJson(decoder: ExactJsonDecoder<T>, bytes: ByteArray): T {
    val reader = JsonReader(bytes)
    val path = JsonPath()
    val value = decoder.decodeJson(reader, path)
    reader.expectEnd(path)
    return value
}

/** Decodes a strict RFC 8259 JSON string into [T], throwing [ExactError] (`E_JSON`) on error. */
fun <T> decodeJson(decoder: ExactJsonDecoder<T>, text: String): T =
    decodeJson(decoder, text.encodeToByteArray())

/** RFC 6901 JSON Pointer path tracker for precise `E_JSON` diagnostics. */
class JsonPath {
    private val segments = ArrayList<String>(8)

    fun pushKey(key: String) {
        segments.add(key)
    }

    fun pushIndex(index: Int) {
        segments.add(index.toString())
    }

    fun pop() {
        if (segments.isNotEmpty()) segments.removeAt(segments.lastIndex)
    }

    fun pointer(): String {
        if (segments.isEmpty()) return ""
        val sb = StringBuilder()
        for (seg in segments) {
            sb.append('/')
            for (i in 0 until seg.length) {
                when (val ch = seg[i]) {
                    '~' -> sb.append("~0")
                    '/' -> sb.append("~1")
                    else -> sb.append(ch)
                }
            }
        }
        return sb.toString()
    }

    fun error(detail: String): ExactError {
        val ptr = pointer()
        val msg = if (ptr.isEmpty()) detail else "$ptr: $detail"
        return ExactError.code("E_JSON", msg)
    }
}

/** Streaming UTF-8 JSON writer rejecting non-finite floating-point numbers. */
class JsonWriter(initialCapacity: Int = 256) {
    private val out = ByteBuilder(initialCapacity)

    fun writeByte(b: Int) {
        out.putByte(b)
    }

    fun writeRaw(ascii: String) {
        out.ensure(ascii.length)
        for (i in 0 until ascii.length) {
            out.putByte(ascii[i].code)
        }
    }

    fun writeNull() {
        writeRaw("null")
    }

    fun writeBool(value: Boolean) {
        writeRaw(if (value) "true" else "false")
    }

    fun writeNumber(value: Double) {
        if (!value.isFinite()) {
            throw ExactError.code("E_JSON", "cannot encode non-finite number in JSON")
        }
        if (value == 0.0) {
            out.putByte('0'.code)
            return
        }
        val asLong = value.toLong()
        if (value >= -9_007_199_254_740_992.0 &&
            value <= 9_007_199_254_740_992.0 &&
            asLong.toDouble() == value
        ) {
            writeRaw(asLong.toString())
            return
        }
        writeRaw(value.toString())
    }

    fun writeString(value: String) {
        out.putByte('"'.code)
        val utf8 = value.encodeToByteArray()
        for (i in utf8.indices) {
            val b = utf8[i].toInt() and 0xff
            when (b) {
                0x22 -> writeRaw("\\\"")
                0x5c -> writeRaw("\\\\")
                0x08 -> writeRaw("\\b")
                0x0c -> writeRaw("\\f")
                0x0a -> writeRaw("\\n")
                0x0d -> writeRaw("\\r")
                0x09 -> writeRaw("\\t")
                in 0x00..0x1f -> {
                    writeRaw("\\u00")
                    out.putByte(hexChar(b ushr 4))
                    out.putByte(hexChar(b and 0x0f))
                }
                else -> out.putByte(b)
            }
        }
        out.putByte('"'.code)
    }

    fun toByteArray(): ByteArray = out.toByteArray()
}

private fun hexChar(nibble: Int): Int =
    if (nibble < 10) '0'.code + nibble else 'a'.code + (nibble - 10)

/** Strict RFC 8259 streaming JSON reader over UTF-8 bytes. */
class JsonReader(private val bytes: ByteArray) {
    var pos: Int = 0
        private set
    private var depth: Int = 0

    fun save(): Long = (pos.toLong() shl 32) or (depth.toLong() and 0xffff_ffffL)

    fun restore(mark: Long) {
        pos = (mark ushr 32).toInt()
        depth = (mark and 0xffff_ffffL).toInt()
    }

    fun skipWhitespace() {
        while (pos < bytes.size) {
            val b = bytes[pos].toInt() and 0xff
            if (b == 0x20 || b == 0x09 || b == 0x0a || b == 0x0d) {
                pos++
            } else {
                break
            }
        }
    }

    fun peek(): Int {
        skipWhitespace()
        return if (pos < bytes.size) (bytes[pos].toInt() and 0xff) else -1
    }

    fun consumeIf(expected: Int): Boolean {
        skipWhitespace()
        if (pos < bytes.size && (bytes[pos].toInt() and 0xff) == expected) {
            pos++
            return true
        }
        return false
    }

    fun expect(expected: Int, path: JsonPath) {
        skipWhitespace()
        if (pos >= bytes.size || (bytes[pos].toInt() and 0xff) != expected) {
            throw path.error("expected `${expected.toChar()}`")
        }
        pos++
    }

    fun expectEnd(path: JsonPath) {
        skipWhitespace()
        if (pos != bytes.size) {
            throw path.error("unexpected trailing characters")
        }
    }

    private fun enterContainer(path: JsonPath) {
        depth++
        if (depth > EXACT_JSON_MAX_DEPTH) {
            throw path.error("JSON exceeds maximum nesting depth of $EXACT_JSON_MAX_DEPTH")
        }
    }

    private fun leaveContainer() {
        if (depth > 0) depth--
    }

    fun tryConsumeNull(): Boolean {
        skipWhitespace()
        if (bytes.size - pos >= 4 &&
            bytes[pos] == 'n'.code.toByte() &&
            bytes[pos + 1] == 'u'.code.toByte() &&
            bytes[pos + 2] == 'l'.code.toByte() &&
            bytes[pos + 3] == 'l'.code.toByte()
        ) {
            pos += 4
            return true
        }
        return false
    }

    fun readNull(path: JsonPath) {
        if (!tryConsumeNull()) throw path.error("expected null")
    }

    fun readBool(path: JsonPath): Boolean {
        skipWhitespace()
        if (bytes.size - pos >= 4 &&
            bytes[pos] == 't'.code.toByte() &&
            bytes[pos + 1] == 'r'.code.toByte() &&
            bytes[pos + 2] == 'u'.code.toByte() &&
            bytes[pos + 3] == 'e'.code.toByte()
        ) {
            pos += 4
            return true
        }
        if (bytes.size - pos >= 5 &&
            bytes[pos] == 'f'.code.toByte() &&
            bytes[pos + 1] == 'a'.code.toByte() &&
            bytes[pos + 2] == 'l'.code.toByte() &&
            bytes[pos + 3] == 's'.code.toByte() &&
            bytes[pos + 4] == 'e'.code.toByte()
        ) {
            pos += 5
            return false
        }
        throw path.error("expected boolean")
    }

    fun readNumber(path: JsonPath): Double {
        skipWhitespace()
        val start = pos
        if (pos >= bytes.size) throw path.error("expected number")
        if (bytes[pos] == '-'.code.toByte()) pos++
        if (pos >= bytes.size) throw path.error("expected digit in number")
        val first = bytes[pos].toInt() and 0xff
        when (first) {
            '0'.code -> pos++
            in '1'.code..'9'.code -> {
                pos++
                while (pos < bytes.size && (bytes[pos].toInt() and 0xff) in '0'.code..'9'.code) {
                    pos++
                }
            }
            else -> throw path.error("expected number")
        }
        if (pos < bytes.size && bytes[pos] == '.'.code.toByte()) {
            pos++
            val fracStart = pos
            while (pos < bytes.size && (bytes[pos].toInt() and 0xff) in '0'.code..'9'.code) {
                pos++
            }
            if (pos == fracStart) throw path.error("expected fractional digits in number")
        }
        if (pos < bytes.size && (bytes[pos] == 'e'.code.toByte() || bytes[pos] == 'E'.code.toByte())) {
            pos++
            if (pos < bytes.size && (bytes[pos] == '+'.code.toByte() || bytes[pos] == '-'.code.toByte())) {
                pos++
            }
            val expStart = pos
            while (pos < bytes.size && (bytes[pos].toInt() and 0xff) in '0'.code..'9'.code) {
                pos++
            }
            if (pos == expStart) throw path.error("expected exponent digits in number")
        }
        val text = bytes.decodeToString(start, pos)
        val parsed = text.toDoubleOrNull() ?: throw path.error("invalid number")
        if (!parsed.isFinite()) throw path.error("number out of finite IEEE-754 range")
        return parsed
    }

    fun readString(path: JsonPath): String {
        skipWhitespace()
        if (pos >= bytes.size || bytes[pos] != '"'.code.toByte()) {
            throw path.error("expected string")
        }
        pos++
        val start = pos
        var hasEscape = false
        while (pos < bytes.size) {
            val b = bytes[pos].toInt() and 0xff
            if (b == '"'.code) {
                val end = pos
                pos++
                if (!hasEscape) {
                    return decodeStrictUtf8(bytes, start, end, path)
                }
                break
            }
            if (b == '\\'.code) {
                hasEscape = true
                pos = start
                return readEscapedString(path)
            }
            if (b < 0x20) {
                throw path.error("unescaped control character in JSON string")
            }
            pos++
        }
        throw path.error("unterminated JSON string")
    }

    private fun readEscapedString(path: JsonPath): String {
        val sb = StringBuilder()
        var chunkStart = pos
        while (pos < bytes.size) {
            val b = bytes[pos].toInt() and 0xff
            when {
                b == '"'.code -> {
                    if (pos > chunkStart) sb.append(decodeStrictUtf8(bytes, chunkStart, pos, path))
                    pos++
                    return sb.toString()
                }
                b == '\\'.code -> {
                    if (pos > chunkStart) sb.append(decodeStrictUtf8(bytes, chunkStart, pos, path))
                    pos++
                    if (pos >= bytes.size) throw path.error("unterminated escape sequence")
                    when (val esc = bytes[pos++].toInt() and 0xff) {
                        '"'.code -> sb.append('"')
                        '\\'.code -> sb.append('\\')
                        '/'.code -> sb.append('/')
                        'b'.code -> sb.append('\b')
                        'f'.code -> sb.append('\u000C')
                        'n'.code -> sb.append('\n')
                        'r'.code -> sb.append('\r')
                        't'.code -> sb.append('\t')
                        'u'.code -> {
                            val codeUnit = readHex4(path)
                            if (codeUnit in 0xd800..0xdbff) {
                                if (pos + 2 > bytes.size ||
                                    bytes[pos] != '\\'.code.toByte() ||
                                    bytes[pos + 1] != 'u'.code.toByte()
                                ) {
                                    throw path.error("unpaired high surrogate in JSON string")
                                }
                                pos += 2
                                val low = readHex4(path)
                                if (low !in 0xdc00..0xdfff) {
                                    throw path.error("invalid low surrogate in JSON string")
                                }
                                sb.append(codeUnit.toChar())
                                sb.append(low.toChar())
                            } else if (codeUnit in 0xdc00..0xdfff) {
                                throw path.error("unpaired low surrogate in JSON string")
                            } else {
                                sb.append(codeUnit.toChar())
                            }
                        }
                        else -> throw path.error("invalid escape sequence `\\${esc.toChar()}`")
                    }
                    chunkStart = pos
                }
                b < 0x20 -> throw path.error("unescaped control character in JSON string")
                else -> pos++
            }
        }
        throw path.error("unterminated JSON string")
    }

    private fun readHex4(path: JsonPath): Int {
        if (bytes.size - pos < 4) throw path.error("truncated \\u escape")
        var v = 0
        for (i in 0 until 4) {
            val c = bytes[pos++].toInt() and 0xff
            val d = when (c) {
                in '0'.code..'9'.code -> c - '0'.code
                in 'a'.code..'f'.code -> c - 'a'.code + 10
                in 'A'.code..'F'.code -> c - 'A'.code + 10
                else -> throw path.error("invalid hex digit in \\u escape")
            }
            v = (v shl 4) or d
        }
        return v
    }

    fun readObject(path: JsonPath, visit: (key: String, reader: JsonReader, path: JsonPath) -> Unit) {
        expect('{'.code, path)
        enterContainer(path)
        try {
            if (consumeIf('}'.code)) return
            while (true) {
                val key = readString(path)
                expect(':'.code, path)
                path.pushKey(key)
                try {
                    visit(key, this, path)
                } finally {
                    path.pop()
                }
                if (consumeIf(','.code)) continue
                expect('}'.code, path)
                return
            }
        } finally {
            leaveContainer()
        }
    }

    fun readArray(path: JsonPath, visit: (index: Int, reader: JsonReader, path: JsonPath) -> Unit) {
        expect('['.code, path)
        enterContainer(path)
        try {
            if (consumeIf(']'.code)) return
            var idx = 0
            while (true) {
                path.pushIndex(idx)
                try {
                    visit(idx, this, path)
                } finally {
                    path.pop()
                }
                idx++
                if (consumeIf(','.code)) continue
                expect(']'.code, path)
                return
            }
        } finally {
            leaveContainer()
        }
    }

    fun skipValue(path: JsonPath) {
        when (peek()) {
            -1 -> throw path.error("unexpected end of JSON")
            '{'.code -> readObject(path) { _, r, p -> r.skipValue(p) }
            '['.code -> readArray(path) { _, r, p -> r.skipValue(p) }
            '"'.code -> readString(path)
            't'.code, 'f'.code -> readBool(path)
            'n'.code -> readNull(path)
            else -> readNumber(path)
        }
    }
}

private fun decodeStrictUtf8(bytes: ByteArray, start: Int, end: Int, path: JsonPath): String {
    return try {
        bytes.decodeToString(start, end, throwOnInvalidSequence = true)
    } catch (_: Exception) {
        throw path.error("invalid UTF-8 in JSON string")
    }
}

/** Primitive and container JSON codecs used by generated `ExactTypes.kt` and app code. */
object JsonCodecs {
    val number: ExactJsonCodec<Double> = object : ExactJsonCodec<Double> {
        override fun encodeJson(value: Double, writer: JsonWriter) = writer.writeNumber(value)
        override fun decodeJson(reader: JsonReader, path: JsonPath): Double = reader.readNumber(path)
    }

    val bool: ExactJsonCodec<Boolean> = object : ExactJsonCodec<Boolean> {
        override fun encodeJson(value: Boolean, writer: JsonWriter) = writer.writeBool(value)
        override fun decodeJson(reader: JsonReader, path: JsonPath): Boolean = reader.readBool(path)
    }

    val string: ExactJsonCodec<String> = object : ExactJsonCodec<String> {
        override fun encodeJson(value: String, writer: JsonWriter) = writer.writeString(value)
        override fun decodeJson(reader: JsonReader, path: JsonPath): String = reader.readString(path)
    }

    val unit: ExactJsonCodec<Unit> = object : ExactJsonCodec<Unit> {
        override fun encodeJson(value: Unit, writer: JsonWriter) = writer.writeNull()
        override fun decodeJson(reader: JsonReader, path: JsonPath) = reader.readNull(path)
    }

    fun <T : Any> nullable(inner: ExactJsonCodec<T>): ExactJsonCodec<T?> =
        object : ExactJsonCodec<T?> {
            override fun encodeJson(value: T?, writer: JsonWriter) {
                if (value == null) writer.writeNull() else inner.encodeJson(value, writer)
            }

            override fun decodeJson(reader: JsonReader, path: JsonPath): T? {
                if (reader.tryConsumeNull()) return null
                return inner.decodeJson(reader, path)
            }
        }

    fun <T> list(elem: ExactJsonCodec<T>): ExactJsonCodec<List<T>> =
        object : ExactJsonCodec<List<T>> {
            override fun encodeJson(value: List<T>, writer: JsonWriter) {
                writer.writeByte('['.code)
                for (i in value.indices) {
                    if (i != 0) writer.writeByte(','.code)
                    elem.encodeJson(value[i], writer)
                }
                writer.writeByte(']'.code)
            }

            override fun decodeJson(reader: JsonReader, path: JsonPath): List<T> {
                val out = ArrayList<T>()
                reader.readArray(path) { _, r, p ->
                    out.add(elem.decodeJson(r, p))
                }
                return out
            }
        }

    fun <T : Any, Ref> table(
        schema: RowSchema<T, Ref>,
        rowCodec: ExactJsonCodec<T>,
    ): ExactJsonCodec<Table<T>> = object : ExactJsonCodec<Table<T>> {
        override fun encodeJson(value: Table<T>, writer: JsonWriter) {
            writer.writeByte('['.code)
            val n = value.size
            for (i in 0 until n) {
                if (i != 0) writer.writeByte(','.code)
                rowCodec.encodeJson(value.rowAt(i), writer)
            }
            writer.writeByte(']'.code)
        }

        override fun decodeJson(reader: JsonReader, path: JsonPath): Table<T> {
            val builder = TableBuilder(schema)
            reader.readArray(path) { _, r, p ->
                builder.push(rowCodec.decodeJson(r, p))
            }
            return builder.finish()
        }
    }
}
