// HTTP requests executed by Exact on behalf of a call or session (LLP 1279.000 D3).

public enum HTTP {
  public struct Header: Equatable, Sendable {
    public let name: String
    public let value: String

    public init(name: String, value: String) {
      self.name = name
      self.value = value
    }
  }

  public enum Timeout: Equatable, Sendable {
    /// Ends only silence, not a long transfer.
    case idle
    /// No time limit.
    case none
    /// Ends the request after this many milliseconds in all.
    case milliseconds(UInt64)
  }

  public struct Request: Equatable, Sendable {
    public let method: String
    public let url: String
    public let headers: [Header]
    public let body: [UInt8]?
    public let timeout: Timeout

    public init(
      method: String,
      url: String,
      headers: [Header] = [],
      body: [UInt8]? = nil,
      timeout: Timeout = .idle
    ) {
      self.method = method
      self.url = url
      self.headers = headers
      self.body = body
      self.timeout = timeout
    }

    public func header(_ name: String, _ value: String) -> Request {
      var next = headers
      next.append(Header(name: name, value: value))
      return Request(method: method, url: url, headers: next, body: body, timeout: timeout)
    }

    public func bearer(_ token: String) -> Request {
      header("Authorization", "Bearer \(token)")
    }

    public func body(_ body: [UInt8]) -> Request {
      Request(method: method, url: url, headers: headers, body: body, timeout: timeout)
    }

    public func body(_ body: String) -> Request {
      Request(method: method, url: url, headers: headers, body: Array(body.utf8), timeout: timeout)
    }

    /// Encodes `value` as strict RFC 8259 JSON without `Codable` and sets `Content-Type` if absent.
    public func json<T: ExactJSONEncodable>(_ value: T) throws -> Request {
      let encoded = try encodeJSON(value)
      var nextHeaders = headers
      if !nextHeaders.contains(where: { asciiCaseInsensitiveEquals($0.name, "content-type") }) {
        nextHeaders.append(Header(name: "Content-Type", value: "application/json"))
      }
      return Request(
        method: method, url: url, headers: nextHeaders, body: encoded, timeout: timeout)
    }

    public func timeout(milliseconds: UInt64) -> Request {
      let clamped = max(1, milliseconds)
      return Request(
        method: method, url: url, headers: headers, body: body, timeout: .milliseconds(clamped))
    }

    public func noTimeout() -> Request {
      Request(method: method, url: url, headers: headers, body: body, timeout: .none)
    }

    public func send() async throws -> Reply {
      try await HTTP.send(
        method: method, url: url, headers: headers, body: body, timeout: timeout)
    }
  }

  public struct Reply: Equatable, Sendable {
    public let status: UInt16
    public let headers: [Header]
    public let body: [UInt8]

    public init(status: UInt16, headers: [Header] = [], body: [UInt8]) {
      self.status = status
      self.headers = headers
      self.body = body
    }

    /// Finds the first header whose name matches without regard to ASCII case.
    public func header(_ name: String) -> String? {
      headers.first { asciiCaseInsensitiveEquals($0.name, name) }?.value
    }

    /// Validates and decodes the body as UTF-8 text.
    public func text() throws -> String {
      guard let decoded = decodeValidUTF8(body) else {
        throw ExactError.code("E_TEXT", "reply body is not valid UTF-8")
      }
      return decoded
    }

    /// Decodes the reply body as strict RFC 8259 JSON without `Codable`, throwing `E_JSON` with
    /// an RFC 6901 pointer path on mismatch.
    public func json<T: ExactJSONDecodable>(_ type: T.Type = T.self) throws -> T {
      try decodeJSON(type, from: body)
    }
  }

  public static func request(_ method: String, _ url: String) -> Request {
    Request(method: method, url: url)
  }

  public static func get(_ url: String) -> Request {
    Request(method: "GET", url: url)
  }

  public static func post(_ url: String) -> Request {
    Request(method: "POST", url: url)
  }

  public static func post(_ url: String, body: [UInt8]) -> Request {
    Request(method: "POST", url: url, body: body)
  }

  public static func post(_ url: String, body: String) -> Request {
    Request(method: "POST", url: url, body: Array(body.utf8))
  }

  public static func put(_ url: String) -> Request {
    Request(method: "PUT", url: url)
  }

  public static func patch(_ url: String) -> Request {
    Request(method: "PATCH", url: url)
  }

  public static func delete(_ url: String) -> Request {
    Request(method: "DELETE", url: url)
  }

  public static func send(
    method: String,
    url: String,
    headers: [Header] = [],
    body: [UInt8]? = nil,
    timeout: Timeout = .idle
  ) async throws -> Reply {
    if let runtime = currentRuntimeOnTurnThread() {
      return try await runtime.send(
        method: method, url: url, headers: headers, body: body, timeout: timeout)
    }
    // On macOS 14 / iOS 16–17, `withThrowingTaskGroup` child tasks start on the global pool
    // without TaskExecutor preference; hop onto `TurnActor` so turn state stays single-threaded.
    if let runtime = CurrentContext.runtime, let turnActor = runtime.serialActor {
      return try await turnActor.send(
        method: method, url: url, headers: headers, body: body, timeout: timeout)
    }
    throw ExactError.code(
      "E_CONTEXT", "only the code of a source can do this, on the library's thread")
  }
}

private func asciiCaseInsensitiveEquals(_ a: String, _ b: String) -> Bool {
  let lhs = a.utf8
  let rhs = b.utf8
  guard lhs.count == rhs.count else { return false }
  for (l, r) in zip(lhs, rhs) {
    let ll = (l >= 65 && l <= 90) ? l + 32 : l
    let rr = (r >= 65 && r <= 90) ? r + 32 : r
    if ll != rr { return false }
  }
  return true
}
