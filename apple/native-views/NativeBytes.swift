import Foundation

// Contract bytes cross the data boundary as canonical base64, or as 0xfe sidecar frames beside
// JSON (`@<index>` placeholders) for compiled calls. Convert only schema fields that declare bytes.
private indirect enum ExactByteLayout {
  case bytes
  case list(ExactByteLayout)
  case record([String: ExactByteLayout])

  private static let sidecarMark: UInt8 = 0xfe

  private static func splitSidecars(_ data: Data) -> ([Data]?, Data) {
    guard data.first == sidecarMark, data.count >= 5 else { return (nil, data) }
    var at = data.startIndex + 1
    func readU32() -> Int? {
      guard at + 4 <= data.endIndex else { return nil }
      let v =
        UInt32(data[at])
        | (UInt32(data[at + 1]) << 8)
        | (UInt32(data[at + 2]) << 16)
        | (UInt32(data[at + 3]) << 24)
      at += 4
      return Int(v)
    }
    guard let count = readU32() else { return (nil, data) }
    var arrays: [Data] = []
    arrays.reserveCapacity(count)
    for _ in 0..<count {
      guard let len = readU32(), at + len <= data.endIndex else { return (nil, data) }
      arrays.append(data[at..<(at + len)])
      at += len
    }
    return (arrays, data[at..<data.endIndex])
  }

  private static func frameSidecars(_ arrays: [Data], _ json: Data) -> Data {
    var out = Data(capacity: 5 + arrays.reduce(0) { $0 + 4 + $1.count } + json.count)
    out.append(sidecarMark)
    var count = UInt32(arrays.count).littleEndian
    withUnsafeBytes(of: &count) { out.append(contentsOf: $0) }
    for item in arrays {
      var len = UInt32(item.count).littleEndian
      withUnsafeBytes(of: &len) { out.append(contentsOf: $0) }
      out.append(item)
    }
    out.append(json)
    return out
  }

  // A single byte buffer needs no intermediate array of JSON numbers.
  nonisolated static func argument(_ data: Data, named key: String) async throws -> [UInt8] {
    let (arrays, json) = splitSidecars(data)
    let object = try JSONSerialization.jsonObject(with: json) as? [String: Any]
    return try decode(object?[key], arrays)
  }

  // A single byte result needs no intermediate array of JSON numbers.
  static func reply(_ bytes: [UInt8], beside: Bool = false) -> Data {
    if beside { return frameSidecars([Data(bytes)], Data("\"@0\"".utf8)) }
    return Data("\"\(Data(bytes).base64EncodedString())\"".utf8)
  }

  private static func decode(_ value: Any?, _ arrays: [Data]?) throws -> [UInt8] {
    guard let text = value as? String else {
      throw ModuleCallError.declaredRefusal(reason: "Invalid bytes in native call")
    }
    if let arrays, text.hasPrefix("@"), let idx = Int(text.dropFirst()),
      arrays.indices.contains(idx)
    {
      return Array(arrays[idx])
    }
    guard let data = Data(base64Encoded: text), data.base64EncodedString() == text
    else { throw ModuleCallError.declaredRefusal(reason: "Invalid bytes in native call") }
    return Array(data)
  }

  func transcode(_ data: Data, toProvider: Bool, beside: Bool = false) throws -> Data {
    let (arrays, json) = toProvider ? Self.splitSidecars(data) : (nil, data)
    let value = try JSONSerialization.jsonObject(with: json, options: [.fragmentsAllowed])
    var outArrays: [Data] = []
    let converted = try convert(
      value, toProvider, arrays, !toProvider && beside ? { outArrays.append($0) } : nil,
      &outArrays)
    let encoded = try JSONSerialization.data(
      withJSONObject: converted, options: [.fragmentsAllowed])
    return (!toProvider && beside && !outArrays.isEmpty)
      ? Self.frameSidecars(outArrays, encoded) : encoded
  }

  private func convert(
    _ value: Any, _ toProvider: Bool, _ arrays: [Data]?,
    _ push: ((Data) -> Void)?, _ outArrays: inout [Data]
  ) throws -> Any {
    if value is NSNull { return value }
    switch self {
    case .bytes:
      if toProvider { return try Self.decode(value, arrays) }
      if let bytes = value as? [UInt8] {
        if push != nil {
          let idx = outArrays.count
          outArrays.append(Data(bytes))
          return "@\(idx)"
        }
        return Data(bytes).base64EncodedString()
      }
    case .list(let item):
      if let items = value as? [Any] {
        return try items.map { try item.convert($0, toProvider, arrays, push, &outArrays) }
      }
    case .record(let fields):
      if var object = value as? [String: Any] {
        for (name, field) in fields {
          if let child = object[name] {
            object[name] = try field.convert(child, toProvider, arrays, push, &outArrays)
          }
        }
        return object
      }
    }
    throw ModuleCallError.declaredRefusal(reason: "Invalid bytes in native call")
  }
}
