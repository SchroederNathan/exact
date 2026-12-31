package exact.app

/** ChaCha20 generator seeded with the 256 bits of `EXACT_CLOCK`, the same as in `app.rs`. */
internal class ChaChaRandom {
    private val key = IntArray(8)
    private var counter = 0L
    private val buffer = ByteArray(64)
    private var position = buffer.size
    var seeded = false
        private set

    fun reseed(entropy: LongArray) {
        for (i in key.indices) key[i] = key[i].rotateLeft(7) xor entropy[i].toInt()
        counter++
        position = buffer.size
        seeded = true
    }

    fun bytes(count: Int): ByteArray {
        val out = ByteArray(count)
        for (i in out.indices) {
            if (position == buffer.size) refill()
            out[i] = buffer[position++]
        }
        return out
    }

    private fun refill() {
        val state = intArrayOf(0x61707865, 0x3320646e, 0x79622d32, 0x6b206574) + key +
            intArrayOf(counter.toInt(), (counter ushr 32).toInt(), 0x65786163, 0x7433726e)
        counter++
        val x = state.copyOf()
        repeat(10) {
            quarterRound(x, 0, 4, 8, 12)
            quarterRound(x, 1, 5, 9, 13)
            quarterRound(x, 2, 6, 10, 14)
            quarterRound(x, 3, 7, 11, 15)
            quarterRound(x, 0, 5, 10, 15)
            quarterRound(x, 1, 6, 11, 12)
            quarterRound(x, 2, 7, 8, 13)
            quarterRound(x, 3, 4, 9, 14)
        }
        for (i in x.indices) {
            val word = x[i] + state[i]
            for (byte in 0 until 4) buffer[i * 4 + byte] = (word ushr (8 * byte)).toByte()
        }
        position = 0
    }

    private fun quarterRound(x: IntArray, a: Int, b: Int, c: Int, d: Int) {
        x[a] += x[b]
        x[d] = (x[d] xor x[a]).rotateLeft(16)
        x[c] += x[d]
        x[b] = (x[b] xor x[c]).rotateLeft(12)
        x[a] += x[b]
        x[d] = (x[d] xor x[a]).rotateLeft(8)
        x[c] += x[d]
        x[b] = (x[b] xor x[c]).rotateLeft(7)
    }
}
