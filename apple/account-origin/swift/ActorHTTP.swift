import Foundation

// A streaming delegate can wait for its reader without blocking other account requests.
final class ActorReply: NSObject, URLSessionDataDelegate, @unchecked Sendable {
  let tasks: AccountOriginTasks
  let done: UnsafeMutableRawPointer

  init(_ tasks: AccountOriginTasks, _ done: UnsafeMutableRawPointer) {
    self.tasks = tasks
    self.done = done
  }

  func urlSession(
    _ session: URLSession, task: URLSessionTask,
    willPerformHTTPRedirection response: HTTPURLResponse, newRequest request: URLRequest,
    completionHandler: @escaping (URLRequest?) -> Void
  ) {
    completionHandler(nil)
  }

  func urlSession(
    _ session: URLSession, dataTask: URLSessionDataTask, didReceive response: URLResponse,
    completionHandler: @escaping (URLSession.ResponseDisposition) -> Void
  ) {
    guard let http = response as? HTTPURLResponse,
      let status = UInt16(exactly: http.statusCode), status != 0
    else { return completionHandler(.cancel) }
    let fields = http.allHeaderFields.map { ("\($0.key)", "\($0.value)") }
    let accepted = AccountOriginHeaders.encode(fields).withUnsafeBytes { bytes in
      exact_account_origin_part(
        done, status, bytes.bindMemory(to: UInt8.self).baseAddress, bytes.count)
    }
    guard accepted else { return completionHandler(.cancel) }
    tasks.urlSession(
      session, dataTask: dataTask, didReceive: response, completionHandler: completionHandler)
  }

  func urlSession(_ session: URLSession, dataTask: URLSessionDataTask, didReceive data: Data) {
    let accepted = data.withUnsafeBytes { bytes in
      exact_account_origin_part(done, 0, bytes.bindMemory(to: UInt8.self).baseAddress, bytes.count)
    }
    if !accepted { dataTask.cancel() }
  }

  func urlSession(_ session: URLSession, task: URLSessionTask, didCompleteWithError error: Error?) {
    tasks.urlSession(session, task: task, didCompleteWithError: error)
  }
}

// Each pinned HTTPS hop gets its own proxy and connection pool.
func accountTask(
  _ session: URLSession, _ request: URLRequest, _ tasks: AccountOriginTasks,
  _ done: UnsafeMutableRawPointer?
) -> URLSessionDataTask {
  let port = exact_account_origin_proxy(done)
  let streaming = exact_account_origin_streaming(done)
  guard port != 0 || streaming else { return session.dataTask(with: request) }
  let config = AccountOriginCarrier.configuration()
  if port != 0 {
    config.connectionProxyDictionary = [
      "SOCKSEnable": 1, "SOCKSProxy": "127.0.0.1", "SOCKSPort": Int(port),
    ]
  }
  var delegate: URLSessionDelegate = tasks
  if streaming, let done {
    config.timeoutIntervalForRequest = 60
    config.timeoutIntervalForResource = URLSessionConfiguration.ephemeral.timeoutIntervalForResource
    delegate = ActorReply(tasks, done)
  }
  let relay = URLSession(configuration: config, delegate: delegate, delegateQueue: nil)
  defer { relay.finishTasksAndInvalidate() }
  return relay.dataTask(with: request)
}
