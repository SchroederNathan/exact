/// ChaCha20 generator seeded with the 256 bits of `EXACT_CLOCK`, the same as in `app.rs`.
struct ChaChaRandom {
  private var key = [UInt32](repeating: 0, count: 8)
  private var counter: UInt64 = 0
  private var buffer: [UInt8] = []
  private var position = 0
  private(set) var seeded = false

  mutating func reseed(_ entropy: [UInt32]) {
    for i in 0..<8 {
      key[i] = (key[i] << 7 | key[i] >> 25) ^ entropy[i]
    }
    counter &+= 1
    buffer = []
    position = 0
    seeded = true
  }

  mutating func bytes(_ count: Int) -> [UInt8] {
    var out: [UInt8] = []
    out.reserveCapacity(count)
    while out.count < count {
      if position == buffer.count { refill() }
      let take = min(buffer.count - position, count - out.count)
      out.append(contentsOf: buffer[position..<position + take])
      position += take
    }
    return out
  }

  private mutating func refill() {
    let state: [UInt32] =
      [0x6170_7865, 0x3320_646e, 0x7962_2d32, 0x6b20_6574] + key + [
        UInt32(truncatingIfNeeded: counter), UInt32(truncatingIfNeeded: counter >> 32),
        0x6578_6163, 0x7433_726e,
      ]
    counter &+= 1
    var x = state
    for _ in 0..<10 {
      Self.quarterRound(&x, 0, 4, 8, 12)
      Self.quarterRound(&x, 1, 5, 9, 13)
      Self.quarterRound(&x, 2, 6, 10, 14)
      Self.quarterRound(&x, 3, 7, 11, 15)
      Self.quarterRound(&x, 0, 5, 10, 15)
      Self.quarterRound(&x, 1, 6, 11, 12)
      Self.quarterRound(&x, 2, 7, 8, 13)
      Self.quarterRound(&x, 3, 4, 9, 14)
    }
    buffer = []
    buffer.reserveCapacity(64)
    for i in 0..<16 {
      let word = x[i] &+ state[i]
      for shift in stride(from: UInt32(0), to: 32, by: 8) {
        buffer.append(UInt8(truncatingIfNeeded: word >> shift))
      }
    }
    position = 0
  }

  private static func quarterRound(_ x: inout [UInt32], _ a: Int, _ b: Int, _ c: Int, _ d: Int) {
    func rotate(_ value: UInt32, _ n: UInt32) -> UInt32 { value << n | value >> (32 - n) }
    x[a] = x[a] &+ x[b]
    x[d] = rotate(x[d] ^ x[a], 16)
    x[c] = x[c] &+ x[d]
    x[b] = rotate(x[b] ^ x[c], 12)
    x[a] = x[a] &+ x[b]
    x[d] = rotate(x[d] ^ x[a], 8)
    x[c] = x[c] &+ x[d]
    x[b] = rotate(x[b] ^ x[c], 7)
  }
}
