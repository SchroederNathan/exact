import ExactApp

final class HttpApp {
  func loadProfile() async throws -> String {
    let reply = try await HTTP.get("https://api.example.test/profile").send()
    return String(decoding: reply.body, as: UTF8.self)
  }

  func saveItem(_ kind: String) async throws -> String {
    if kind == "denied" {
      let reply = try await HTTP.get("https://denied.example.test/nope").send()
      return String(decoding: reply.body, as: UTF8.self)
    }
    let reply = try await HTTP.post("https://api.example.test/items")
      .header("X-Client", "suite")
      .json("tea")
      .send()
    let tag = reply.header("x-tag") ?? ""
    let body = String(decoding: reply.body, as: UTF8.self)
    return "\(reply.status):\(tag):\(body)"
  }
}

let exactApp = exactExport(HttpApp.self, "loadProfile", "saveItem")
