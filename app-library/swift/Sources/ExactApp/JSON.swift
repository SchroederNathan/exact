// Zero-dependency, Codable-free strict RFC 8259 JSON encoder and decoder (LLP 1279.000 D2).
//
// Matches Exact's declared HTTP source rules: strict RFC 8259 whitespace, string escapes,
// surrogate pairs, valid UTF-8, finite IEEE 754 binary64 numbers (including inside skipped values),
// depth limit 127, unknown object members skipped and validated, duplicate keys last-wins,
// Contract field defaults, and RFC 6901 JSON Pointer error paths (`at /items/1/title`).

/// Maximum JSON container nesting depth (matches `exact_app::json::MAX_DEPTH`).
public let exactJSONMaxDepth = 127

/// Encodes `value` to compact UTF-8 JSON bytes without `Codable` or `Foundation`.
public func encodeJSON<T: ExactJSONEncodable>(_ value: T) throws -> [UInt8] {
  var writer = JSONWriter()
  try value.encodeJSON(into: &writer)
  return writer.bytes
}

/// Encodes `value` to a compact JSON string without `Codable` or `Foundation`.
public func encodeJSONString<T: ExactJSONEncodable>(_ value: T) throws -> String {
  let bytes = try encodeJSON(value)
  return String(decoding: bytes, as: UTF8.self)
}

/// Decodes a UTF-8 JSON byte array into `T` with strict RFC 8259 validation and RFC 6901 paths.
public func decodeJSON<T: ExactJSONDecodable>(_ type: T.Type = T.self, from bytes: [UInt8]) throws
  -> T
{
  try bytes.withUnsafeBytes { raw in
    var reader = JSONReader(raw)
    var path = JSONPath()
    let value = try T.decodeJSON(from: &reader, path: &path)
    try reader.expectEnd(path: path)
    return value
  }
}

/// Decodes a JSON string into `T` with strict RFC 8259 validation and RFC 6901 paths.
public func decodeJSON<T: ExactJSONDecodable>(_ type: T.Type = T.self, from text: String) throws
  -> T
{
  try decodeJSON(type, from: Array(text.utf8))
}

/// Types that encode to JSON for `HTTP.Request.json` and `encodeJSON`.
public protocol ExactJSONEncodable {
  func encodeJSON(into writer: inout JSONWriter) throws
}

/// Types that decode from JSON for `HTTP.Reply.json` and `decodeJSON`.
public protocol ExactJSONDecodable {
  static func decodeJSON(from reader: inout JSONReader, path: inout JSONPath) throws -> Self
}

/// Tracks the current RFC 6901 JSON Pointer path during decoding.
public struct JSONPath: Sendable {
  private enum Segment: Sendable {
    case key(String)
    case index(Int)
  }

  private var segments: [Segment] = []

  public init() {}

  public mutating func pushKey(_ key: String) {
    segments.append(.key(key))
  }

  public mutating func pushIndex(_ index: Int) {
    segments.append(.index(index))
  }

  public mutating func pop() {
    if !segments.isEmpty {
      segments.removeLast()
    }
  }

  public func formatted() -> String {
    if segments.isEmpty { return "/" }
    var out = ""
    for seg in segments {
      out.append("/")
      switch seg {
      case .key(let k):
        for ch in k {
          if ch == "~" {
            out.append("~0")
          } else if ch == "/" {
            out.append("~1")
          } else {
            out.append(ch)
          }
        }
      case .index(let i):
        out.append(String(i))
      }
    }
    return out
  }

  public func error(_ message: String) -> ExactError {
    ExactError.code("E_JSON", "at \(formatted()): \(message)")
  }
}

/// Compact UTF-8 JSON byte writer.
public struct JSONWriter {
  public private(set) var bytes: [UInt8] = []

  public init() {}

  public mutating func writeByte(_ byte: UInt8) {
    bytes.append(byte)
  }

  public mutating func writeRaw(_ ascii: StaticString) {
    ascii.withUTF8Buffer { bytes.append(contentsOf: $0) }
  }

  public mutating func writeRaw(_ text: String) {
    bytes.append(contentsOf: text.utf8)
  }

