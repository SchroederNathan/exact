import ExactApp

final class ConcurrentApp {
  var bg: String = ""

  func fastCall(_ n: Double) -> String {
    "fast:\(Int64(n))"
  }

  func slowCall(_ kind: String) async throws -> String {
    if kind == "bad" {
      throw ExactError.code("E_REFUSED", "bad call")
    }
    let reply = try await HTTP.get("https://api.example.test/slow").send()
    return String(decoding: reply.body, as: UTF8.self)
  }

  func fanOut(_ count: Double) async throws -> String {
    let total = Int(count)
    var bodies = [String](repeating: "", count: total)
    try await withThrowingTaskGroup(of: (Int, String).self) { group in
      for i in 0..<total {
        let bucket = i < 17 ? 0 : (i < 34 ? 1 : 2)
        let url = "https://api.example.test/fan/\(bucket)/\(i)"
        group.addTask {
          let reply = try await HTTP.get(url).send()
          return (i, String(decoding: reply.body, as: UTF8.self))
        }
      }
      for try await (i, body) in group {
        bodies[i] = body
      }
    }
    if bodies.count < 35 {
      return "\(bodies.count)"
    }
    let (a, b, c) = (bodies[0], bodies[17], bodies[34])
    let ok =
      bodies[0..<17].allSatisfy { $0 == a }
      && bodies[17..<34].allSatisfy { $0 == b }
      && bodies[34...].allSatisfy { $0 == c }
    if !ok {
      return "mismatch"
    }
    return "\(total):\(a):\(b):\(c)"
  }

  func startBg() throws -> String {
    try spawn { [self] in
      if let req = try? HTTP.post("https://api.example.test/bg").json("audit"),
        let reply = try? await req.send()
      {
        self.bg = String(decoding: reply.body, as: UTF8.self)
      }
    }
    return "started"
  }

  func bgState(_ n: Double) -> String {
    bg.isEmpty ? "idle" : bg
  }
}

let exactApp = exactExport(
  ConcurrentApp.self, "fastCall", "slowCall", "fanOut", "startBg", "bgState")
