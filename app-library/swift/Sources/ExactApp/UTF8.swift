// Strict RFC 3629 UTF-8 validation and decoding (works on macOS 14 / iOS 16+ without Foundation).

/// Returns true iff `bytes` is valid UTF-8 (rejects overlong sequences, UTF-16 surrogates, and
/// scalars above U+10FFFF).
internal func isValidUTF8(_ bytes: UnsafeRawBufferPointer) -> Bool {
  let count = bytes.count
  guard count > 0, let base = bytes.baseAddress?.assumingMemoryBound(to: UInt8.self) else {
    return count == 0
  }
  return isValidUTF8(base, count: count)
}

internal func isValidUTF8(_ base: UnsafePointer<UInt8>, count: Int) -> Bool {
  var i = 0
  while i < count {
    let b0 = base[i]
    if b0 < 0x80 {
      i += 1
    } else if b0 >= 0xC2 && b0 <= 0xDF {
      guard i + 1 < count && (base[i + 1] & 0xC0) == 0x80 else { return false }
      i += 2
    } else if b0 >= 0xE0 && b0 <= 0xEF {
      guard i + 2 < count else { return false }
      let b1 = base[i + 1]
      let b2 = base[i + 2]
      guard (b1 & 0xC0) == 0x80 && (b2 & 0xC0) == 0x80 else { return false }
      if b0 == 0xE0 && b1 < 0xA0 { return false }
      if b0 == 0xED && b1 >= 0xA0 { return false }
      i += 3
    } else if b0 >= 0xF0 && b0 <= 0xF4 {
      guard i + 3 < count else { return false }
      let b1 = base[i + 1]
      let b2 = base[i + 2]
      let b3 = base[i + 3]
      guard (b1 & 0xC0) == 0x80 && (b2 & 0xC0) == 0x80 && (b3 & 0xC0) == 0x80 else {
        return false
      }
      if b0 == 0xF0 && b1 < 0x90 { return false }
      if b0 == 0xF4 && b1 > 0x8F { return false }
      i += 4
    } else {
      return false
    }
  }
  return true
}

/// Validates `bytes` as strict UTF-8 and decodes to `String` on every supported OS version.
public func decodeValidUTF8(_ bytes: UnsafeRawBufferPointer) -> String? {
  guard isValidUTF8(bytes) else { return nil }
  if bytes.isEmpty { return "" }
  return String(decoding: bytes.bindMemory(to: UInt8.self), as: UTF8.self)
}

public func decodeValidUTF8(_ bytes: [UInt8]) -> String? {
  bytes.withUnsafeBytes { decodeValidUTF8($0) }
}