  public mutating func writeString(_ text: String) {
    bytes.append(0x22)  // "
    for b in text.utf8 {
      switch b {
      case 0x22:
        bytes.append(0x5C)
        bytes.append(0x22)
      case 0x5C:
        bytes.append(0x5C)
        bytes.append(0x5C)
      case 0x08:
        bytes.append(0x5C)
        bytes.append(0x62)
      case 0x0C:
        bytes.append(0x5C)
        bytes.append(0x66)
      case 0x0A:
        bytes.append(0x5C)
        bytes.append(0x6E)
      case 0x0D:
        bytes.append(0x5C)
        bytes.append(0x72)
      case 0x09:
        bytes.append(0x5C)
        bytes.append(0x74)
      case 0x00...0x1F:
        bytes.append(0x5C)
        bytes.append(0x75)
        bytes.append(0x30)
        bytes.append(0x30)
        bytes.append(hexDigit(b >> 4))
        bytes.append(hexDigit(b & 0x0F))
      default:
        bytes.append(b)
      }
    }
    bytes.append(0x22)  // "
  }

  public mutating func writeNumber(_ value: Double) throws {
    guard value.isFinite else {
      throw ExactError.code("E_JSON", "at /: JSON cannot encode a non-finite number")
    }
    if value == 0.0 {
      bytes.append(0x30)  // "0"
      return
    }
    // Emit whole integers without `.0` when exact in Int64 range, matching Rust/JS formatting.
    if value.rounded(.towardZero) == value, value >= -9_007_199_254_740_992.0,
      value <= 9_007_199_254_740_992.0
    {
      bytes.append(contentsOf: String(Int64(value)).utf8)
      return
    }
    bytes.append(contentsOf: String(value).utf8)
  }

  public mutating func writeBool(_ value: Bool) {
    if value {
      writeRaw("true")
    } else {
      writeRaw("false")
    }
  }

  public mutating func writeNull() {
    writeRaw("null")
  }
}

private func hexDigit(_ nibble: UInt8) -> UInt8 {
  nibble < 10 ? (0x30 + nibble) : (0x61 + (nibble - 10))
}

/// Strict RFC 8259 JSON streaming reader over a UTF-8 byte buffer.
public struct JSONReader {
  private let bytes: UnsafeRawBufferPointer
  public private(set) var position: Int = 0
  private var depth: Int = 0

  public init(_ bytes: UnsafeRawBufferPointer) {
    self.bytes = bytes
  }

  public mutating func skipWhitespace() {
    while position < bytes.count {
      let b = bytes[position]
      if b == 0x20 || b == 0x09 || b == 0x0A || b == 0x0D {
        position += 1
      } else {
        break
      }
    }
  }

  public mutating func peek() -> UInt8? {
    skipWhitespace()
    guard position < bytes.count else { return nil }
    return bytes[position]
  }

  public mutating func consumeIf(_ expected: UInt8) -> Bool {
    skipWhitespace()
    guard position < bytes.count, bytes[position] == expected else { return false }
    position += 1
    return true
  }

  public mutating func expect(_ expected: UInt8, path: JSONPath) throws {
    skipWhitespace()
    guard position < bytes.count, bytes[position] == expected else {
      throw path.error("expected `\(UnicodeScalar(expected))`")
    }
    position += 1
  }

  public mutating func expectEnd(path: JSONPath) throws {
    skipWhitespace()
    if position != bytes.count {
      throw path.error("unexpected trailing characters")
    }
  }

  public mutating func enterContainer(path: JSONPath) throws {
    depth += 1
    if depth > exactJSONMaxDepth {
      throw path.error("JSON exceeds maximum nesting depth of \(exactJSONMaxDepth)")
    }
  }

  public mutating func leaveContainer() {
    if depth > 0 { depth -= 1 }
  }

  public mutating func tryConsumeNull() -> Bool {
    skipWhitespace()
    guard bytes.count - position >= 4,
      bytes[position] == 0x6E,  // n
      bytes[position + 1] == 0x75,  // u
      bytes[position + 2] == 0x6C,  // l
      bytes[position + 3] == 0x6C  // l
    else { return false }
    position += 4
    return true
  }

