import Foundation
import Security

extension Controller {
  /// Only a handler that declares the app's sign-in secret links this overload.
  nonisolated static func post(
    _ sender: SealedRequest, _ reply: Data, _ deadline: ShareDeadline, _: Controller.Type
  ) async -> ShareAnswer? {
    guard let (request, login) = sender.prepare(reply) else { return nil }
    if login?.expired != true {
      guard let budget = deadline.budget(),
        let answer = await SealedRequest.send(request, milliseconds: budget, limit: shareLimit)
      else { return nil }
      guard answer.status == 401, login != nil else { return answer }
    }
    guard let login, await refresh(login, sender.service, deadline),
      let (retry, current) = sender.prepare(reply), let current,
      current.revision == login.revision, current.turn > login.turn, !current.expired,
      let budget = deadline.budget()
    else { return nil }
    let answer = await SealedRequest.send(retry, milliseconds: budget, limit: shareLimit)
    return answer?.status == 401 ? nil : answer
  }

  private nonisolated static func refresh(
    _ login: ShareLogin, _ service: String, _ deadline: ShareDeadline
  ) async -> Bool {
    let bundle = Bundle.main
    guard let group = bundle.object(forInfoDictionaryKey: "ExactShareGroup") as? String,
      let root = FileManager.default.containerURL(forSecurityApplicationGroupIdentifier: group),
      let record = bundle.object(forInfoDictionaryKey: "ExactShareAccount") as? String,
      let app = service.split(separator: "/").first.map(String.init)
    else { return false }

    // New slots must go into the same access group as the app's record. The extension
    // has its own default group and the device profile supplies the App ID prefix.
    let query: [CFString: Any] = [
      kSecClass: kSecClassGenericPassword, kSecAttrService: service + "/credentials",
      kSecAttrAccount: "auth.session", kSecUseDataProtectionKeychain: true,
      kSecReturnAttributes: true, kSecMatchLimit: kSecMatchLimitOne,
    ]
    var attributes: CFTypeRef?
    guard SecItemCopyMatching(query as CFDictionary, &attributes) == errSecSuccess,
      let values = attributes as? [CFString: Any],
      let access = values[kSecAttrAccessGroup] as? String,
      access == app || access.hasSuffix("." + app)
    else { return false }

    // The account transport waits on its own thread while URLSession carries the exchange.
    return await withCheckedContinuation { done in
      DispatchQueue.global(qos: .userInitiated).async {
        guard let budget = deadline.budget() else { return done.resume(returning: false) }
        done.resume(
          returning: exact_share_refresh(
            app, root.path, access, record, login.revision, login.turn, budget, exchange))
      }
    }
  }
}

/// The token POST and optional UserInfo GET have the same bounds as the share.
private func exchange(
  _ address: UnsafePointer<CChar>?, _ encoded: UnsafePointer<CChar>?,
  _ body: UnsafePointer<UInt8>?, _ length: Int, _ milliseconds: UInt64,
  _ completion: UnsafeMutableRawPointer?
) {
  guard milliseconds > 0, let address, let url = URL(string: String(cString: address)), let encoded,
    let headers = try? JSONDecoder().decode(
      [[String]].self, from: Data(String(cString: encoded).utf8))
  else { return exact_share_answer(completion, 0, nil, 0) }
  var request = URLRequest(url: url, cachePolicy: .reloadIgnoringLocalCacheData)
  if let body {
    request.httpMethod = "POST"
    request.httpBody = Data(bytes: body, count: length)
  }
  for pair in headers { request.setValue(pair[1], forHTTPHeaderField: pair[0]) }
  Task {
    let reply = await SealedRequest.send(request, milliseconds: milliseconds, limit: shareLimit)
    (reply?.body ?? Data()).withUnsafeBytes {
      exact_share_answer(
        completion, reply?.status ?? 0, $0.bindMemory(to: UInt8.self).baseAddress, $0.count)
    }
  }
}