  public mutating func readNull(path: JSONPath) throws {
    guard tryConsumeNull() else {
      throw path.error("expected null")
    }
  }

  public mutating func readBool(path: JSONPath) throws -> Bool {
    skipWhitespace()
    if bytes.count - position >= 4,
      bytes[position] == 0x74,
      bytes[position + 1] == 0x72,
      bytes[position + 2] == 0x75,
      bytes[position + 3] == 0x65
    {
      position += 4
      return true
    }
    if bytes.count - position >= 5,
      bytes[position] == 0x66,
      bytes[position + 1] == 0x61,
      bytes[position + 2] == 0x6C,
      bytes[position + 3] == 0x73,
      bytes[position + 4] == 0x65
    {
      position += 5
      return false
    }
    throw path.error("expected boolean")
  }

  public mutating func readNumber(path: JSONPath) throws -> Double {
    skipWhitespace()
    let start = position
    guard position < bytes.count else {
      throw path.error("expected number")
    }
    if bytes[position] == 0x2D {  // -
      position += 1
    }
    guard position < bytes.count else {
      throw path.error("invalid number")
    }
    if bytes[position] == 0x30 {  // 0
      position += 1
      if position < bytes.count, bytes[position] >= 0x30 && bytes[position] <= 0x39 {
        throw path.error("leading zero in number")
      }
    } else if bytes[position] >= 0x31 && bytes[position] <= 0x39 {
      while position < bytes.count, bytes[position] >= 0x30 && bytes[position] <= 0x39 {
        position += 1
      }
    } else {
      throw path.error("expected number")
    }
    if position < bytes.count && bytes[position] == 0x2E {  // .
      position += 1
      let fracStart = position
      while position < bytes.count, bytes[position] >= 0x30 && bytes[position] <= 0x39 {
        position += 1
      }
      if position == fracStart {
        throw path.error("expected digit after decimal point")
      }
    }
    if position < bytes.count && (bytes[position] == 0x65 || bytes[position] == 0x45) {
      position += 1
      if position < bytes.count && (bytes[position] == 0x2B || bytes[position] == 0x2D) {
        position += 1
      }
      let expStart = position
      while position < bytes.count, bytes[position] >= 0x30 && bytes[position] <= 0x39 {
        position += 1
      }
      if position == expStart {
        throw path.error("expected digit in exponent")
      }
    }
    let slice = UnsafeRawBufferPointer(rebasing: bytes[start..<position])
    let text = String(decoding: slice.bindMemory(to: UInt8.self), as: UTF8.self)
    guard let value = Double(text), value.isFinite else {
      throw path.error("number is out of range")
    }
    return value
  }

  public mutating func readString(path: JSONPath) throws -> String {
    skipWhitespace()
    guard position < bytes.count, bytes[position] == 0x22 else {
      throw path.error("expected string")
    }
    position += 1
    let start = position
    var hasEscape = false
    while position < bytes.count {
      let b = bytes[position]
      if b == 0x22 {  // "
        let end = position
        position += 1
        if !hasEscape {
          let raw = UnsafeRawBufferPointer(rebasing: bytes[start..<end])
          guard let decoded = decodeValidUTF8(raw) else {
            throw path.error("invalid UTF-8 in string")
          }
          return decoded
        }
        return try decodeEscapedString(start: start, end: end, path: path)
      }
      if b < 0x20 {
        throw path.error("unescaped control character in string")
      }
      if b == 0x5C {  // \
        hasEscape = true
        position += 1
        guard position < bytes.count else {
          throw path.error("unterminated escape sequence")
        }
        position += 1
        continue
      }
      position += 1
    }
    throw path.error("unterminated string")
  }

  private func decodeEscapedString(start: Int, end: Int, path: JSONPath) throws -> String {
    var out: [UInt8] = []
    out.reserveCapacity(end - start)
    var i = start
    while i < end {
      let b = bytes[i]
      if b != 0x5C {
        if b < 0x20 { throw path.error("unescaped control character in string") }
        let chunkStart = i
        while i < end && bytes[i] != 0x5C {
          if bytes[i] < 0x20 { throw path.error("unescaped control character in string") }
          i += 1
        }
        let chunk = UnsafeRawBufferPointer(rebasing: bytes[chunkStart..<i])
        guard isValidUTF8(chunk) else { throw path.error("invalid UTF-8 in string") }
        out.append(contentsOf: chunk)
        continue
      }
      i += 1
      guard i < end else { throw path.error("unterminated escape sequence") }
      let esc = bytes[i]
      i += 1
      switch esc {
      case 0x22: out.append(0x22)
      case 0x5C: out.append(0x5C)
      case 0x2F: out.append(0x2F)
      case 0x62: out.append(0x08)
      case 0x66: out.append(0x0C)
      case 0x6E: out.append(0x0A)
      case 0x72: out.append(0x0D)
      case 0x74: out.append(0x09)
      case 0x75:
        guard let hi = parseHex4(at: i, end: end) else {
          throw path.error("invalid \\uXXXX escape")
        }
        i += 4
        var scalarVal = UInt32(hi)
        if hi >= 0xD800 && hi <= 0xDBFF {
          guard i + 6 <= end, bytes[i] == 0x5C, bytes[i + 1] == 0x75,
            let lo = parseHex4(at: i + 2, end: end),
            lo >= 0xDC00 && lo <= 0xDFFF
          else {
            throw path.error("unpaired UTF-16 high surrogate")
          }
          i += 6
          scalarVal = 0x10000 + ((UInt32(hi - 0xD800) << 10) | UInt32(lo - 0xDC00))
        } else if hi >= 0xDC00 && hi <= 0xDFFF {
          throw path.error("unpaired UTF-16 low surrogate")
        }
        guard let scalar = UnicodeScalar(scalarVal) else {
          throw path.error("invalid Unicode scalar")
        }
        for u in scalar.utf8 { out.append(u) }
      default:
        throw path.error("invalid escape sequence")
      }
    }
    return String(decoding: out, as: UTF8.self)
  }

  private func parseHex4(at offset: Int, end: Int) -> UInt16? {
    guard offset + 4 <= end else { return nil }
    var value: UInt16 = 0
    for k in 0..<4 {
      let b = bytes[offset + k]
      let digit: UInt16
      if b >= 0x30 && b <= 0x39 {
        digit = UInt16(b - 0x30)
      } else if b >= 0x61 && b <= 0x66 {
        digit = UInt16(b - 0x61 + 10)
      } else if b >= 0x41 && b <= 0x46 {
        digit = UInt16(b - 0x41 + 10)
      } else {
        return nil
      }
      value = (value << 4) | digit
    }
    return value
  }

  /// Reads a JSON object, calling `visit(key, &reader, &path)` for every member.
  public mutating func readObject(
    path: inout JSONPath,
    _ visit: (String, inout JSONReader, inout JSONPath) throws -> Void
  ) throws {
    try expect(0x7B, path: path)  // {
    try enterContainer(path: path)
    defer { leaveContainer() }
    if consumeIf(0x7D) { return }  // }
    while true {
      let key = try readString(path: path)
      try expect(0x3A, path: path)  // :
      path.pushKey(key)
      do {
        try visit(key, &self, &path)
      } catch {
        path.pop()
        throw error
      }
      path.pop()
      if consumeIf(0x2C) { continue }  // ,
      try expect(0x7D, path: path)  // }
      return
    }
  }

  /// Reads a JSON array, calling `visit(index, &reader, &path)` for every element.
  public mutating func readArray(
    path: inout JSONPath,
    _ visit: (Int, inout JSONReader, inout JSONPath) throws -> Void
  ) throws {
    try expect(0x5B, path: path)  // [
    try enterContainer(path: path)
    defer { leaveContainer() }
    if consumeIf(0x5D) { return }  // ]
    var index = 0
    while true {
      path.pushIndex(index)
      do {
        try visit(index, &self, &path)
      } catch {
        path.pop()
        throw error
      }
      path.pop()
      index += 1
      if consumeIf(0x2C) { continue }  // ,
      try expect(0x5D, path: path)  // ]
      return
    }
  }

  /// Skips and strictly validates any JSON value (including UTF-8, numbers, and depth).
  public mutating func skipValue(path: inout JSONPath) throws {
    guard let b = peek() else {
      throw path.error("unexpected end of JSON")
    }
    switch b {
    case 0x7B:  // {
      try readObject(path: &path) { _, r, p in
        try r.skipValue(path: &p)
      }
    case 0x5B:  // [
      try readArray(path: &path) { _, r, p in
        try r.skipValue(path: &p)
      }
    case 0x22:  // "
      _ = try readString(path: path)
    case 0x74, 0x66:  // t, f
      _ = try readBool(path: path)
    case 0x6E:  // n
      try readNull(path: path)
    default:
      _ = try readNumber(path: path)
    }
  }

  /// Captures a bookmark to re-read an object when decoding a tagged enum whose `"$"` tag arrives
  /// after payload fields.
  public func save() -> (Int, Int) {
    (position, depth)
  }

  public mutating func restore(_ mark: (Int, Int)) {
    position = mark.0
    depth = mark.1
  }
}

// MARK: - Primitive and container conformances

extension Double: ExactJSONEncodable, ExactJSONDecodable {
  public func encodeJSON(into writer: inout JSONWriter) throws {
    try writer.writeNumber(self)
  }

  public static func decodeJSON(from reader: inout JSONReader, path: inout JSONPath) throws
    -> Double
  {
    try reader.readNumber(path: path)
  }
}

extension Bool: ExactJSONEncodable, ExactJSONDecodable {
  public func encodeJSON(into writer: inout JSONWriter) throws {
    writer.writeBool(self)
  }

  public static func decodeJSON(from reader: inout JSONReader, path: inout JSONPath) throws -> Bool
  {
    try reader.readBool(path: path)
  }
}

extension String: ExactJSONEncodable, ExactJSONDecodable {
  public func encodeJSON(into writer: inout JSONWriter) throws {
    writer.writeString(self)
  }

  public static func decodeJSON(from reader: inout JSONReader, path: inout JSONPath) throws
    -> String
  {
    try reader.readString(path: path)
  }
}

extension ExactUnit: ExactJSONEncodable, ExactJSONDecodable {
  public func encodeJSON(into writer: inout JSONWriter) throws {
    writer.writeNull()
  }

  public static func decodeJSON(from reader: inout JSONReader, path: inout JSONPath) throws
    -> ExactUnit
  {
    try reader.readNull(path: path)
    return ExactUnit()
  }
}

extension Optional: ExactJSONEncodable where Wrapped: ExactJSONEncodable {
  public func encodeJSON(into writer: inout JSONWriter) throws {
    switch self {
    case .none:
      writer.writeNull()
    case .some(let value):
      try value.encodeJSON(into: &writer)
    }
  }
}

extension Optional: ExactJSONDecodable where Wrapped: ExactJSONDecodable {
  public static func decodeJSON(from reader: inout JSONReader, path: inout JSONPath) throws
    -> Wrapped?
  {
    if reader.tryConsumeNull() {
      return nil
    }
    return try Wrapped.decodeJSON(from: &reader, path: &path)
  }
}

extension Array: ExactJSONEncodable where Element: ExactJSONEncodable {
  public func encodeJSON(into writer: inout JSONWriter) throws {
    writer.writeByte(0x5B)  // [
    for (index, item) in self.enumerated() {
      if index != 0 { writer.writeByte(0x2C) }
      try item.encodeJSON(into: &writer)
    }
    writer.writeByte(0x5D)  // ]
  }
}

extension Array: ExactJSONDecodable where Element: ExactJSONDecodable {
  public static func decodeJSON(from reader: inout JSONReader, path: inout JSONPath) throws
    -> [Element]
  {
    var items: [Element] = []
    try reader.readArray(path: &path) { _, r, p in
      items.append(try Element.decodeJSON(from: &r, path: &p))
    }
    return items
  }
}
